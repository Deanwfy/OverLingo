use crate::persistence::write_atomic;
use serde::{Deserialize, Serialize};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

const MAX_TITLE_CHARS: usize = 120;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Segment {
    /// The time shown beside the turn, `HH:MM:SS` into the session: when it began. A
    /// record without `start_ms` holds when it ended instead, by a clock that stood
    /// still while the session was paused.
    pub ts: String,
    /// When the turn began and ended, in milliseconds since the session started.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    pub src: String,
    pub tgt: String,
    pub route_id: String,
    pub engine: String,
    pub source_lang: String,
    pub target_lang: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Chunk {
    pub started_at: String,
    pub ended_at: Option<String>,
    pub segments: Vec<Segment>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionRoute {
    pub id: String,
    pub input: String,
    pub engine: String,
    pub model: String,
    pub source_lang: String,
    pub target_lang: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionData {
    pub schema_version: u32,
    pub id: String,
    pub created_at: String,
    pub ended_at: Option<String>,
    pub title: String,
    pub engine: String,
    pub source_lang: String,
    pub target_lang: String,
    pub duration_sec: u64,
    pub routes: Vec<SessionRoute>,
    pub chunks: Vec<Chunk>,
}

impl SessionData {
    pub fn segments(&self) -> impl Iterator<Item = &Segment> {
        self.chunks.iter().flat_map(|chunk| &chunk.segments)
    }
}

#[derive(Serialize)]
pub struct SessionListItem {
    id: String,
    title: String,
    created_at: String,
    duration_sec: u64,
}

#[derive(Serialize)]
pub struct SessionReadResult {
    md: String,
    json: SessionData,
}

pub fn persist_session(
    app: &AppHandle,
    id: String,
    md_content: String,
    json_data: SessionData,
) -> Result<(), String> {
    validate_id(&id)?;
    if json_data.id != id {
        return Err("Session ID mismatch".into());
    }
    let (md_path, json_path) = session_paths(&sessions_dir(app)?, &id);
    let json = serde_json::to_vec_pretty(&json_data).map_err(error_text)?;
    write_atomic(&json_path, &json)?;
    write_atomic(&md_path, md_content.as_bytes())
}

#[tauri::command]
pub fn list_sessions(app: AppHandle) -> Result<Vec<SessionListItem>, String> {
    let mut sessions = fs::read_dir(sessions_dir(&app)?)
        .map_err(error_text)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.starts_with("session-") || !name.ends_with(".json") {
                return None;
            }
            let data = fs::read_to_string(entry.path()).ok()?;
            let data: SessionData = serde_json::from_str(&data).ok()?;
            Some(SessionListItem {
                id: data.id,
                title: data.title,
                created_at: data.created_at,
                duration_sec: data.duration_sec,
            })
        })
        .collect::<Vec<_>>();
    sessions.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(sessions)
}

#[tauri::command]
pub fn read_session(app: AppHandle, id: String) -> Result<SessionReadResult, String> {
    validate_id(&id)?;
    let (md_path, json_path) = session_paths(&sessions_dir(&app)?, &id);
    let md = fs::read_to_string(md_path).map_err(error_text)?;
    let json = read_session_data(&json_path)?;
    Ok(SessionReadResult { md, json })
}

#[tauri::command]
pub fn rename_session(app: AppHandle, id: String, title: String) -> Result<(), String> {
    validate_id(&id)?;
    let title = title.trim();
    if title.is_empty() || title.chars().count() > MAX_TITLE_CHARS {
        return Err("Invalid session title".into());
    }
    let (md_path, json_path) = session_paths(&sessions_dir(&app)?, &id);
    let mut data = read_session_data(&json_path)?;
    data.title = title.to_owned();
    let json = serde_json::to_vec_pretty(&data).map_err(error_text)?;
    write_atomic(&json_path, &json)?;
    write_atomic(&md_path, render_markdown(&data).as_bytes())
}

pub fn render_markdown(data: &SessionData) -> String {
    let mut lines = vec![
        format!("# {}", data.title),
        String::new(),
        data.created_at.clone(),
        String::new(),
    ];
    for segment in data.segments() {
        if segment.src.is_empty() && segment.tgt.is_empty() {
            continue;
        }
        lines.push(format!("## {} · {}", segment.ts, segment.route_id));
        lines.push(String::new());
        for (language, text) in [
            (&segment.source_lang, &segment.src),
            (&segment.target_lang, &segment.tgt),
        ] {
            if !text.is_empty() {
                lines.push(format!("**{language}**  {text}"));
            }
        }
        lines.push(String::new());
    }
    lines.join("\n")
}

#[tauri::command]
pub fn delete_sessions(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    remove_sessions(&sessions_dir(&app)?, &ids)
}

// Every id is checked before the first file goes, so a bad one removes nothing.
fn remove_sessions(dir: &Path, ids: &[String]) -> Result<(), String> {
    ids.iter().try_for_each(|id| validate_id(id))?;
    for id in ids {
        let (md_path, json_path) = session_paths(dir, id);
        remove_if_present(md_path)?;
        remove_if_present(json_path)?;
    }
    Ok(())
}

pub fn elapsed_label(seconds: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        seconds / 3600,
        seconds % 3600 / 60,
        seconds % 60
    )
}

