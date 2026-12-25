//! What an engine has on the machine, and the requests that change it: each one a question
//! to a short-lived process of its own.

use super::{dismiss, link, spawn, EXITED};
use crate::diagnostics::field;
use crate::providers::{Failure, SessionLog};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tokio::time::timeout;

/// Whether an asset is on the device, could be, or does not exist for the language.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Asset {
    Installed,
    Downloadable,
    Unsupported,
}

/// What an engine with assets can do on this machine, for the languages it was asked about.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct Status {
    /// False where the engine cannot run at all.
    pub available: bool,
    pub recognition: HashMap<String, Asset>,
    /// The languages whose recognition asset this app holds, and so can give up.
    #[serde(default)]
    pub reserved: Vec<String>,
    pub translation: HashMap<String, Asset>,
    /// Each `(source, target)` whose translation is installed.
    pub pairs: Vec<(String, String)>,
}

/// The code an engine that ended in good order, still owing its answer, fails under.
const LEFT: &str = "engineLeft";

/// Sends `request` and returns the answer of type `answer`, handing every message before
/// it to `earlier`. `idle` is the longest the engine may stay silent.
async fn ask(
    binary: &Path,
    scope: &str,
    request: Value,
    answer: &str,
    idle: Duration,
    mut earlier: impl FnMut(&str, &Value),
) -> Result<Value, Failure> {
    let log = SessionLog(scope.into());
    let mut child = spawn(binary, &log)?;
    let mut link = link(&mut child);
    let asked = async {
        link.greet(&log).await?;
        link.control(request).await?;
        loop {
            let Ok(next) = timeout(idle, link.next(&log)).await else {
                return Err(format!("engine sent no {answer} in time").into());
            };
            let (kind, message) = next?;
            if kind == answer {
                return Ok(message);
            }
            earlier(&kind, &message);
        }
    };
    let result: Result<Value, Failure> = asked.await;
    let orderly = dismiss(child, link, &log).await;
    let result = match result {
        Err(error) if error.is(EXITED) && orderly => Err(Failure::coded(LEFT, error.message)),
        other => other,
    };
    if let Err(error) = &result {
        log.log(format!("failed error={}", field(&error.to_string())));
    }
    result
}

fn quiet(_: &str, _: &Value) {}

const STATUS_LIMIT: Duration = Duration::from_secs(10);
/// An install reports its progress twice a second, so this much silence means it hung.
const INSTALL_IDLE_LIMIT: Duration = Duration::from_secs(30);

pub async fn status(binary: &Path, languages: &[String]) -> Result<Status, Failure> {
    let request = json!({ "type": "status", "languages": languages });
    let answer = ask(
        binary,
        "engine:status",
        request,
        "status",
        STATUS_LIMIT,
        quiet,
    )
    .await?;
    serde_json::from_value(answer).map_err(|error| format!("engine status: {error}").into())
}

/// Installs the recognition asset of `language`, reporting its progress as a fraction. The
/// system lets an app hold only so many languages; past that the engine lets go of one
/// that is not in `keep`.
pub async fn install(
    binary: &Path,
    language: &str,
    keep: &[String],
    mut progress: impl FnMut(f64),
) -> Result<(), Failure> {
    let request = json!({ "type": "install", "languages": [language], "keep": keep });
    let report = |kind: &str, message: &Value| {
        if let (true, Some(fraction)) = (kind == "progress", message["fraction"].as_f64()) {
            progress(fraction);
        }
    };
    ask(
        binary,
        "engine:install",
        request,
        "installed",
        INSTALL_IDLE_LIMIT,
        report,
    )
    .await
    .map(drop)
}

/// Gives up the app's hold on the recognition asset of `language`. The system removes an
/// asset nobody else holds, in its own time.
pub async fn release(binary: &Path, language: &str) -> Result<(), Failure> {
    let request = json!({ "type": "release", "languages": [language] });
    ask(
        binary,
        "engine:release",
        request,
        "released",
        STATUS_LIMIT,
        quiet,
    )
    .await
    .map(drop)
}

/// The window is the user's to close, so this only ends an engine that lost it.
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(3600);

