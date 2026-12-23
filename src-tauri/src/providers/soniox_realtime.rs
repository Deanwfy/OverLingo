use super::{
    close_reason, dial, drain, Connection, Event, Events, FragmentKind, Probe, ProviderState,
    SessionLog, Verdict, DRAIN_LIMIT,
};
use crate::diagnostics::field;
use futures_util::{SinkExt, StreamExt};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time::{interval_at, Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::Message;

const SONIOX_REALTIME_URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
/// Soniox marks the end of an utterance with this token rather than a message flag.
const END_TOKEN: &str = "<end>";
/// Soniox ends a stream that hears nothing for 20 s, and a quiet system-audio capture sends
/// nothing at all. Its docs ask for a ping every quarter of that timeout, audio or not.
const PING_INTERVAL: Duration = Duration::from_secs(5);
const PING: &str = r#"{"type":"ping"}"#;

pub struct SonioxRealtimeConfig {
    pub api_key: String,
    pub model: String,
    pub source_language: String,
    pub target_language: String,
}

struct Session {
    audio_tx: mpsc::UnboundedSender<Vec<u8>>,
    stop_tx: mpsc::UnboundedSender<()>,
}

impl Connection for Session {
    fn send_audio(&self, pcm: Vec<u8>) -> Result<(), String> {
        self.audio_tx
            .send(pcm)
            .map_err(|error| format!("send audio failed: {error}"))
    }

    fn stop(&self) {
        let _ = self.stop_tx.send(());
    }
}

pub fn start_session(
    config: SonioxRealtimeConfig,
    events: Events,
    state: &ProviderState,
) -> Result<u64, String> {
    let (audio_tx, audio_rx) = mpsc::unbounded_channel::<Vec<u8>>();
    let (stop_tx, stop_rx) = mpsc::unbounded_channel::<()>();
    let details = format!(
        "model={} source={} target={}",
        field(&config.model),
        field(&config.source_language),
        field(&config.target_language),
    );
    Ok(state.start(
        "soniox",
        details,
        vec![config.api_key.clone()],
        Session { audio_tx, stop_tx },
        events,
        move |log, events| run_session(log, config, audio_rx, stop_rx, events),
    ))
}

async fn run_session(
    log: SessionLog,
    cfg: SonioxRealtimeConfig,
    mut audio_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    mut stop_rx: mpsc::UnboundedReceiver<()>,
    events: Events,
) -> Result<(), String> {
    let Some(ws_stream) = dial(&log, SONIOX_REALTIME_URL, &cfg.api_key, &mut stop_rx).await? else {
        return Ok(());
    };

    let (mut ws_sink, mut ws_stream) = ws_stream.split();

    ws_sink
        .send(Message::Text(build_config(&cfg).into()))
        .await
        .map_err(|error| format!("send config: {error}"))?;

    events.emit(Event::Ready);

    let mut segments = Segments::default();
    let mut ping = interval_at(Instant::now() + PING_INTERVAL, PING_INTERVAL);
    ping.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            biased;

            _ = stop_rx.recv() => {
                log.log("stop_requested");
                // Soniox's end-of-audio signal is an empty text frame, not an empty binary one.
                if ws_sink.send(Message::Text("".into())).await.is_ok() {
                    drain(&mut ws_stream, DRAIN_LIMIT, |text| {
                        handle_server_message(text, &events, &mut segments)
                    })
                    .await;
                }
                let _ = ws_sink.send(Message::Close(None)).await;
                break;
            }

            Some(pcm) = audio_rx.recv() => {
                if let Err(error) = ws_sink.send(Message::Binary(pcm.into())).await {
                    return Err(format!("send audio: {error}"));
                }
            }

            _ = ping.tick() => {
                ws_sink
                    .send(Message::Text(PING.into()))
                    .await
                    .map_err(|error| format!("send ping: {error}"))?;
            }

            msg = ws_stream.next() => {
                match msg {
                    Some(Ok(Message::Text(text))) => {
                        if handle_server_message(&text, &events, &mut segments) {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(frame))) => {
                        events.emit(Event::Closed(close_reason(frame)));
                        break;
                    }
                    Some(Ok(_)) => {}
                    Some(Err(error)) => {
                        return Err(format!("ws error: {error}"))
                    }
                    None => break,
                }
            }
        }
    }

    Ok(())
}

/// Soniox has no greeting, so the test opens a session the way a real one does and sends a
/// ping behind it: messages are answered in order, so a pong means the config got through.
pub fn probe(model: &str) -> Probe {
    let config = build_config(&SonioxRealtimeConfig {
        api_key: String::new(),
        model: model.into(),
        source_language: "en".into(),
        target_language: "es".into(),
    });
    Probe {
        url: SONIOX_REALTIME_URL.into(),
        opening: vec![config, PING.into()],
        judge,
    }
}

