//! Engines that run as a process of their own. The process recognises and translates over
//! stdio and holds no policy; the cascade here decides where a segment ends and what is
//! translated when. Nothing outside this module knows a process exists.

mod assets;

use super::cascade::{Cascade, Cuts, Out};
use super::{Channels, Event, Events, Failure, ProviderState, SessionLog, DRAIN_LIMIT};
use crate::audio::TARGET_SAMPLE_RATE;
use crate::diagnostics::field;
pub use assets::{download, install, offered, release, status, Asset, Status};
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader, Lines};
use tokio::process::{Child, Command};
use tokio::sync::mpsc;
use tokio::time::{interval, timeout, Instant, MissedTickBehavior};

const PROTOCOL: u64 = 1;
const CONTROL: u8 = 1;
const AUDIO: u8 = 2;

const HELLO_LIMIT: Duration = Duration::from_secs(5);
/// Covers loading the models, which the engine does before it says it is ready.
const READY_LIMIT: Duration = Duration::from_secs(20);
/// How long an engine whose input was closed has to leave by itself.
const EXIT_LIMIT: Duration = Duration::from_secs(1);

/// A capture that hears nothing may send nothing, yet the cascade counts time in audio and
/// a recogniser finishes a sentence only once it hears the quiet after it. So past
/// `QUIET_AFTER` without audio, silence is fed in its place, a tick at a time.
const QUIET_AFTER: Duration = Duration::from_millis(200);
const SILENCE_TICK: Duration = Duration::from_millis(100);

pub struct ProcessConfig {
    pub binary: PathBuf,
    pub source_language: String,
    pub target_language: String,
}

/// The engine's two pipes: framed messages in, one JSON object a line out.
struct Link<W, R> {
    input: W,
    output: Lines<R>,
}

impl<W: AsyncWrite + Unpin, R: AsyncBufRead + Unpin> Link<W, R> {
    fn new(input: W, output: R) -> Self {
        Self {
            input,
            output: output.lines(),
        }
    }

    async fn frame(&mut self, kind: u8, payload: &[u8]) -> Result<(), Failure> {
        let [a, b, c, d] = (payload.len() as u32).to_le_bytes();
        let sent = async {
            self.input.write_all(&[kind, a, b, c, d]).await?;
            self.input.write_all(payload).await?;
            self.input.flush().await
        };
        // An engine that is gone is found by whichever pipe is tried first.
        sent.await.map_err(|error| match error.kind() {
            ErrorKind::BrokenPipe => exited(),
            _ => format!("engine input closed: {error}").into(),
        })
    }

    async fn control(&mut self, message: Value) -> Result<(), Failure> {
        self.frame(CONTROL, message.to_string().as_bytes()).await
    }

    /// The next message and its type. An `error` message fails under its code; a line that
    /// is no message is skipped, since a library may print anything.
    async fn next(&mut self, log: &SessionLog) -> Result<(String, Value), Failure> {
        loop {
            let line = self
                .output
                .next_line()
                .await
                .map_err(|error| format!("engine output: {error}"))?
                .ok_or_else(exited)?;
            let message = serde_json::from_str::<Value>(&line).ok();
            let kind = message
                .as_ref()
                .and_then(|message| message["type"].as_str())
                .map(str::to_owned);
            let (Some(message), Some(kind)) = (message, kind) else {
                log.log(format!("unreadable_output {}", field(&line)));
                continue;
            };
            if kind == "error" {
                let text = |name: &str| message[name].as_str().unwrap_or_default().to_owned();
                return Err(Failure::coded(&text("code"), text("message")));
            }
            return Ok((kind, message));
        }
    }

    /// Reads until a message of this type, for the steps where nothing else is due.
    async fn expect(
        &mut self,
        wanted: &str,
        limit: Duration,
        log: &SessionLog,
    ) -> Result<Value, Failure> {
        let found = async {
            loop {
                let (kind, message) = self.next(log).await?;
                if kind == wanted {
                    return Ok(message);
                }
            }
        };
        timeout(limit, found)
            .await
            .unwrap_or_else(|_| Err(format!("engine sent no {wanted} in time").into()))
    }

    async fn greet(&mut self, log: &SessionLog) -> Result<(), Failure> {
        self.control(json!({ "type": "hello", "protocol": PROTOCOL }))
            .await?;
        self.expect("hello", HELLO_LIMIT, log).await.map(drop)
    }

