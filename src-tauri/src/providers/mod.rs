pub mod openai_realtime;
pub mod qwen_realtime;
pub mod soniox_realtime;

use std::collections::HashMap;
use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::header::{HeaderValue, AUTHORIZATION};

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
    Error(String),
    Closed(String),
}

#[derive(Clone, Copy)]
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

fn redact(message: String, secrets: &[String]) -> String {
    secrets
        .iter()
        .filter(|secret| !secret.is_empty())
        .fold(message, |message, secret| {
            message.replace(secret.as_str(), "[redacted]")
        })
}

/// Every open connection, of every provider, behind ids the controller treats as opaque.
/// An entry drops itself when its task ends, so audio can never reach a closed one.
#[derive(Default)]
pub struct ProviderState {
    connections: Arc<Mutex<HashMap<u64, Box<dyn Connection>>>>,
    next_id: Mutex<u64>,
}

impl ProviderState {
    /// Runs one session: `details` opens its log, and however `run` ends, the controller
    /// hears `Closed` last, preceded by the error if there was one. Any of `secrets` the
    /// error echoes is masked before it is logged or shown.
    pub fn start<F>(
        &self,
        provider: &'static str,
        details: String,
        secrets: Vec<String>,
        connection: impl Connection + 'static,
        events: Events,
        run: impl FnOnce(SessionLog, Events) -> F + Send + 'static,
    ) -> u64
    where
        F: Future<Output = Result<(), String>> + Send,
    {
        let id = {
            let mut next = self.next_id.lock().unwrap();
            *next += 1;
            *next
        };
        self.connections
            .lock()
            .unwrap()
            .insert(id, Box::new(connection));
        let connections = self.connections.clone();
        tokio::spawn(async move {
            let log = SessionLog(format!("{provider}:{id}"));
            log.log(format!("start {details}"));
            if let Err(error) = run(log.clone(), events.clone()).await {
                let error = redact(error, &secrets);
                log.log(format!(
                    "failed error={}",
                    crate::diagnostics::field(&error)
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
        if let Some(connection) = closing {
            connection.stop();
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
