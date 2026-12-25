pub mod apple;
pub mod cascade;
pub mod openai_realtime;
pub mod process;
pub mod qwen_realtime;
pub mod soniox_realtime;

use futures_util::{SinkExt, Stream, StreamExt};
use serde::Serialize;
use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, AUTHORIZATION};
use tokio_tungstenite::tungstenite::Message;

pub type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;

/// Diagnostics for one provider session, under a scope such as `soniox:3` whose number is
/// the handle the controller logs when it dials.
#[derive(Clone)]
pub struct SessionLog(String);

impl SessionLog {
    pub fn log(&self, message: impl AsRef<str>) {
        crate::diagnostics::log(&self.0, message);
    }
}

/// Why the server closed the socket, as the controller reports it.
pub fn close_reason(frame: Option<tokio_tungstenite::tungstenite::protocol::CloseFrame>) -> String {
    frame.map_or_else(
        || "connection_closed".into(),
        |frame| format!("{}: {}", frame.code, frame.reason),
    )
}

/// Opens a provider's websocket, or returns `None` when the session is stopped first. Every
/// provider takes its key as a bearer token on the upgrade request, never inside a message.
pub async fn dial(
    log: &SessionLog,
    url: &str,
    api_key: &str,
    stop_rx: &mut mpsc::UnboundedReceiver<()>,
) -> Result<Option<Socket>, String> {
    let request = bearer_request(url, api_key)?;
    log.log("websocket_handshake_start");
    let connect = tokio::time::timeout(
        Duration::from_secs(14),
        tokio_tungstenite::connect_async(request),
    );
    tokio::select! {
        result = connect => {
            let (socket, response) = result
                .map_err(|_| "websocket handshake timed out".to_string())?
                .map_err(|error| connect_error(&error))?;
            log.log(format!("websocket_handshake_ok status={}", response.status()));
            Ok(Some(socket))
        }
        _ = stop_rx.recv() => {
            log.log("websocket_handshake_cancelled");
            Ok(None)
        }
    }
}

/// How long a stopped session keeps listening for the end of its last utterance, the same
/// for every provider so a stop always settles at the same pace. A slower tail is given up.
pub const DRAIN_LIMIT: Duration = Duration::from_secs(2);
/// Past `DRAIN_LIMIT`, so it only ends a session whose socket hung on the way out.
const STOP_LIMIT: Duration = DRAIN_LIMIT.saturating_add(Duration::from_secs(2));

/// Reads what the server still owes after it was told to finish: the audio it already has
/// is transcribed after the stop, not before. Ends when `on_text` reports the server is
/// done, the socket closes, or `limit` passes; returns whether the server was done.
pub async fn drain(
    stream: &mut (impl Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin),
    limit: Duration,
    mut on_text: impl FnMut(&str) -> bool,
) -> bool {
    tokio::time::timeout(limit, async {
        while let Some(Ok(message)) = stream.next().await {
            match message {
                Message::Text(text) if on_text(&text) => break,
                Message::Close(_) => break,
                _ => {}
            }
        }
    })
    .await
    .is_ok()
}

fn bearer_request(url: &str, api_key: &str) -> Result<Request, String> {
    let mut request = url
        .into_client_request()
        .map_err(|error| format!("websocket request: {error}"))?;
    let mut value = HeaderValue::from_str(&format!("Bearer {api_key}"))
        .map_err(|_| "API key contains characters a request header cannot carry".to_string())?;
    value.set_sensitive(true);
    request.headers_mut().insert(AUTHORIZATION, value);
    Ok(request)
}

/// What testing a provider's key found. No reason travels with it: the interface has one
/// line for each.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Verdict {
    Ok,
    KeyRejected,
    Failed,
}

impl Verdict {
    /// A refusal by its status, on the upgrade or in a message: only the statuses that
    /// mean the key blame it, any other failure is the connection's.
    pub fn refused(status: u64) -> Verdict {
        if matches!(status, 401 | 403) {
            Verdict::KeyRejected
        } else {
            Verdict::Failed
        }
    }
}