    /// Carries out what the cascade asked for.
    async fn act(&mut self, wanted: Vec<Out>, events: &Events) -> Result<(), Failure> {
        for out in wanted {
            match out {
                Out::Cut => self.control(json!({ "type": "cut" })).await?,
                Out::Translate { id, text } => {
                    self.control(json!({ "type": "translate", "id": id, "text": text }))
                        .await?
                }
                Out::Fragment {
                    kind,
                    text,
                    final_fragment,
                } => events.emit(Event::fragment(kind, text, final_fragment)),
            }
        }
        Ok(())
    }
}

/// What a message from a running engine means to the cascade.
fn heard(cascade: &mut Cascade, kind: &str, message: &Value) -> Vec<Out> {
    match kind {
        "text" => cascade.text(
            message["text"].as_str().unwrap_or_default(),
            message["final"].as_bool().unwrap_or_default(),
        ),
        "translation" => match message["id"].as_u64() {
            Some(id) => cascade.translation(id, message["text"].as_str()),
            None => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// One session over an open link, from the greeting to the last translation.
async fn converse<W: AsyncWrite + Unpin, R: AsyncBufRead + Unpin>(
    log: &SessionLog,
    config: &ProcessConfig,
    link: &mut Link<W, R>,
    mut audio_rx: mpsc::UnboundedReceiver<Vec<u8>>,
    mut stop_rx: mpsc::UnboundedReceiver<()>,
    events: &Events,
) -> Result<(), Failure> {
    let opening = async {
        link.greet(log).await?;
        link.control(json!({
            "type": "start",
            "source": config.source_language,
            "target": config.target_language,
        }))
        .await?;
        link.expect("ready", READY_LIMIT, log).await
    };
    let ready = tokio::select! {
        ready = opening => ready?,
        _ = stop_rx.recv() => return Ok(()),
    };
    let cuts = match ready["cuts"].as_str() {
        Some("never") => Cuts::Never,
        Some("pauses") => Cuts::Pauses,
        other => return Err(format!("engine named an unknown cut rule: {other:?}").into()),
    };
    log.log(format!("ready cuts={cuts:?}"));
    events.emit(Event::Ready);

    let mut cascade = Cascade::new(cuts);
    let silence =
        vec![0; TARGET_SAMPLE_RATE as usize * 2 * SILENCE_TICK.as_millis() as usize / 1000];
    let mut tick = interval(SILENCE_TICK);
    tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
    let mut last_audio = Instant::now();

    loop {
        tokio::select! {
            biased;

            _ = stop_rx.recv() => break,

            Some(pcm) = audio_rx.recv() => {
                last_audio = Instant::now();
                link.frame(AUDIO, &pcm).await?;
                link.act(cascade.audio(&pcm), events).await?;
            }

            _ = tick.tick() => {
                if last_audio.elapsed() >= QUIET_AFTER {
                    link.frame(AUDIO, &silence).await?;
                    link.act(cascade.audio(&silence), events).await?;
                }
            }

            message = link.next(log) => {
                let (kind, message) = message?;
                link.act(heard(&mut cascade, &kind, &message), events).await?;
            }
        }
    }

    log.log("stop_requested");
    link.control(json!({ "type": "stop" })).await?;
    // The engine's last final comes after the stop, and its translation after that.
    let closing = async {
        let mut drained = false;
        while !(drained && cascade.settled()) {
            let (kind, message) = link.next(log).await?;
            drained |= kind == "drained";
            link.act(heard(&mut cascade, &kind, &message), events)
                .await?;
        }
        Ok(())
    };
    timeout(DRAIN_LIMIT, closing).await.unwrap_or_else(|_| {
        log.log("drain_timed_out");
        Ok(())
    })
}

fn spawn(binary: &Path, log: &SessionLog) -> Result<Child, Failure> {
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| Failure::coded("engineUnavailable", error.to_string()))?;
    if let Some(stderr) = child.stderr.take() {
        let log = log.clone();
        tokio::spawn(async move {
            let mut lines = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                log.log(format!("engine {}", field(&line)));
            }
        });
    }
    Ok(child)
}

fn link(
    child: &mut Child,
) -> Link<tokio::process::ChildStdin, BufReader<tokio::process::ChildStdout>> {
    let pipes = child.stdin.take().zip(child.stdout.take());
    let (input, output) = pipes.expect("spawned with both pipes");
    Link::new(input, BufReader::new(output))
}

/// Closing its input is how an engine is told to leave; one that stays is killed. Says
/// whether it left of its own accord and in good order.
async fn dismiss<W, R>(mut child: Child, link: Link<W, R>, log: &SessionLog) -> bool {
    drop(link);
    match timeout(EXIT_LIMIT, child.wait()).await {
        Ok(status) => {
            log.log(format!("engine_exited {status:?}"));
            status.is_ok_and(|status| status.success())
        }
        Err(_) => {
            log.log("engine_killed");
            let _ = child.kill().await;
            false
        }
    }
}

pub fn start_session(
    provider: &'static str,
    config: ProcessConfig,
    events: Events,
    state: &ProviderState,
) -> u64 {
    let (audio_tx, audio_rx) = mpsc::unbounded_channel();
    let (stop_tx, stop_rx) = mpsc::unbounded_channel();
    let details = format!(
        "source={} target={}",
        field(&config.source_language),
        field(&config.target_language),
    );
    state.start(
        provider,
        details,
        Vec::new(),
        Channels { audio_tx, stop_tx },
        events,
        move |log, events| async move {
            let mut child = spawn(&config.binary, &log)?;
            let mut link = link(&mut child);
            let result = converse(&log, &config, &mut link, audio_rx, stop_rx, &events).await;
            dismiss(child, link, &log).await;
            result
        },
    )
}

/// Whether an error is one another attempt would only repeat: the engine cannot run
/// here, or lacks what the languages need.
pub(crate) fn lasting(error: &Failure) -> bool {
    [
        "engineUnavailable",
        "languagePackMissing",
        "unsupportedLanguage",
    ]
    .iter()
    .any(|code| error.is(code))
}

/// The code an engine that is gone fails under.
const EXITED: &str = "engineExited";

fn exited() -> Failure {
    Failure::coded(EXITED, "engine exited")
}

#[cfg(test)]
mod tests {
    use super::super::cascade::sound;
    use super::super::collector;
    use super::*;
    use tokio::io::{duplex, AsyncReadExt, DuplexStream};
    use tokio::task::JoinHandle;

    /// The engine's side of the two pipes.
    struct Engine {
        input: DuplexStream,
        output: DuplexStream,
        audio_ms: u64,
    }

    impl Engine {
        /// The next control message, counting the audio that came before it.
        async fn control(&mut self) -> Value {
            loop {
                let kind = self.input.read_u8().await.expect("the app hung up");
                let mut payload = vec![0; self.input.read_u32_le().await.unwrap() as usize];
                self.input.read_exact(&mut payload).await.unwrap();
                match kind {
                    CONTROL => return serde_json::from_slice(&payload).unwrap(),
                    AUDIO => self.audio_ms += payload.len() as u64 / 32,
                    other => panic!("unknown frame {other}"),
                }
            }
        }

        async fn expect(&mut self, kind: &str) -> Value {
            let message = self.control().await;
            assert_eq!(message["type"], kind, "{message}");
            message
        }

        async fn say(&mut self, message: Value) {
            self.print(&message.to_string()).await;
        }

        async fn print(&mut self, line: &str) {
            self.output
                .write_all(format!("{line}\n").as_bytes())
                .await
                .unwrap();
        }

        /// Up to the point where the session runs.
        async fn open(&mut self, cuts: &str) -> Value {
            self.expect("hello").await;
            self.say(json!({ "type": "hello", "protocol": 1 })).await;
            let start = self.expect("start").await;
            self.say(json!({ "type": "ready", "cuts": cuts })).await;
            start
        }
    }

    struct App {
        audio: mpsc::UnboundedSender<Vec<u8>>,
        stop: mpsc::UnboundedSender<()>,
        fragments: super::super::Collected,
        ready: mpsc::UnboundedReceiver<()>,
        session: JoinHandle<Result<(), Failure>>,
    }

    fn session() -> (App, Engine) {
        let (input, engine_input) = duplex(1 << 20);
        let (engine_output, output) = duplex(1 << 20);
        let (audio, audio_rx) = mpsc::unbounded_channel();
        let (stop, stop_rx) = mpsc::unbounded_channel();
        let (collect, fragments) = collector();
        let (ready_tx, ready) = mpsc::unbounded_channel();
        let events = Events::callback(move |event| {
            if matches!(event, Event::Ready) {
                let _ = ready_tx.send(());
            }
            collect.emit(event);
        });
        let config = ProcessConfig {
            binary: PathBuf::new(),
            source_language: "en".into(),
            target_language: "zh".into(),
        };
        let session = tokio::spawn(async move {
            let log = SessionLog("test".into());
            let mut link = Link::new(input, BufReader::new(output));
            converse(&log, &config, &mut link, audio_rx, stop_rx, &events).await
        });
        let app = App {
            audio,
            stop,
            fragments,
            ready,
            session,
        };
        let engine = Engine {
            input: engine_input,
            output: engine_output,
            audio_ms: 0,
        };
        (app, engine)
    }

    fn text(text: &str, final_fragment: bool) -> Value {
        json!({ "type": "text", "text": text, "final": final_fragment })
    }

    #[tokio::test]
    async fn a_session_runs_the_cascade_between_the_two_services() {
        let (mut app, mut engine) = session();
        let start = engine.open("never").await;
        assert_eq!(
            start,
            json!({ "type": "start", "source": "en", "target": "zh" })
        );
        app.ready.recv().await.unwrap();

        app.audio.send(sound(100, 6000)).unwrap();
        engine.say(text("Hello.", true)).await;
        let request = engine.expect("translate").await;
        assert_eq!(request["text"], "Hello.");
        assert_eq!(engine.audio_ms, 100);
        engine
            .say(json!({ "type": "translation", "id": request["id"], "text": "你好。" }))
            .await;

        // What the engine still held comes after the stop, and is translated all the same.
        app.stop.send(()).unwrap();
        engine.expect("stop").await;
        engine.say(text("Bye.", true)).await;
        engine.say(json!({ "type": "drained" })).await;
        let request = engine.expect("translate").await;
        engine
            .say(json!({ "type": "translation", "id": request["id"], "text": "再见。" }))
            .await;

        assert_eq!(app.session.await.unwrap(), Ok(()));
        assert_eq!(
            *app.fragments.lock().unwrap(),
            [
                ("original", "Hello.".into(), true),
                ("translation", "你好。".into(), true),
                ("original", "Bye.".into(), true),
                ("translation", "再见。".into(), true),
            ]
        );
    }

    /// A capture that hears nothing sends nothing, and the pause still has to be seen.
    #[tokio::test(start_paused = true)]
    async fn a_capture_gone_quiet_still_gets_its_cut() {
        let (mut app, mut engine) = session();
        engine.open("pauses").await;
        app.ready.recv().await.unwrap();
        engine.say(text("words", false)).await;
        // Six seconds of syllables, then nothing at all.
        for _ in 0..30 {
            app.audio.send(sound(160, 6000)).unwrap();
            app.audio.send(sound(40, 0)).unwrap();
        }
        // The words are sent off for translation on the way, which nobody answers here.
        while engine.control().await["type"] != "cut" {}
        assert!(
            (6_400..7_000).contains(&engine.audio_ms),
            "{}",
            engine.audio_ms
        );
        app.session.abort();
    }

    #[tokio::test]
    async fn an_engine_that_dies_fails_the_session() {
        let (app, mut engine) = session();
        engine.open("never").await;
        drop(engine);
        assert_eq!(app.session.await.unwrap(), Err(exited()));
    }

    #[tokio::test]
    async fn an_error_from_the_engine_ends_the_session_under_its_code() {
        let (app, mut engine) = session();
        engine.expect("hello").await;
        engine.say(json!({ "type": "hello", "protocol": 1 })).await;
        engine.expect("start").await;
        engine
            .say(json!({ "type": "error", "code": "languagePackMissing", "message": "zh" }))
            .await;
        assert_eq!(
            app.session.await.unwrap(),
            Err(Failure::coded("languagePackMissing", "zh"))
        );
    }

    #[tokio::test]
    async fn output_that_is_no_message_is_skipped() {
        let (mut app, mut engine) = session();
        engine.print("loading model…").await;
        engine.print(r#"{"no":"type"}"#).await;
        engine.open("never").await;
        app.ready.recv().await.unwrap();
        app.session.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn an_engine_that_never_answers_is_given_up() {
        let (app, mut engine) = session();
        engine.expect("hello").await;
        assert_eq!(
            app.session.await.unwrap(),
            Err("engine sent no hello in time".into())
        );

        let (app, mut engine) = session();
        engine.expect("hello").await;
        engine.say(json!({ "type": "hello", "protocol": 1 })).await;
        assert_eq!(
            app.session.await.unwrap(),
            Err("engine sent no ready in time".into())
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_stop_does_not_wait_for_an_engine_that_never_drains() {
        let (mut app, mut engine) = session();
        engine.open("never").await;
        app.ready.recv().await.unwrap();
        app.stop.send(()).unwrap();
        engine.expect("stop").await;
        let stopped = Instant::now();
        assert_eq!(app.session.await.unwrap(), Ok(()));
        assert_eq!(stopped.elapsed(), DRAIN_LIMIT);
    }

    #[tokio::test]
    async fn a_session_stopped_before_it_is_ready_ends_quietly() {
        let (app, mut engine) = session();
        engine.expect("hello").await;
        app.stop.send(()).unwrap();
        assert_eq!(app.session.await.unwrap(), Ok(()));
    }
}
