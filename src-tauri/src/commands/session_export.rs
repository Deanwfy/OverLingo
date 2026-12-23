use super::session_store::{self, elapsed_label, error_text, Segment, SessionData};
use chrono::{DateTime, Local};
use serde::Deserialize;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use tauri::AppHandle;
use tauri_plugin_dialog::{DialogExt, FilePath};

/// No cue is shorter than this, however little was said.
const MIN_CUE_MS: u64 = 1000;

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum ExportFormat {
    Text,
    Srt,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum ExportMode {
    Source,
    Target,
    Both,
}

/// Route names come from the interface catalog so exports follow the selected language.
#[derive(Deserialize, Default, Debug)]
pub struct RouteLabels {
    system: String,
    microphone: String,
}

/// One session goes where a save dialog says; several go into a chosen folder, a file
/// each. False when the dialog was dismissed.
#[tauri::command]
pub async fn export_sessions(
    app: AppHandle,
    ids: Vec<String>,
    format: ExportFormat,
    mode: ExportMode,
    labels: RouteLabels,
) -> Result<bool, String> {
    match ids.as_slice() {
        [] => Ok(false),
        [id] => {
            let session = session_store::load(&app, id)?;
            let name = format!("{}.{}", file_stem(&session.title), format.extension());
            let Some(target) = ask_file(&app, &name, format).await else {
                return Ok(false);
            };
            fs::write(target, format.render(&session, mode, &labels)).map_err(error_text)?;
            Ok(true)
        }
        ids => {
            let Some(folder) = ask_folder(&app).await else {
                return Ok(false);
            };
            for id in ids {
                let session = session_store::load(&app, id)?;
                let content = format.render(&session, mode, &labels);
                write_new(
                    &folder,
                    &file_stem(&session.title),
                    format.extension(),
                    &content,
                )
                .map_err(error_text)?;
            }
            Ok(true)
        }
    }
}

impl ExportFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Text => "txt",
            Self::Srt => "srt",
        }
    }

    fn filter(self) -> &'static str {
        match self {
            Self::Text => "Text",
            Self::Srt => "SubRip",
        }
    }

    fn render(self, data: &SessionData, mode: ExportMode, labels: &RouteLabels) -> String {
        match self {
            Self::Text => render_transcript(data, mode, labels),
            Self::Srt => render_srt(data, mode),
        }
    }
}

/// Plain reading transcript: one time-stamped block per turn, no markup.
fn render_transcript(data: &SessionData, mode: ExportMode, labels: &RouteLabels) -> String {
    let mut lines = vec![
        data.title.clone(),
        format!(
            "{} · {}",
            local_timestamp(&data.created_at),
            elapsed_label(data.duration_sec)
        ),
        String::new(),
    ];
    for segment in data.segments() {
        let (source, target) = sides(segment, mode);
        if source.is_none() && target.is_none() {
            continue;
        }
        lines.push(format!(
            "[{}] {}",
            segment.ts,
            labels.name(&segment.route_id)
        ));
        lines.extend(source.into_iter().chain(target).map(str::to_owned));
        lines.push(String::new());
    }
    lines.join("\n")
}