/// How to test a provider's key through the endpoint its sessions use.
pub struct Probe {
    pub url: String,
    /// Sent once connected, for a server that says nothing until spoken to.
    pub opening: Vec<String>,
    /// Reads one server message; `None` keeps listening.
    pub judge: fn(&str) -> Option<Verdict>,
}

const PROBE_LIMIT: Duration = Duration::from_secs(10);

/// Where a provider refuses a bad key is not documented, so both places are read: the
/// upgrade response and the first messages after it.
pub async fn probe(probe: Probe, api_key: &str) -> Verdict {
    let log = SessionLog("probe".into());
    let verdict = tokio::time::timeout(PROBE_LIMIT, answer(&log, &probe, api_key))
        .await
        .unwrap_or(Verdict::Failed);
    log.log(format!("verdict={verdict:?}"));
    verdict
}

async fn answer(log: &SessionLog, probe: &Probe, api_key: &str) -> Verdict {
    let Ok(request) = bearer_request(&probe.url, api_key) else {
        return Verdict::Failed;
    };
    let mut socket = match tokio_tungstenite::connect_async(request).await {
        Ok((socket, _)) => socket,
        Err(error) => {
            // Not `connect_error`: the body can name the workspace or echo the key.
            log.log(match &error {
                tokio_tungstenite::tungstenite::Error::Http(response) => {
                    format!("handshake_refused status={}", response.status())
                }
                other => format!("handshake_failed {other}"),
            });
            return refusal(&error);
        }
    };
    for message in &probe.opening {
        if socket
            .send(Message::Text(message.as_str().into()))
            .await
            .is_err()
        {
            return Verdict::Failed;
        }
    }
    let mut verdict = Verdict::Failed;
    drain(&mut socket, PROBE_LIMIT, |text| {
        (probe.judge)(text).map(|found| verdict = found).is_some()
    })
    .await;
    let _ = socket.close(None).await;
    verdict
}

fn refusal(error: &tokio_tungstenite::tungstenite::Error) -> Verdict {
    match error {
        tokio_tungstenite::tungstenite::Error::Http(response) => {
            Verdict::refused(response.status().as_u16().into())
        }
        _ => Verdict::Failed,
    }
}

/// Judges a server that speaks the realtime protocol: it greets a connection it accepts,
/// and names a key it does not in `error.code`.
pub fn judge_realtime(text: &str) -> Option<Verdict> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    if value.get("type")?.as_str()? != "error" {
        return Some(Verdict::Ok);
    }
    let code = value
        .pointer("/error/code")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default();
    // OpenAI writes `invalid_api_key`, Alibaba both that and `InvalidApiKey`.
    let key_refused = code.replace('_', "").eq_ignore_ascii_case("invalidapikey");
    Some(if key_refused {
        Verdict::KeyRejected
    } else {
        Verdict::Failed
    })
}