fn judge(text: &str) -> Option<Verdict> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if let Some(code) = value.get("error_code").and_then(serde_json::Value::as_u64) {
        return Some(Verdict::refused(code));
    }
    (value.get("type").and_then(serde_json::Value::as_str) == Some("pong")).then_some(Verdict::Ok)
}

/// Soniox spells two languages with their older codes.
fn soniox_code(code: &str) -> &str {
    match code {
        "nb" => "no",
        "fil" => "tl",
        other => other,
    }
}

fn build_config(cfg: &SonioxRealtimeConfig) -> String {
    serde_json::json!({
        "model": cfg.model,
        "audio_format": "pcm_s16le",
        "sample_rate": 16_000,
        "num_channels": 1,
        "language_hints": [soniox_code(&cfg.source_language)],
        "enable_endpoint_detection": true,
        "translation": {
            "type": "one_way",
            "target_language": soniox_code(&cfg.target_language),
        },
    })
    .to_string()
}

/// Soniox streams loose tokens: finalized ones arrive once, non-final ones are resent and
/// replaced every message. Each stream is rebuilt here so the controller sees whole-segment
/// snapshots, and `<end>` closes both streams at once because it marks one spoken utterance.
#[derive(Default)]
struct Segments {
    original: Segment,
    translation: Segment,
}

#[derive(Default)]
struct Segment {
    settled: String,
    pending: String,
}

impl Segment {
    fn snapshot(&self) -> String {
        format!("{}{}", self.settled, self.pending)
    }

    fn take(&mut self) -> String {
        self.pending.clear();
        std::mem::take(&mut self.settled)
    }
}

/// Emits whatever the message carried and reports whether it ended the session.
fn handle_server_message(text: &str, events: &Events, segments: &mut Segments) -> bool {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return false;
    };
    if let Some(error) = server_error(&value) {
        events.emit(Event::Error(error));
        return true;
    }
    // Soniox's answer to the end of the audio, after the last tokens it had to give.
    let finished = value.get("finished").and_then(|flag| flag.as_bool()) == Some(true);
    let Some(tokens) = value.get("tokens").and_then(|tokens| tokens.as_array()) else {
        return finished;
    };

    let had_pending =
        !segments.original.pending.is_empty() || !segments.translation.pending.is_empty();
    segments.original.pending.clear();
    segments.translation.pending.clear();
    let mut ended = false;
    let mut touched = had_pending;

    for token in tokens {
        // A token without text is not something to guess at, but it must not swallow the
        // ones after it either.
        let Some(text) = token.get("text").and_then(|text| text.as_str()) else {
            continue;
        };
        if text == END_TOKEN {
            ended = true;
            continue;
        }
        touched = true;
        let translated = token
            .get("translation_status")
            .and_then(|status| status.as_str())
            == Some("translation");
        let segment = if translated {
            &mut segments.translation
        } else {
            &mut segments.original
        };
        if token.get("is_final").and_then(|flag| flag.as_bool()) == Some(true) {
            segment.settled.push_str(text);
        } else {
            segment.pending.push_str(text);
        }
    }

    // Every emission costs the controller a full snapshot publish, so a message that
    // carried nothing for either stream stays quiet.
    if !touched && !ended {
        return finished;
    }
    for (kind, segment) in [
        (FragmentKind::Original, &mut segments.original),
        (FragmentKind::Translation, &mut segments.translation),
    ] {
        let snapshot = if ended {
            segment.take()
        } else {
            segment.snapshot()
        };
        if !snapshot.trim().is_empty() {
            events.emit(Event::fragment(kind, snapshot, ended));
        }
    }
    finished
}

