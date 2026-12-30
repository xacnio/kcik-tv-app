//! Kick's realtime service: the Centrifugo JSON protocol frames, the token requests and the
//! envelope Kick wraps its Pusher-style events in.

use crate::http::Request;
use serde_json::{Map, Value};

pub const DEFAULT_WS_URL: &str = "wss://realtime.us-east-1.platform.kick.com/connection/websocket";
pub const PROVIDER_CENTRIFUGO: &str = "centrifugo";
/// Subscribe flag the Kick web client sends with every subscription.
pub const SUBSCRIBE_FLAG: i64 = 1;
/// Centrifugo "already subscribed" error code.
pub const ERROR_ALREADY_SUBSCRIBED: i64 = 105;
/// Server unsubscribe codes from here on mean the client should resubscribe.
pub const UNSUBSCRIBE_RESUBSCRIBE_MIN: i64 = 2500;

pub const CONNECTION_URL: &str = "https://web.kick.com/api/v1/realtime/connection";
pub const CONNECTION_TOKEN_URL: &str = "https://web.kick.com/api/v1/realtime/auth/connection";
pub const CHANNEL_TOKEN_URL: &str = "https://web.kick.com/api/v1/realtime/auth/channel";

/// The answer to a server ping (an empty object).
pub const PONG: &str = "{}";
/// The server ping interval when the connect result does not say.
pub const DEFAULT_SERVER_PING_MS: u64 = 25_000;

fn js(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into())
}

/// `{"<method>":<params>,"id":<id>}`, the field order the Kotlin client sent.
pub fn command(id: u32, method: &str, params: &str) -> String {
    format!("{{\"{method}\":{params},\"id\":{id}}}")
}

pub fn connect_command(id: u32, token: &str) -> String {
    command(id, "connect", &format!("{{\"token\":{},\"name\":\"js\"}}", js(token)))
}

pub fn subscribe_command(id: u32, channel: &str, token: Option<&str>) -> String {
    let token = token.map(|t| format!(",\"token\":{}", js(t))).unwrap_or_default();
    command(id, "subscribe", &format!("{{\"channel\":{}{token},\"flag\":{SUBSCRIBE_FLAG}}}", js(channel)))
}

pub fn unsubscribe_command(id: u32, channel: &str) -> String {
    command(id, "unsubscribe", &format!("{{\"channel\":{}}}", js(channel)))
}

pub fn refresh_command(id: u32, token: &str) -> String {
    command(id, "refresh", &format!("{{\"token\":{}}}", js(token)))
}

pub fn sub_refresh_command(id: u32, channel: &str, token: &str) -> String {
    command(id, "sub_refresh", &format!("{{\"channel\":{},\"token\":{}}}", js(channel), js(token)))
}

/// Refresh tokens a bit before they expire (`ttl` is in seconds).
pub fn refresh_delay_ms(ttl_seconds: i64) -> u64 {
    (ttl_seconds - 60).max(ttl_seconds * 4 / 5).max(5) as u64 * 1000
}

/// The token's ttl in seconds when a connect/subscribe/refresh result says it expires.
pub fn expiring_ttl(result: Option<&Map<String, Value>>) -> Option<i64> {
    let result = result?;
    if result.get("expires").and_then(as_bool) != Some(true) {
        return None;
    }
    result.get("ttl").and_then(as_i64)
}

/// The server's ping interval from the connect result (`ping` is in seconds).
pub fn server_ping_ms(result: &Map<String, Value>) -> u64 {
    result.get("ping").and_then(as_i64).map(|p| p.max(0) as u64 * 1000).unwrap_or(DEFAULT_SERVER_PING_MS)
}

/// Centrifugo batches several replies and pushes into one frame, newline-separated.
pub fn frame_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split('\n').filter(|l| !l.trim().is_empty())
}

#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// `{}`: answer with [`PONG`].
    Ping,
    Push(Push),
    Reply(Reply),
    /// Neither a push nor a reply with an id.
    Ignored,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Reply {
    pub id: i64,
    pub error: Option<Map<String, Value>>,
    body: Map<String, Value>,
}