/// SubRip cues, timed from the session's start. An older record keeps only when each
/// turn ended, so its cue starts a speaking-rate guess before that, and never before the
/// one ahead of it on the same route has ended.
fn render_srt(data: &SessionData, mode: ExportMode) -> String {
    let mut ends: HashMap<&str, u64> = HashMap::new();
    let mut cues = Vec::new();
    for segment in data.segments() {
        let previous = ends.entry(segment.route_id.as_str()).or_default();
        let (start, end) = match (segment.start_ms, segment.end_ms) {
            (Some(start), Some(end)) => (start, end),
            _ => {
                let spoken = if segment.src.is_empty() {
                    &segment.tgt
                } else {
                    &segment.src
                };
                let ended = clock_ms(&segment.ts);
                let guess = spoken_ms(spoken).max(MIN_CUE_MS);
                (ended.saturating_sub(guess).max(*previous), ended)
            }
        };
        let end = end.max(start + MIN_CUE_MS);
        *previous = end;

        let (source, target) = sides(segment, mode);
        // A blank line would end the cue early.
        let text = source
            .into_iter()
            .chain(target)
            .flat_map(str::lines)
            .filter(|line| !line.trim().is_empty())
            .collect::<Vec<_>>();
        if !text.is_empty() {
            cues.push((start, end, text.join("\n")));
        }
    }
    cues.sort_by_key(|&(start, ..)| start);
    cues.iter()
        .enumerate()
        .map(|(index, (start, end, text))| {
            format!(
                "{}\n{} --> {}\n{text}\n",
                index + 1,
                srt_time(*start),
                srt_time(*end)
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl RouteLabels {
    fn name<'a>(&'a self, route_id: &'a str) -> &'a str {
        let label = match route_id {
            "microphone" => self.microphone.as_str(),
            _ => self.system.as_str(),
        };
        if label.is_empty() {
            route_id
        } else {
            label
        }
    }
}

fn sides(segment: &Segment, mode: ExportMode) -> (Option<&str>, Option<&str>) {
    (
        (mode != ExportMode::Target)
            .then_some(segment.src.as_str())
            .filter(|value| !value.is_empty()),
        (mode != ExportMode::Source)
            .then_some(segment.tgt.as_str())
            .filter(|value| !value.is_empty()),
    )
}

/// What `elapsed_label` wrote, in milliseconds; zero for anything else.
fn clock_ms(label: &str) -> u64 {
    label
        .split(':')
        .try_fold(0, |total, part| {
            Some(total * 60 + part.parse::<u64>().ok()?)
        })
        .unwrap_or(0)
        * 1000
}

/// Roughly how long the text takes to say: about 4.5 Chinese, Japanese or Korean
/// characters a second, about 15 letters of anything else.
fn spoken_ms(text: &str) -> u64 {
    text.chars()
        .map(|character| match character {
            '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' => 220,
            _ => 65,
        })
        .sum()
}

fn srt_time(ms: u64) -> String {
    format!("{},{:03}", elapsed_label(ms / 1000), ms % 1000)
}

fn local_timestamp(created_at: &str) -> String {
    DateTime::parse_from_rfc3339(created_at).map_or_else(
        |_| created_at.to_owned(),
        |time| {
            time.with_timezone(&Local)
                .format("%Y-%m-%d %H:%M")
                .to_string()
        },
    )
}

async fn ask_file(app: &AppHandle, file_name: &str, format: ExportFormat) -> Option<PathBuf> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.dialog()
        .file()
        .set_file_name(file_name)
        .add_filter(format.filter(), &[format.extension()])
        .save_file(move |path| {
            let _ = sender.send(path);
        });
    receiver.await.ok()?.and_then(into_path)
}

async fn ask_folder(app: &AppHandle) -> Option<PathBuf> {
    let (sender, receiver) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = sender.send(path);
    });
    receiver.await.ok()?.and_then(into_path)
}

fn into_path(path: FilePath) -> Option<PathBuf> {
    path.into_path().ok()
}

/// Writes under the first of `stem.ext`, `stem (2).ext`… that is free: a folder export
/// never replaces a file, and two sessions titled alike both land.
fn write_new(folder: &Path, stem: &str, extension: &str, content: &str) -> std::io::Result<()> {
    for copy in 1.. {
        let name = if copy == 1 {
            format!("{stem}.{extension}")
        } else {
            format!("{stem} ({copy}).{extension}")
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(folder.join(name))
        {
            Ok(mut file) => return file.write_all(content.as_bytes()),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    unreachable!()
}

fn file_stem(title: &str) -> String {
    let stem = title
        .chars()
        .map(|character| {
            if character.is_control() || r#"/\:*?"<>|"#.contains(character) {
                '-'
            } else {
                character
            }
        })
        .collect::<String>();
    let stem = stem.trim().trim_matches('.');
    if stem.is_empty() {
        "session".into()
    } else {
        stem.into()
    }
}

#[cfg(test)]
mod tests {
    use super::super::session_store::tests::sample;
    use super::*;

    fn labels() -> RouteLabels {
        RouteLabels {
            system: "系统音频".into(),
            microphone: "麦克风".into(),
        }
    }

    fn turn(ts: &str, route_id: &str, src: &str, tgt: &str) -> Segment {
        Segment {
            ts: ts.into(),
            src: src.into(),
            tgt: tgt.into(),
            route_id: route_id.into(),
            ..sample().chunks[0].segments[0].clone()
        }
    }

    fn session(segments: Vec<Segment>) -> SessionData {
        let mut data = sample();
        data.chunks[0].segments = segments;
        data
    }

    #[test]
    fn export_modes_keep_only_the_requested_side() {
        let data = sample();

        let source = render_transcript(&data, ExportMode::Source, &labels());
        assert!(source.contains("Hello"));
        assert!(!source.contains("你好"));

        let target = render_transcript(&data, ExportMode::Target, &labels());
        assert!(target.contains("你好"));
        assert!(!target.contains("Hello"));

        let both = render_transcript(&data, ExportMode::Both, &labels());
        assert!(both.contains("Hello") && both.contains("你好"));
    }

    #[test]
    fn transcript_reads_as_a_plain_timeline() {
        let transcript = render_transcript(&sample(), ExportMode::Both, &labels());
        let lines = transcript.lines().collect::<Vec<_>>();

        assert_eq!(lines[0], "2024-01-01 10:10");
        assert!(lines[1].ends_with("· 00:00:12"));
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "[00:00:03] 系统音频");
        assert_eq!(lines[4], "Hello");
        assert_eq!(lines[5], "你好");
    }

    #[test]
    fn route_labels_fall_back_to_the_stored_identifier() {
        assert_eq!(RouteLabels::default().name("microphone"), "microphone");
        assert_eq!(labels().name("microphone"), "麦克风");
    }

    #[test]
    fn a_cue_ends_when_its_turn_did_and_lasts_a_second_at_least() {
        let srt = render_srt(&sample(), ExportMode::Both);
        assert_eq!(srt, "1\n00:00:02,000 --> 00:00:03,000\nHello\n你好\n");
    }

    #[test]
    fn a_timed_turn_keeps_its_own_times() {
        let timed = Segment {
            start_ms: Some(61_250),
            end_ms: Some(64_900),
            ..turn("00:01:01", "system", "Hello", "你好")
        };
        let srt = render_srt(&session(vec![timed]), ExportMode::Target);
        assert_eq!(srt, "1\n00:01:01,250 --> 00:01:04,900\n你好\n");
    }

    #[test]
    fn a_cue_waits_for_the_one_before_it_on_its_route() {
        let long = "word ".repeat(40);
        let data = session(vec![
            turn("00:00:05", "system", "Hello there, everyone.", "大家好。"),
            turn("00:00:06", "system", &long, "…"),
            turn("00:00:06", "microphone", "你好", "Hi"),
        ]);
        let srt = render_srt(&data, ExportMode::Source);
        let times = srt
            .lines()
            .filter(|line| line.contains("-->"))
            .collect::<Vec<_>>();

        assert_eq!(
            times,
            [
                "00:00:03,570 --> 00:00:05,000",
                "00:00:05,000 --> 00:00:06,000",
                "00:00:05,000 --> 00:00:06,000",
            ]
        );
        assert!(!srt.contains("大家好"));
    }

    #[test]
    fn cues_are_numbered_in_the_order_they_start() {
        let data = session(vec![
            turn("00:00:10", "system", "Short.", ""),
            turn("00:00:11", "microphone", &"word ".repeat(40), ""),
        ]);
        let srt = render_srt(&data, ExportMode::Both);
        assert!(srt.starts_with("1\n00:00:00,000 --> 00:00:11,000\nword"));
        assert!(srt.contains("\n\n2\n00:00:09,000 --> 00:00:10,000\nShort.\n"));
    }

    #[test]
    fn a_turn_with_nothing_on_the_wanted_side_leaves_no_cue() {
        let data = session(vec![turn("00:00:03", "system", "Hello", "")]);
        assert_eq!(render_srt(&data, ExportMode::Target), "");
    }

    #[test]
    fn a_folder_export_never_replaces_a_file() {
        let dir = std::env::temp_dir().join(format!("overlingo-export-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("talk.srt"), "kept").unwrap();

        write_new(&dir, "talk", "srt", "first").unwrap();
        write_new(&dir, "talk", "srt", "second").unwrap();

        let read = |name: &str| fs::read_to_string(dir.join(name)).unwrap();
        assert_eq!(read("talk.srt"), "kept");
        assert_eq!(read("talk (2).srt"), "first");
        assert_eq!(read("talk (3).srt"), "second");

        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn file_stem_drops_path_separators() {
        assert_eq!(file_stem("2024-01-01 10:10"), "2024-01-01 10-10");
        assert_eq!(file_stem("a/b\\c"), "a-b-c");
        assert_eq!(file_stem("  "), "session");
    }
}