fn server_error(value: &serde_json::Value) -> Option<String> {
    let code = value.get("error_code").and_then(serde_json::Value::as_u64);
    let field = |name: &str| {
        value
            .get(name)
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
    };
    let message = [field("error_type"), field("error_message")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(": ");
    let code = code?;
    Some(if message.is_empty() {
        format!("Soniox returned error {code}")
    } else {
        message
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::collector;

    #[test]
    fn config_requests_both_directions_as_raw_pcm() {
        let config = SonioxRealtimeConfig {
            api_key: "test".into(),
            model: "stt-rt-v6".into(),
            source_language: "en".into(),
            target_language: "zh".into(),
        };
        let value: serde_json::Value = serde_json::from_str(&build_config(&config)).unwrap();
        assert_eq!(value["model"], "stt-rt-v6");
        assert_eq!(value["audio_format"], "pcm_s16le");
        assert_eq!(value["sample_rate"], 16_000);
        assert_eq!(value["language_hints"][0], "en");
        assert_eq!(value["translation"]["target_language"], "zh");
        assert_eq!(value["enable_endpoint_detection"], true);
        // Soniox refuses a key inside the start message from 2027-01-15.
        assert!(value.get("api_key").is_none());
    }

    #[test]
    fn languages_go_out_in_soniox_spelling() {
        let config = SonioxRealtimeConfig {
            api_key: "test".into(),
            model: "stt-rt-v6".into(),
            source_language: "nb".into(),
            target_language: "fil".into(),
        };
        let value: serde_json::Value = serde_json::from_str(&build_config(&config)).unwrap();
        assert_eq!(value["language_hints"][0], "no");
        assert_eq!(value["translation"]["target_language"], "tl");
    }

    /// Non-final tokens are resent every message, so they must replace rather than append.
    #[test]
    fn pending_tokens_replace_instead_of_accumulating() {
        let (events, collected) = collector();
        let mut segments = Segments::default();

        handle_server_message(
            r#"{"tokens":[{"text":"He","is_final":false,"translation_status":"original"}]}"#,
            &events,
            &mut segments,
        );
        handle_server_message(
            r#"{"tokens":[{"text":"Hello","is_final":false,"translation_status":"original"}]}"#,
            &events,
            &mut segments,
        );

        assert_eq!(
            *collected.lock().unwrap(),
            vec![
                ("original", "He".into(), false),
                ("original", "Hello".into(), false),
            ]
        );
    }

    #[test]
    fn an_end_token_closes_both_streams_and_resets_them() {
        let (events, collected) = collector();
        let mut segments = Segments::default();

        handle_server_message(
            r#"{"tokens":[
                {"text":"Hello","is_final":true,"translation_status":"original"},
                {"text":"你好","is_final":true,"translation_status":"translation"},
                {"text":"<end>","is_final":true}
            ]}"#,
            &events,
            &mut segments,
        );
        // The next utterance must not inherit the previous one's text.
        handle_server_message(
            r#"{"tokens":[{"text":"Bye","is_final":false,"translation_status":"original"}]}"#,
            &events,
            &mut segments,
        );

        assert_eq!(
            *collected.lock().unwrap(),
            vec![
                ("original", "Hello".into(), true),
                ("translation", "你好".into(), true),
                ("original", "Bye".into(), false),
            ]
        );
    }

    /// Publishing a snapshot is expensive, so keep-alive messages must not trigger one.
    #[test]
    fn a_message_with_no_tokens_emits_nothing() {
        let (events, collected) = collector();
        let mut segments = Segments::default();
        handle_server_message(r#"{"tokens":[]}"#, &events, &mut segments);
        assert!(collected.lock().unwrap().is_empty());
    }

    /// The answer to every keep-alive ping must neither surface nor end the session.
    #[test]
    fn a_pong_is_ignored() {
        let (events, collected) = collector();
        let mut segments = Segments::default();
        assert!(!handle_server_message(
            r#"{"type":"pong"}"#,
            &events,
            &mut segments
        ));
        assert!(collected.lock().unwrap().is_empty());
    }

    /// After a stop, the tail arrives with the message that says nothing more is coming.
    #[test]
    fn the_finished_message_ends_the_session_after_its_tokens() {
        let (events, collected) = collector();
        let mut segments = Segments::default();
        assert!(handle_server_message(
            r#"{"tokens":[{"text":"Bye","is_final":true,"translation_status":"original"}],"finished":true}"#,
            &events,
            &mut segments
        ));
        assert_eq!(
            *collected.lock().unwrap(),
            vec![("original", "Bye".into(), false)]
        );
        assert!(handle_server_message(
            r#"{"tokens":[],"finished":true}"#,
            &events,
            &mut segments
        ));
    }

    #[test]
    fn a_key_test_waits_for_the_pong_or_an_error() {
        for (message, verdict) in [
            (r#"{"type":"pong"}"#, Some(Verdict::Ok)),
            (
                r#"{"tokens":[],"error_code":401,"error_type":"unauthenticated"}"#,
                Some(Verdict::KeyRejected),
            ),
            (r#"{"error_code":403}"#, Some(Verdict::KeyRejected)),
            (r#"{"error_code":429}"#, Some(Verdict::Failed)),
            (r#"{"tokens":[]}"#, None),
        ] {
            assert_eq!(judge(message), verdict, "{message}");
        }
    }

    #[test]
    fn a_server_error_is_shown_as_sent() {
        let error = server_error(&serde_json::json!({
            "tokens": [],
            "error_code": 401,
            "error_type": "unauthorized",
            "error_message": "bad key",
        }));
        assert_eq!(error.as_deref(), Some("unauthorized: bad key"));
    }
}