impl Reply {
    /// The result object under `key` (`connect`, `subscribe`, `refresh`, `sub_refresh`).
    pub fn result(&self, key: &str) -> Option<&Map<String, Value>> {
        self.body.get(key).and_then(Value::as_object)
    }

    pub fn error_code(&self) -> Option<i64> {
        self.error.as_ref()?.get("code").and_then(as_i64)
    }

    pub fn error_text(&self) -> String {
        self.error.as_ref().map(|e| Value::Object(e.clone()).to_string()).unwrap_or_else(|| "null".into())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Push {
    /// A Kick event published on `channel`.
    Publication(Publication),
    /// The server dropped the subscription; codes >= [`UNSUBSCRIBE_RESUBSCRIBE_MIN`] ask for a resubscribe.
    Unsubscribe { channel: Option<String>, code: i64 },
    /// The close frame follows and drives the reconnect.
    Disconnect { channel: Option<String>, info: String },
    Other { channel: Option<String> },
}

/// One Kick event: the Pusher-style `{event, data}` payload of a publication.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Publication {
    pub channel: Option<String>,
    pub event: Option<String>,
    /// Usually a JSON string; a raw object is passed on as its JSON text.
    pub data: Option<String>,
}

/// Decodes one line of a frame.
pub fn parse_frame(line: &str) -> Result<Frame, String> {
    let value: Value = serde_json::from_str(line).map_err(|e| e.to_string())?;
    let Value::Object(mut frame) = value else {
        return Err(format!("not an object: {line}"));
    };
    if frame.is_empty() {
        return Ok(Frame::Ping);
    }
    if let Some(Value::Object(push)) = frame.get("push") {
        return Ok(Frame::Push(parse_push(push)));
    }
    let Some(id) = frame.get("id").filter(|v| is_primitive(v)).and_then(as_i64) else {
        return Ok(Frame::Ignored);
    };
    let error = match frame.remove("error") {
        Some(Value::Object(e)) => Some(e),
        _ => None,
    };
    Ok(Frame::Reply(Reply { id, error, body: frame }))
}

fn parse_push(push: &Map<String, Value>) -> Push {
    let channel = push.get("channel").filter(|v| is_primitive(v)).and_then(primitive_string);
    if let Some(Value::Object(publication)) = push.get("pub") {
        let Some(Value::Object(payload)) = publication.get("data") else {
            return Push::Other { channel };
        };
        let event = payload.get("event").filter(|v| is_primitive(v)).and_then(primitive_string);
        let data = payload.get("data").and_then(data_string);
        return Push::Publication(Publication { channel, event, data });
    }
    if let Some(Value::Object(unsub)) = push.get("unsubscribe") {
        let code = unsub.get("code").and_then(as_i64).unwrap_or(0);
        return Push::Unsubscribe { channel, code };
    }
    if let Some(Value::Object(disconnect)) = push.get("disconnect") {
        return Push::Disconnect { channel, info: Value::Object(disconnect.clone()).to_string() };
    }
    Push::Other { channel }
}

fn is_primitive(v: &Value) -> bool {
    matches!(v, Value::String(_) | Value::Number(_) | Value::Bool(_))
}

/// Gson's `asString` on a primitive.
fn primitive_string(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Event data: a JSON string as is, any other value as its JSON text, null as none.
fn data_string(v: &Value) -> Option<String> {
    match v {
        Value::Null => None,
        Value::Array(_) | Value::Object(_) => Some(v.to_string()),
        _ => primitive_string(v),
    }
}

fn as_i64(v: &Value) -> Option<i64> {
    match v {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f as i64)),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn as_bool(v: &Value) -> Option<bool> {
    match v {
        Value::Bool(b) => Some(*b),
        Value::String(s) => Some(s.eq_ignore_ascii_case("true")),
        _ => None,
    }
}

fn realtime_post(url: &str, auth_header: Option<&str>, body: String) -> Request {
    Request::post(url).auth(auth_header).header("Accept", "application/json").json(body)
}

/// Asks Kick which realtime server to use.
pub fn connection_lookup_request(auth_header: Option<&str>, client_id: &str) -> Request {
    let body = format!(
        "{{\"client\":{{\"id\":{},\"type\":\"web\"}},\"capabilities\":{{\"accepted_providers\":[{{\"provider\":\"{PROVIDER_CENTRIFUGO}\"}}]}}}}",
        js(client_id)
    );
    realtime_post(CONNECTION_URL, auth_header, body)
}

/// A connection token; guests send a random client id and no Authorization.
pub fn connection_token_request(auth_header: Option<&str>, client_id: &str) -> Request {
    realtime_post(CONNECTION_TOKEN_URL, auth_header, format!("{{\"client_id\":{}}}", js(client_id)))
}

/// A subscription token for a private channel (needs a login).
pub fn channel_token_request(auth_header: &str, channel: &str) -> Request {
    realtime_post(CHANNEL_TOKEN_URL, Some(auth_header), format!("{{\"channel\":{}}}", js(channel)))
}

/// The Centrifugo websocket URL from the connection lookup's answer.
pub fn parse_connection_url(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.get("data")?
        .get("connections")?
        .as_array()?
        .iter()
        .find(|c| c.get("provider").and_then(Value::as_str) == Some(PROVIDER_CENTRIFUGO))?
        .get("credentials")?
        .get("url")?
        .as_str()
        .map(str::to_string)
}

/// `data.token` of a token answer.
pub fn parse_token(body: &str) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    v.get("data")?.get("token")?.as_str().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_keep_kotlin_field_order() {
        assert_eq!(connect_command(1, "tok"), r#"{"connect":{"token":"tok","name":"js"},"id":1}"#);
        assert_eq!(
            subscribe_command(2, "chatrooms.1.v2", None),
            r#"{"subscribe":{"channel":"chatrooms.1.v2","flag":1},"id":2}"#
        );
        assert_eq!(
            subscribe_command(3, "private-chatroom_1", Some("t\"k")),
            r#"{"subscribe":{"channel":"private-chatroom_1","token":"t\"k","flag":1},"id":3}"#
        );
        assert_eq!(unsubscribe_command(4, "channel.9"), r#"{"unsubscribe":{"channel":"channel.9"},"id":4}"#);
        assert_eq!(refresh_command(5, "x"), r#"{"refresh":{"token":"x"},"id":5}"#);
        assert_eq!(
            sub_refresh_command(6, "private-livestream.2", "y"),
            r#"{"sub_refresh":{"channel":"private-livestream.2","token":"y"},"id":6}"#
        );
    }

    #[test]
    fn refresh_delay() {
        assert_eq!(refresh_delay_ms(3600), 3_540_000);
        assert_eq!(refresh_delay_ms(100), 80_000);
        assert_eq!(refresh_delay_ms(3), 5_000);
        let r: Map<String, Value> = serde_json::from_str(r#"{"expires":true,"ttl":120}"#).unwrap();
        assert_eq!(expiring_ttl(Some(&r)), Some(120));
        let r: Map<String, Value> = serde_json::from_str(r#"{"ttl":120}"#).unwrap();
        assert_eq!(expiring_ttl(Some(&r)), None);
    }

    #[test]
    fn ping_and_lines() {
        assert_eq!(parse_frame("{}").unwrap(), Frame::Ping);
        let lines: Vec<_> = frame_lines("{}\n\n{\"id\":1}\n ").collect();
        assert_eq!(lines, ["{}", "{\"id\":1}"]);
        assert!(parse_frame("nope").is_err());
    }

    #[test]
    fn replies() {
        let Frame::Reply(r) = parse_frame(r#"{"id":1,"connect":{"client":"c","ping":25,"expires":true,"ttl":60}}"#).unwrap()
        else {
            panic!()
        };
        assert_eq!(r.id, 1);
        assert!(r.error.is_none());
        assert_eq!(r.result("connect").unwrap()["ping"], 25);
        let Frame::Reply(r) = parse_frame(r#"{"id":7,"error":{"code":105,"message":"already subscribed"}}"#).unwrap() else {
            panic!()
        };
        assert_eq!(r.error_code(), Some(105));
        assert_eq!(parse_frame(r#"{"connect":{}}"#).unwrap(), Frame::Ignored);
    }

    #[test]
    fn publications() {
        let line = r#"{"push":{"channel":"chatrooms.1.v2","pub":{"data":{"event":"App\\Events\\ChatMessageEvent","data":"{\"id\":\"m\"}"}}}}"#;
        let Frame::Push(Push::Publication(p)) = parse_frame(line).unwrap() else { panic!() };
        assert_eq!(p.channel.as_deref(), Some("chatrooms.1.v2"));
        assert_eq!(p.event.as_deref(), Some("App\\Events\\ChatMessageEvent"));
        assert_eq!(p.data.as_deref(), Some(r#"{"id":"m"}"#));

        let raw = r#"{"push":{"channel":"c","pub":{"data":{"event":"E","data":{"a":1}}}}}"#;
        let Frame::Push(Push::Publication(p)) = parse_frame(raw).unwrap() else { panic!() };
        assert_eq!(p.data.as_deref(), Some(r#"{"a":1}"#));

        let null = r#"{"push":{"pub":{"data":{"event":"E","data":null}}}}"#;
        let Frame::Push(Push::Publication(p)) = parse_frame(null).unwrap() else { panic!() };
        assert_eq!((p.channel, p.data), (None, None));

        let not_obj = r#"{"push":{"channel":"c","pub":{"data":"x"}}}"#;
        assert_eq!(parse_frame(not_obj).unwrap(), Frame::Push(Push::Other { channel: Some("c".into()) }));
    }

    #[test]
    fn unsubscribe_and_disconnect() {
        let u = r#"{"push":{"channel":"c","unsubscribe":{"code":2500}}}"#;
        assert_eq!(parse_frame(u).unwrap(), Frame::Push(Push::Unsubscribe { channel: Some("c".into()), code: 2500 }));
        let u = r#"{"push":{"channel":"c","unsubscribe":{}}}"#;
        assert_eq!(parse_frame(u).unwrap(), Frame::Push(Push::Unsubscribe { channel: Some("c".into()), code: 0 }));
        let d = r#"{"push":{"disconnect":{"code":3000,"reason":"x"}}}"#;
        assert!(matches!(parse_frame(d).unwrap(), Frame::Push(Push::Disconnect { .. })));
    }

    #[test]
    fn token_requests_and_answers() {
        let r = connection_lookup_request(None, "abc");
        assert_eq!(r.url, CONNECTION_URL);
        assert!(r.headers.iter().all(|(n, _)| n != "Authorization"));
        assert_eq!(
            r.body.as_deref(),
            Some(r#"{"client":{"id":"abc","type":"web"},"capabilities":{"accepted_providers":[{"provider":"centrifugo"}]}}"#)
        );
        let r = connection_token_request(Some("Bearer t"), "5");
        assert_eq!(r.body.as_deref(), Some(r#"{"client_id":"5"}"#));
        assert!(r.headers.contains(&("Authorization".into(), "Bearer t".into())));
        let r = channel_token_request("Bearer t", "private-chatroom_1");
        assert_eq!(r.body.as_deref(), Some(r#"{"channel":"private-chatroom_1"}"#));

        let body = r#"{"data":{"connections":[{"provider":"pusher","credentials":{"url":"x"}},{"provider":"centrifugo","credentials":{"url":"wss://a/b"}}]}}"#;
        assert_eq!(parse_connection_url(body).as_deref(), Some("wss://a/b"));
        assert_eq!(parse_connection_url(r#"{"data":null}"#), None);
        assert_eq!(parse_token(r#"{"data":{"token":"jwt"},"message":"ok"}"#).as_deref(), Some("jwt"));
        assert_eq!(parse_token("<html>"), None);
    }
}