/// What every translator reports, whatever its wire protocol. Providers speak this so the
/// controller never has to know which one it is reading.
pub enum Event {
    Ready,
    /// `text` is always the whole segment so far, never a delta: a provider whose wire
    /// protocol streams increments joins them itself.
    Fragment {
        kind: FragmentKind,
        text: String,
        final_fragment: bool,
    },
    Error(Failure),
    Closed(String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FragmentKind {
    Original,
    Translation,
}

impl Event {
    pub fn fragment(kind: FragmentKind, text: impl Into<String>, final_fragment: bool) -> Self {
        Self::Fragment {
            kind,
            text: text.into(),
            final_fragment,
        }
    }
}

/// Joins delta streams into the whole-segment snapshots that fragments must carry.
#[derive(Default)]
pub struct Joined {
    original: String,
    translation: String,
}

impl Joined {
    fn side(&mut self, kind: FragmentKind) -> &mut String {
        match kind {
            FragmentKind::Original => &mut self.original,
            FragmentKind::Translation => &mut self.translation,
        }
    }

    pub fn push(&mut self, kind: FragmentKind, delta: &str, events: &Events) {
        let side = self.side(kind);
        side.push_str(delta);
        events.emit(Event::fragment(kind, side.clone(), false));
    }

    /// Emits what has been joined as final, if anything.
    pub fn finish(&mut self, kind: FragmentKind, events: &Events) {
        let text = std::mem::take(self.side(kind));
        if !text.is_empty() {
            events.emit(Event::fragment(kind, text, true));
        }
    }

    /// Drops the joined text, for when the provider sends the final text itself.
    pub fn clear(&mut self, kind: FragmentKind) {
        self.side(kind).clear();
    }
}

/// A handshake the server refused carries its reason in the response body, which the
/// transport's own message drops in favour of the bare status line.
pub fn connect_error(error: &tokio_tungstenite::tungstenite::Error) -> String {
    use tokio_tungstenite::tungstenite::Error;
    let Error::Http(response) = error else {
        return format!("websocket connect: {error}");
    };
    let body = response
        .body()
        .as_deref()
        .map(String::from_utf8_lossy)
        .map(|body| body.trim().to_string())
        .filter(|body| !body.is_empty());
    match body {
        Some(body) => format!(
            "{} {}",
            response.status(),
            coded_error(&body).unwrap_or(body)
        ),
        None => format!("HTTP error: {}", response.status()),
    }
}

/// `{"code","message"}` at the top level or under `error`, which is how the providers here
/// shape a rejection; anything else is shown as sent.
fn coded_error(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let error = value.get("error").unwrap_or(&value);
    let field = |name: &str| {
        error
            .get(name)
            .and_then(|value| value.as_str())
            .filter(|value| !value.is_empty())
    };
    let parts = [field("code"), field("message")]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join(": "))
}

/// Carries provider events back to the controller. Cloneable so the session task and the
/// helpers it calls can all emit.
#[derive(Clone)]
pub struct Events(Arc<dyn Fn(Event) + Send + Sync>);

impl Events {
    pub fn callback(handler: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self(Arc::new(handler))
    }

    pub fn emit(&self, event: Event) {
        (self.0)(event);
    }
}

/// One live link to a translator. Providers differ entirely below this: wire format,
/// sample rate, how a stop is negotiated.
pub trait Connection: Send {
    fn send_audio(&self, pcm: Vec<u8>) -> Result<(), String>;
    fn stop(&self);
}

/// The connection of a session that takes its audio as it comes and is told to stop over
/// a channel each.
struct Channels {
    audio_tx: mpsc::UnboundedSender<Vec<u8>>,
    stop_tx: mpsc::UnboundedSender<()>,
}

impl Connection for Channels {
    fn send_audio(&self, pcm: Vec<u8>) -> Result<(), String> {
        self.audio_tx
            .send(pcm)
            .map_err(|error| format!("send audio failed: {error}"))
    }

    fn stop(&self) {
        let _ = self.stop_tx.send(());
    }
}

/// Why an engine failed, in its own words, under a code where the app acts on the cause
/// or has words of its own for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Failure {
    pub code: Option<String>,
    pub message: String,
}

impl Failure {
    pub fn coded(code: &str, message: impl Into<String>) -> Self {
        Failure {
            code: Some(code.into()),
            message: message.into(),
        }
    }