/// One request for a translation language, which the system answers with its sheet or by
/// leaving it out: `window` is the title and prompt of the window the sheet hangs from,
/// and without one the engine only asks.
async fn request_translation(
    binary: &Path,
    (source, target): (&str, Option<&str>),
    window: Option<(&str, &str)>,
) -> Result<Value, Failure> {
    let (title, prompt) = window.unwrap_or_default();
    let request = json!({
        "type": "download",
        "source": source,
        "target": target,
        "title": title,
        "prompt": prompt,
        "quiet": window.is_none(),
    });
    ask(
        binary,
        "engine:download",
        request,
        "closed",
        DOWNLOAD_LIMIT,
        quiet,
    )
    .await
}

/// Has the engine ask the system to download a translation language, in a window with this
/// title and prompt, and returns when the system is done with it. The system picks what
/// to pair the language with.
pub async fn download(binary: &Path, language: &str, window: (&str, &str)) -> Result<(), Failure> {
    match request_translation(binary, (language, None), Some(window)).await {
        Ok(_) => Ok(()),
        // The system's sheet can take the window's process with it, in good order and
        // without a word: its link to System Settings does. Closing says nothing either.
        Err(error) if error.is(LEFT) => Ok(()),
        Err(error) if error.is(EXITED) => Err(Failure::coded("downloadWindowLost", error.message)),
        Err(error) => Err(error),
    }
}

/// Whether the system would offer to download `source` for translating into `target`. It
/// does not for a language that is installed or on its way, and that is the only sign of
/// a download in progress it gives. Nothing is shown either way.
pub async fn offered(binary: &Path, pair: (&str, Option<&str>)) -> Result<bool, Failure> {
    let closed = request_translation(binary, pair, None).await?;
    closed["prompted"]
        .as_bool()
        .ok_or_else(|| "engine did not say whether the system offered".into())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::path::PathBuf;

    /// A shell script standing in for the engine: it greets, then runs `rest`.
    struct Script(PathBuf);

    impl Script {
        fn new(name: &str, rest: &str) -> Self {
            let path =
                std::env::temp_dir().join(format!("overlingo-{name}-{}", std::process::id()));
            let hello = r#"echo '{"type":"hello","protocol":1}'"#;
            std::fs::write(&path, format!("#!/bin/sh\n{hello}\n{rest}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }

        /// One that answers with `message` and stays until it is dismissed.
        fn answering(name: &str, message: &str) -> Self {
            Self::new(name, &format!("echo '{message}'\ncat > /dev/null"))
        }
    }

    impl Drop for Script {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
        }
    }

    /// The real pipes.
    #[tokio::test]
    async fn a_one_shot_request_reads_its_answer_from_a_process() {
        let engine = Script::answering(
            "status",
            concat!(
                r#"{"type":"status","available":true,"recognition":{"en":"installed"},"reserved":["en"],"#,
                r#""translation":{"en":"downloadable"},"pairs":[["en","zh"]]}"#,
            ),
        );
        let found = status(&engine.0, &["en".into()]).await.unwrap();
        assert!(found.available);
        assert_eq!(found.recognition["en"], Asset::Installed);
        assert_eq!(found.reserved, ["en"]);
        assert_eq!(found.translation["en"], Asset::Downloadable);
        assert_eq!(found.pairs, [("en".into(), "zh".into())]);

        let missing = status(Path::new("/nonexistent/engine"), &[]).await;
        assert!(missing.unwrap_err().is("engineUnavailable"));
    }

    /// A language the system does not offer to download is installed or on its way.
    #[tokio::test]
    async fn asking_says_whether_the_system_offered() {
        let engine = Script::answering("offered", r#"{"type":"closed","prompted":false}"#);
        assert_eq!(offered(&engine.0, ("de", None)).await, Ok(false));
    }

    /// A window whose process ends in good order was closed, whatever it failed to say;
    /// one that is killed or crashes was lost. Only asking, either is no answer.
    #[tokio::test]
    async fn a_download_whose_engine_goes_is_closed_or_lost_by_how_it_went() {
        let (left, killed) = (
            Script::new("left", "exit 0"),
            Script::new("killed", "kill -9 $$"),
        );
        assert_eq!(download(&left.0, "de", ("", "")).await, Ok(()));
        assert!(offered(&left.0, ("de", None)).await.is_err());
        let lost = download(&killed.0, "de", ("", "")).await;
        assert!(lost.unwrap_err().is("downloadWindowLost"));
    }
}