pub(super) fn load(app: &AppHandle, id: &str) -> Result<SessionData, String> {
    validate_id(id)?;
    read_session_data(&session_paths(&sessions_dir(app)?, id).1)
}

fn read_session_data(path: &Path) -> Result<SessionData, String> {
    let data = fs::read_to_string(path).map_err(error_text)?;
    serde_json::from_str(&data).map_err(error_text)
}

fn sessions_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let path = app
        .path()
        .app_data_dir()
        .map_err(error_text)?
        .join("sessions");
    fs::create_dir_all(&path).map_err(error_text)?;
    Ok(path)
}

fn session_paths(dir: &Path, id: &str) -> (PathBuf, PathBuf) {
    let base = format!("session-{id}");
    (
        dir.join(format!("{base}.md")),
        dir.join(format!("{base}.json")),
    )
}

fn validate_id(id: &str) -> Result<(), String> {
    let valid = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "-_".contains(character));
    valid
        .then_some(())
        .ok_or_else(|| "Invalid session ID".into())
}

fn remove_if_present(path: PathBuf) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

pub(super) fn error_text(error: impl std::fmt::Display) -> String {
    error.to_string()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub fn sample() -> SessionData {
        SessionData {
            schema_version: 1,
            id: "20240101-101010-000".into(),
            created_at: "2024-01-01T10:10:10.000Z".into(),
            ended_at: None,
            title: "2024-01-01 10:10".into(),
            engine: "qwen".into(),
            source_lang: "en".into(),
            target_lang: "zh".into(),
            duration_sec: 12,
            routes: Vec::new(),
            chunks: vec![Chunk {
                started_at: "2024-01-01T10:10:10.000Z".into(),
                ended_at: None,
                segments: vec![Segment {
                    ts: "00:00:03".into(),
                    start_ms: None,
                    end_ms: None,
                    src: "Hello".into(),
                    tgt: "你好".into(),
                    route_id: "system".into(),
                    engine: "qwen".into(),
                    source_lang: "en".into(),
                    target_lang: "zh".into(),
                }],
            }],
        }
    }

    #[test]
    fn archived_markdown_keeps_both_languages() {
        let markdown = render_markdown(&sample());
        assert!(markdown.contains("**en**  Hello") && markdown.contains("**zh**  你好"));
    }

    #[test]
    fn a_bad_id_among_several_removes_nothing() {
        let dir = std::env::temp_dir().join(format!("overlingo-sessions-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let files = ["a", "b"].map(|id| session_paths(&dir, id));
        for (md_path, json_path) in &files {
            fs::write(md_path, "").unwrap();
            fs::write(json_path, "").unwrap();
        }
        let exists = |index: usize| files[index].0.exists() || files[index].1.exists();

        assert!(remove_sessions(&dir, &["a".into(), "../b".into()]).is_err());
        assert!(exists(0) && exists(1));

        remove_sessions(&dir, &["a".into(), "gone".into()]).unwrap();
        assert!(!exists(0) && exists(1));

        fs::remove_dir_all(&dir).unwrap();
    }
}