    pub fn is(&self, code: &str) -> bool {
        self.code.as_deref() == Some(code)
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Failure {
            code: None,
            message,
        }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

/// As the logs have it.
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.code {
            Some(code) => write!(f, "{code}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

fn redact(message: String, secrets: &[String]) -> String {
    secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(message, |message, secret| {
            message.replace(secret.as_str(), "[redacted]")
        })
}

struct Open {
    connection: Box<dyn Connection>,
    /// Dropped with the entry, which is how the session's task learns it was stopped.
    _stopped: oneshot::Sender<()>,
}

/// Every open connection, of every provider, behind ids the controller treats as opaque.
/// An entry drops itself when its task ends, so audio can never reach a closed one.
#[derive(Default)]
pub struct ProviderState {
    connections: Arc<Mutex<HashMap<u64, Open>>>,
    next_id: Mutex<u64>,
}

impl ProviderState {
    /// Runs one session: `details` opens its log, and however `run` ends, the controller
    /// hears `Closed` last, preceded by the error if there was one, and no later than
    /// `STOP_LIMIT` after a stop. Any of `secrets` the error echoes is masked before it is
    /// logged or shown.
    pub fn start<F, E>(
        &self,
        provider: &'static str,
        details: String,
        secrets: Vec<String>,
        connection: impl Connection + 'static,
        events: Events,
        run: impl FnOnce(SessionLog, Events) -> F + Send + 'static,
    ) -> u64
    where
        F: Future<Output = Result<(), E>> + Send,
        E: Into<Failure>,
    {
        let id = {
            let mut next = self.next_id.lock().unwrap();
            *next += 1;
            *next
        };
        let (stopped, stop_seen) = oneshot::channel();
        self.connections.lock().unwrap().insert(
            id,
            Open {
                connection: Box::new(connection),
                _stopped: stopped,
            },
        );
        let connections = self.connections.clone();
        tokio::spawn(async move {
            let log = SessionLog(format!("{provider}:{id}"));
            log.log(format!("start {details}"));
            let overrun = async {
                let _ = stop_seen.await;
                tokio::time::sleep(STOP_LIMIT).await;
            };
            let result = tokio::select! {
                result = run(log.clone(), events.clone()) => result,
                _ = overrun => {
                    log.log("stop_timed_out");
                    Ok(())
                }
            };
            if let Err(error) = result {
                let mut error = error.into();
                error.message = redact(error.message, &secrets);
                log.log(format!(
                    "failed error={}",
                    crate::diagnostics::field(&error.to_string())
                ));
                events.emit(Event::Error(error));
            }
            events.emit(Event::Closed("session_ended".into()));
            log.log("ended");
            if let Ok(mut open) = connections.lock() {
                open.remove(&id);
            }
        });
        id
    }

    pub fn send_audio(&self, id: u64, pcm: Vec<u8>) -> Result<(), String> {
        self.connections
            .lock()
            .map_err(|error| error.to_string())?
            .get(&id)
            .ok_or_else(|| format!("Session {id} not found"))?
            .connection
            .send_audio(pcm)
    }

    pub fn stop(&self, id: u64) {
        // The guard is released before the connection is told to stop, so a provider is
        // free to block in `stop` without stalling every other route.
        let closing = self
            .connections
            .lock()
            .ok()
            .and_then(|mut open| open.remove(&id));
        if let Some(open) = closing {
            open.connection.stop();
        }
    }
}

/// Fragments as `(side, text, final)`, in emission order.
#[cfg(test)]
pub(crate) type Collected = Arc<Mutex<Vec<(&'static str, String, bool)>>>;

#[cfg(test)]
pub(crate) fn collector() -> (Events, Collected) {
    let collected = Arc::new(Mutex::new(Vec::new()));
    let events = Events::callback({
        let collected = collected.clone();
        move |event| {
            if let Event::Fragment {
                kind,
                text,
                final_fragment,
            } = event
            {
                let side = match kind {
                    FragmentKind::Original => "original",
                    FragmentKind::Translation => "translation",
                };
                collected.lock().unwrap().push((side, text, final_fragment));
            }
        }
    });
    (events, collected)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts<const N: usize>(
        messages: [&str; N],
    ) -> impl Stream<Item = Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin {
        futures_util::stream::iter(messages.map(|message| Message::Text(message.into()))).map(Ok)
    }

    #[tokio::test]
    async fn draining_stops_at_the_message_that_ends_the_session() {
        let mut stream = texts(["tail", "done", "late"]);
        let mut seen = Vec::new();
        drain(&mut stream, DRAIN_LIMIT, |message| {
            seen.push(message.to_owned());
            message == "done"
        })
        .await;
        assert_eq!(seen, ["tail", "done"]);
    }

    #[tokio::test(start_paused = true)]
    async fn draining_gives_up_on_a_server_that_never_finishes() {
        let mut stream = texts(["tail"]).chain(futures_util::stream::pending());
        let mut seen = 0;
        drain(&mut stream, DRAIN_LIMIT, |_| {
            seen += 1;
            false
        })
        .await;
        assert_eq!(seen, 1);
    }

    struct Deaf;

    impl Connection for Deaf {
        fn send_audio(&self, _pcm: Vec<u8>) -> Result<(), String> {
            Ok(())
        }
        fn stop(&self) {}
    }

    #[tokio::test(start_paused = true)]
    async fn a_session_that_ignores_its_stop_is_still_closed() {
        let state = ProviderState::default();
        let (closed_tx, mut closed) = mpsc::unbounded_channel();
        let events = Events::callback(move |event| {
            if matches!(event, Event::Closed(_)) {
                let _ = closed_tx.send(());
            }
        });
        let id = state.start("test", String::new(), Vec::new(), Deaf, events, |_, _| {
            futures_util::future::pending::<Result<(), String>>()
        });
        tokio::time::sleep(STOP_LIMIT * 2).await;
        assert!(closed.try_recv().is_err());
        state.stop(id);
        tokio::time::sleep(STOP_LIMIT * 2).await;
        assert!(closed.try_recv().is_ok());
    }

    #[test]
    fn the_key_rides_the_upgrade_request_as_a_bearer_token() {
        let request = bearer_request("wss://example.com/ws", "secret").unwrap();
        let authorization = &request.headers()[AUTHORIZATION];
        assert_eq!(authorization, "Bearer secret");
        assert!(authorization.is_sensitive());
    }

    #[test]
    fn a_key_a_header_cannot_carry_is_refused_without_echoing_it() {
        let error = bearer_request("wss://example.com/ws", "sec\nret").unwrap_err();
        assert!(!error.contains("sec"));
    }

    #[test]
    fn a_failed_session_masks_every_secret_it_was_given() {
        let secrets = vec!["test-key".into(), "workspace-secret".into(), String::new()];
        assert_eq!(
            redact(
                "failed workspace-secret.cn-beijing.maas.aliyuncs.com with test-key".into(),
                &secrets
            ),
            "failed [redacted].cn-beijing.maas.aliyuncs.com with [redacted]"
        );
    }

    #[test]
    fn a_refused_upgrade_blames_the_key_only_for_the_statuses_that_mean_it() {
        use tokio_tungstenite::tungstenite::{http::Response, Error};
        let refused = |status: u16| {
            refusal(&Error::Http(
                Response::builder().status(status).body(None).unwrap(),
            ))
        };
        assert_eq!(refused(401), Verdict::KeyRejected);
        assert_eq!(refused(403), Verdict::KeyRejected);
        assert_eq!(refused(404), Verdict::Failed);
        assert_eq!(refused(503), Verdict::Failed);
        assert_eq!(refusal(&Error::ConnectionClosed), Verdict::Failed);
    }

    #[test]
    fn a_realtime_server_greets_a_good_key_and_names_a_bad_one() {
        for (event, verdict) in [
            (r#"{"type":"session.created"}"#, Some(Verdict::Ok)),
            (
                r#"{"type":"error","error":{"code":"invalid_api_key"}}"#,
                Some(Verdict::KeyRejected),
            ),
            (
                r#"{"type":"error","error":{"code":"InvalidApiKey"}}"#,
                Some(Verdict::KeyRejected),
            ),
            (
                r#"{"type":"error","error":{"code":"model_not_found"}}"#,
                Some(Verdict::Failed),
            ),
            (r#"{"type":"error"}"#, Some(Verdict::Failed)),
            ("not json", None),
        ] {
            assert_eq!(judge_realtime(event), verdict, "{event}");
        }
    }

    #[test]
    fn a_verdict_reaches_the_interface_in_its_spelling() {
        assert_eq!(
            serde_json::to_string(&Verdict::KeyRejected).unwrap(),
            r#""keyRejected""#
        );
    }

    #[test]
    fn a_refused_handshake_shows_the_reason_the_server_sent() {
        for (body, shown) in [
            (
                r#"{"code":"InvalidApiKey","message":"Invalid API-key provided.","request_id":"x"}"#,
                "InvalidApiKey: Invalid API-key provided.",
            ),
            (
                r#"{"error":{"code":"invalid_api_key","message":"Incorrect API key provided"}}"#,
                "invalid_api_key: Incorrect API key provided",
            ),
            ("Unauthorized", "Unauthorized"),
        ] {
            assert_eq!(coded_error(body).unwrap_or(body.into()), shown);
        }
    }
}
