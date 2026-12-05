//! Room bookkeeping, kept separate from the WebSocket glue so it can be unit-tested.
//!
//! The relay never interprets playback. It keeps a few things per room: who is in it, the host's
//! latest `state` and `meta` messages (replayed to anyone who joins late), and a clock that all
//! members sync to with `ping`/`pong`. Everything else is forwarded.
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::mpsc::UnboundedSender;

pub const MAX_ROOMS: usize = 2000;
pub const MAX_MEMBERS: usize = 32;
pub const MAX_MESSAGE: usize = 256 * 1024;
/// A room whose host has gone is kept this long so the host can reconnect.
pub const HOST_GRACE: Duration = Duration::from_secs(30 * 60);
/// A room with nobody in it is kept this long.
pub const EMPTY_GRACE: Duration = Duration::from_secs(10 * 60);
/// Messages anyone may send per 10 seconds (state updates, pings, chat...). Excess is dropped.
pub const BURST: u32 = 50;
/// Song suggestions one listener may send per minute (each makes the host's Tempo search).
pub const SUGGESTS_PER_MINUTE: u32 = 10;
/// Skip / back / seek requests one listener may send per minute (when the host allows them).
pub const CONTROLS_PER_MINUTE: u32 = 30;
/// Blend messages (asking, sharing a taste snapshot, answering) one member may send per minute.
pub const BLENDS_PER_MINUTE: u32 = 8;
/// What this relay can do beyond the basics, so apps can tell an older relay apart.
pub const FEATURES: &[&str] = &["blend", "avatar"];
/// A profile picture: a small JPEG, PNG or WebP as a data: URL (Tempo sends about 3–6 KB).
pub const MAX_AVATAR: usize = 16 * 1024;

/// Counts events in a fixed time window.
struct Window {
    start: Instant,
    count: u32,
    len: Duration,
    max: u32,
}

impl Window {
    fn new(len: Duration, max: u32) -> Self {
        Self { start: Instant::now(), count: 0, len, max }
    }
    fn allow(&mut self) -> bool {
        if self.start.elapsed() > self.len {
            self.start = Instant::now();
            self.count = 0;
        }
        self.count += 1;
        self.count <= self.max
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    Host,
    Guest,
}

impl Role {
    fn as_str(self) -> &'static str {
        match self {
            Role::Host => "host",
            Role::Guest => "guest",
        }
    }
}

pub trait Outbox: Send {
    /// Returns false if the connection is gone.
    fn push(&self, msg: String) -> bool;
}

impl Outbox for UnboundedSender<String> {
    fn push(&self, msg: String) -> bool {
        self.send(msg).is_ok()
    }
}

struct Member {
    id: String,
    name: String,
    /// Profile picture (data: URL), or empty.
    avatar: String,
    role: Role,
    conn: u64,
    out: Box<dyn Outbox>,
    burst: Window,
    suggests: Window,
    controls: Window,
    blends: Window,
}

struct Room {
    secret: String,
    members: Vec<Member>,
    last_state: Option<String>,
    last_meta: Option<String>,
    host_gone_since: Option<Instant>,
    empty_since: Option<Instant>,
}

impl Room {
    fn host_online(&self) -> bool {
        self.members.iter().any(|m| m.role == Role::Host)
    }

    fn roster(&self) -> String {
        let members: Vec<Value> = self
            .members
            .iter()
            .map(|m| {
                let mut v = json!({ "id": m.id, "name": m.name, "role": m.role.as_str() });
                if !m.avatar.is_empty() {
                    v["avatar"] = json!(m.avatar);
                }
                v
            })
            .collect();
        json!({ "t": "members", "members": members, "hostOnline": self.host_online() }).to_string()
    }

    fn send_all(&self, msg: &str, except: Option<u64>) {
        for m in &self.members {
            if Some(m.conn) != except {
                m.out.push(msg.to_string());
            }
        }
    }

    fn send_role(&self, role: Role, msg: &str) {
        for m in self.members.iter().filter(|m| m.role == role) {
            m.out.push(msg.to_string());
        }
    }
}

pub struct JoinRequest {
    pub room: String,
    pub role: Role,
    pub id: String,
    pub name: String,
    pub secret: String,
}

#[derive(Default)]
pub struct Hub {
    rooms: Mutex<HashMap<String, Room>>,
    next_conn: Mutex<u64>,
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn valid_room_code(code: &str) -> bool {
    (4..=16).contains(&code.len()) && code.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn clean_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
    let n = n.trim();
    if n.is_empty() {
        "Listener".into()
    } else {
        n.to_string()
    }
}

/// A picture as a data: URL of a common image type, plain base64 and small; anything else is dropped.
fn clean_avatar(s: &str) -> String {
    let ok = ["data:image/jpeg;base64,", "data:image/png;base64,", "data:image/webp;base64,"]
        .iter()
        .find_map(|p| s.strip_prefix(p))
        .is_some_and(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')));
    if ok && s.len() <= MAX_AVATAR {
        s.to_string()
    } else {
        String::new()
    }
}

fn error(code: &str, message: &str) -> String {
    json!({ "t": "error", "code": code, "message": message }).to_string()
}

impl Hub {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a connection to a room. Returns the connection serial, or an error message (already
    /// formatted as an `error` frame) to send before closing.
    pub fn join(&self, req: JoinRequest, out: Box<dyn Outbox>) -> Result<u64, String> {
        self.join_with(req, out, false)
    }

    /// `soundcloud`: whether this relay offers SoundCloud to session members (told in `welcome`).
    pub fn join_with(&self, req: JoinRequest, out: Box<dyn Outbox>, soundcloud: bool) -> Result<u64, String> {
        let room_code = req.room.to_ascii_uppercase();
        if !valid_room_code(&room_code) {
            return Err(error("bad-room", "That room code isn't valid."));
        }
        let conn = {
            let mut n = self.next_conn.lock().unwrap();
            *n += 1;
            *n
        };
        let id = if req.id.is_empty() || req.id.len() > 64 { format!("c{conn}") } else { req.id.clone() };
        let name = clean_name(&req.name);

        let mut rooms = self.rooms.lock().unwrap();
        if !rooms.contains_key(&room_code) {
            if req.role != Role::Host {
                return Err(error("no-room", "That listening session doesn't exist or has ended."));
            }
            if req.secret.len() < 16 {
                return Err(error("bad-secret", "Host secret is too short."));
            }
            if rooms.len() >= MAX_ROOMS {
                return Err(error("full", "This relay is at capacity. Try again later."));
            }
            rooms.insert(
                room_code.clone(),
                Room {
                    secret: req.secret.clone(),
                    members: vec![],
                    last_state: None,
                    last_meta: None,
                    host_gone_since: None,
                    empty_since: None,
                },
            );
        }
        let room = rooms.get_mut(&room_code).expect("room exists");

        if req.role == Role::Host && room.secret != req.secret {
            return Err(error("bad-secret", "Only the person who started this session can host it."));
        }
        // Same client reconnecting: replace its old connection. A new host replaces the old host.
        room.members.retain(|m| m.id != id && !(req.role == Role::Host && m.role == Role::Host));
        if room.members.len() >= MAX_MEMBERS {
            return Err(error("full", "This listening session is full."));
        }

        let welcome = json!({
            "t": "welcome",
            "you": id,
            "role": req.role.as_str(),
            "room": room_code,
            "s": now_ms(),
            "hostOnline": req.role == Role::Host || room.host_online(),
            "soundcloud": soundcloud,
            "features": FEATURES,
        })
        .to_string();
        out.push(welcome);
        if req.role == Role::Guest {
            if let Some(m) = &room.last_meta {
                out.push(m.clone());
            }
            if let Some(s) = &room.last_state {
                out.push(s.clone());
            }
        }
        room.members.push(Member {
            id,
            name,
            avatar: String::new(),
            role: req.role,
            conn,
            out,
            burst: Window::new(Duration::from_secs(10), BURST),
            suggests: Window::new(Duration::from_secs(60), SUGGESTS_PER_MINUTE),
            controls: Window::new(Duration::from_secs(60), CONTROLS_PER_MINUTE),
            blends: Window::new(Duration::from_secs(60), BLENDS_PER_MINUTE),
        });
        room.empty_since = None;
        if req.role == Role::Host {
            room.host_gone_since = None;
            if room.members.len() > 1 {
                room.send_role(Role::Guest, &json!({ "t": "host-back" }).to_string());
            }
        }
        let roster = room.roster();
        room.send_all(&roster, None);
        Ok(conn)
    }

    pub fn leave(&self, room_code: &str, conn: u64) {
        let room_code = room_code.to_ascii_uppercase();
        let mut rooms = self.rooms.lock().unwrap();
        let Some(room) = rooms.get_mut(&room_code) else { return };
        let Some(pos) = room.members.iter().position(|m| m.conn == conn) else { return };
        let gone = room.members.remove(pos);
        if gone.role == Role::Host {
            room.host_gone_since = Some(Instant::now());
            room.send_all(&json!({ "t": "host-away" }).to_string(), None);
        }
        if room.members.is_empty() {
            room.empty_since = Some(Instant::now());
        }
        let roster = room.roster();
        room.send_all(&roster, None);
    }

    /// Handles one text frame from a member.
    pub fn message(&self, room_code: &str, conn: u64, text: &str) {
        if text.len() > MAX_MESSAGE {
            return;
        }
        let Ok(Value::Object(mut msg)) = serde_json::from_str::<Value>(text) else { return };
        let Some(kind) = msg.get("t").and_then(Value::as_str).map(String::from) else { return };
        let room_code = room_code.to_ascii_uppercase();

        let mut rooms = self.rooms.lock().unwrap();
        let Some(room) = rooms.get_mut(&room_code) else { return };
        let Some(me) = room.members.iter_mut().find(|m| m.conn == conn) else { return };
        if !me.burst.allow() {
            return; // flooding
        }
        if kind == "suggest" && !me.suggests.allow() {
            // not "error": that ends the session on the listener's side
            me.out.push(
                json!({ "t": "warn", "code": "slow-down", "message": "That's a lot of requests. Wait a minute before adding more songs." })
                    .to_string(),
            );
            return;
        }
        if kind == "blend" && !me.blends.allow() {
            me.out.push(json!({ "t": "warn", "code": "slow-down", "message": "Too many blends at once. Try again in a minute." }).to_string());
            return;
        }
        if kind == "control" && !me.controls.allow() {
            me.out.push(
                json!({ "t": "warn", "code": "slow-down", "message": "That's a lot of skipping. Give it a minute." }).to_string(),
            );
            return;
        }
        let (role, my_id, my_name) = (me.role, me.id.clone(), me.name.clone());

        if kind == "ping" {
            let pong = json!({ "t": "pong", "c": msg.get("c").cloned().unwrap_or(Value::Null), "s": now_ms() });
            me.out.push(pong.to_string());
            return;
        }

        msg.insert("from".into(), json!({ "id": my_id, "name": my_name }));
        msg.insert("s".into(), json!(now_ms()));
        let stamped = Value::Object(msg.clone()).to_string();

        match (role, kind.as_str()) {
            (Role::Host, "state") => {
                room.last_state = Some(stamped.clone());
                room.send_role(Role::Guest, &stamped);
            }
            (Role::Host, "meta") => {
                room.last_meta = Some(stamped.clone());
                room.send_role(Role::Guest, &stamped);
            }
            (Role::Host, "end") => {
                room.send_all(&stamped, Some(conn));
                rooms.remove(&room_code);
            }
            (_, "rename") => {
                if let Some(n) = msg.get("name").and_then(Value::as_str) {
                    let n = clean_name(n);
                    if let Some(m) = room.members.iter_mut().find(|m| m.conn == conn) {
                        m.name = n;
                    }
                    let roster = room.roster();
                    room.send_all(&roster, None);
                }
            }
            // A profile picture for the member list (an empty one removes it).
            (_, "profile") => {
                let a = clean_avatar(msg.get("avatar").and_then(Value::as_str).unwrap_or_default());
                if let Some(m) = room.members.iter_mut().find(|m| m.conn == conn) {
                    if m.avatar == a {
                        return;
                    }
                    m.avatar = a;
                }
                let roster = room.roster();
                room.send_all(&roster, None);
            }
            (Role::Guest, "suggest") => room.send_role(Role::Host, &stamped),
            // Skip / back / seek: the host decides whether to honour it.
            (Role::Guest, "control") => room.send_role(Role::Host, &stamped),
            (Role::Guest, "sync") => {
                // A guest asking for the latest state, e.g. after a hiccup
                if let (Some(s), Some(me)) = (&room.last_state, room.members.iter().find(|m| m.conn == conn)) {
                    me.out.push(s.clone());
                }
            }
            (_, "chat") | (_, "react") => room.send_all(&stamped, Some(conn)),
            // Blend: anyone asks everyone, and those who agree share a taste snapshot with the room.
            (_, "blend") => room.send_all(&stamped, Some(conn)),
            (Role::Host, "notice") => room.send_role(Role::Guest, &stamped),
            _ => {}
        }
    }

    /// Drops rooms that have been abandoned. Call periodically.
    pub fn sweep(&self) {
        let mut rooms = self.rooms.lock().unwrap();
        rooms.retain(|_, r| {
            let empty_expired = r.empty_since.is_some_and(|t| t.elapsed() > EMPTY_GRACE);
            let host_expired = r.host_gone_since.is_some_and(|t| t.elapsed() > HOST_GRACE);
            !(empty_expired || host_expired)
        });
    }

    pub fn room_info(&self, room_code: &str) -> Option<Value> {
        let rooms = self.rooms.lock().unwrap();
        let r = rooms.get(&room_code.to_ascii_uppercase())?;
        Some(json!({
            "room": room_code.to_ascii_uppercase(),
            "hostOnline": r.host_online(),
            "listeners": r.members.len(),
        }))
    }

    /// Whether `client_id` is connected to `room_code` right now.
    pub fn is_member(&self, room_code: &str, client_id: &str) -> bool {
        if client_id.is_empty() {
            return false;
        }
        let rooms = self.rooms.lock().unwrap();
        rooms.get(&room_code.to_ascii_uppercase()).is_some_and(|r| r.members.iter().any(|m| m.id == client_id))
    }

    pub fn room_count(&self) -> usize {
        self.rooms.lock().unwrap().len()
    }
}

/// Used by tests and by anything wanting to inspect frames.
pub fn parse(frame: &str) -> Map<String, Value> {
    match serde_json::from_str(frame) {
        Ok(Value::Object(m)) => m,
        _ => Map::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex as StdMutex};

    #[derive(Clone, Default)]
    struct Inbox(Arc<StdMutex<Vec<String>>>);
    impl Outbox for Inbox {
        fn push(&self, msg: String) -> bool {
            self.0.lock().unwrap().push(msg);
            true
        }
    }
    impl Inbox {
        fn kinds(&self) -> Vec<String> {
            self.0.lock().unwrap().iter().map(|f| parse(f)["t"].as_str().unwrap_or("").to_string()).collect()
        }
        fn last(&self, kind: &str) -> Option<Map<String, Value>> {
            self.0.lock().unwrap().iter().rev().map(|f| parse(f)).find(|m| m["t"] == kind)
        }
        fn clear(&self) {
            self.0.lock().unwrap().clear();
        }
    }

    const SECRET: &str = "0123456789abcdef0123";

    fn req(room: &str, role: Role, id: &str, secret: &str) -> JoinRequest {
        JoinRequest { room: room.into(), role, id: id.into(), name: id.into(), secret: secret.into() }
    }

    #[test]
    fn guest_cannot_create_room() {
        let hub = Hub::new();
        let err = hub.join(req("ABCD12", Role::Guest, "g", ""), Box::new(Inbox::default())).unwrap_err();
        assert!(err.contains("no-room"));
    }

    #[test]
    fn host_secret_is_enforced() {
        let hub = Hub::new();
        hub.join(req("ABCD12", Role::Host, "h", SECRET), Box::new(Inbox::default())).unwrap();
        let err = hub.join(req("ABCD12", Role::Host, "x", "wrong-secret-wrong-secret"), Box::new(Inbox::default()));
        assert!(err.unwrap_err().contains("bad-secret"));
    }

    #[test]
    fn late_joiner_gets_latest_state_and_meta() {
        let hub = Hub::new();
        let host = Inbox::default();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        hub.message("ROOM42", hc, r#"{"t":"meta","hostName":"Ben"}"#);
        hub.message("ROOM42", hc, r#"{"t":"state","seq":1}"#);
        hub.message("ROOM42", hc, r#"{"t":"state","seq":2}"#);

        let guest = Inbox::default();
        hub.join(req("room42", Role::Guest, "g", ""), Box::new(guest.clone())).unwrap();
        assert_eq!(guest.kinds()[..3], ["welcome", "meta", "state"]);
        assert_eq!(guest.last("state").unwrap()["seq"], 2);
        assert_eq!(guest.last("members").unwrap()["members"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn blends_go_to_everyone_else_and_are_rate_limited() {
        let hub = Hub::new();
        let host = Inbox::default();
        let g1 = Inbox::default();
        let g2 = Inbox::default();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        let c1 = hub.join(req("ROOM42", Role::Guest, "g1", ""), Box::new(g1.clone())).unwrap();
        hub.join(req("ROOM42", Role::Guest, "g2", ""), Box::new(g2.clone())).unwrap();
        assert_eq!(host.last("welcome").unwrap()["features"], json!(["blend", "avatar"]));
        hub.message("ROOM42", c1, r#"{"t":"blend","op":"ask","id":"ab12"}"#);
        assert_eq!(host.last("blend").unwrap()["from"]["id"], "g1");
        assert_eq!(g2.last("blend").unwrap()["op"], "ask");
        assert!(g1.last("blend").is_none(), "not echoed to the sender");
        hub.message("ROOM42", hc, r#"{"t":"blend","op":"share","id":"ab12","snap":[]}"#);
        assert_eq!(g1.last("blend").unwrap()["op"], "share");
        for _ in 0..BLENDS_PER_MINUTE {
            hub.message("ROOM42", c1, r#"{"t":"blend","op":"no","id":"x"}"#);
        }
        assert_eq!(g1.last("warn").unwrap()["code"], "slow-down");
    }

    #[test]
    fn profile_pictures_go_in_the_member_list() {
        let hub = Hub::new();
        let host = Inbox::default();
        let g1 = Inbox::default();
        hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        let c1 = hub.join(req("ROOM42", Role::Guest, "g1", ""), Box::new(g1.clone())).unwrap();
        let pic = "data:image/jpeg;base64,/9j/4AAQSkZJRg==";
        hub.message("ROOM42", c1, &json!({ "t": "profile", "avatar": pic }).to_string());
        let members = host.last("members").unwrap()["members"].clone();
        let me = members.as_array().unwrap().iter().find(|m| m["id"] == "g1").unwrap().clone();
        assert_eq!(me["avatar"], pic);
        assert!(members.as_array().unwrap().iter().find(|m| m["id"] == "h").unwrap().get("avatar").is_none());
        // not a picture, or too big: dropped
        hub.message("ROOM42", c1, r#"{"t":"profile","avatar":"javascript:alert(1)"}"#);
        let members = host.last("members").unwrap()["members"].clone();
        assert!(members.as_array().unwrap().iter().find(|m| m["id"] == "g1").unwrap().get("avatar").is_none());
        let big = format!("data:image/png;base64,{}", "A".repeat(MAX_AVATAR));
        assert_eq!(clean_avatar(&big), "");
        assert_eq!(clean_avatar("data:image/png;base64,ab\"c"), "");
    }

    #[test]
    fn routing() {
        let hub = Hub::new();
        let host = Inbox::default();
        let g1 = Inbox::default();
        let g2 = Inbox::default();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        let c1 = hub.join(req("ROOM42", Role::Guest, "g1", ""), Box::new(g1.clone())).unwrap();
        hub.join(req("ROOM42", Role::Guest, "g2", ""), Box::new(g2.clone())).unwrap();
        for i in [&host, &g1, &g2] {
            i.clear();
        }

        // guests can't publish state
        hub.message("ROOM42", c1, r#"{"t":"state","seq":99}"#);
        assert!(g2.kinds().is_empty() && host.kinds().is_empty());

        // suggestions go only to the host, stamped with the sender
        hub.message("ROOM42", c1, r#"{"t":"suggest","track":{"id":"sp:1"}}"#);
        let s = host.last("suggest").unwrap();
        assert_eq!(s["from"]["id"], "g1");
        assert!(g2.kinds().is_empty());

        // pong goes back to the sender only and carries the client's timestamp
        hub.message("ROOM42", c1, r#"{"t":"ping","c":123}"#);
        assert_eq!(g1.last("pong").unwrap()["c"], 123);
        assert!(g2.last("pong").is_none());

        // host state fans out to guests
        hub.message("ROOM42", hc, r#"{"t":"state","seq":3}"#);
        assert_eq!(g1.last("state").unwrap()["seq"], 3);
        assert_eq!(g2.last("state").unwrap()["seq"], 3);
        assert!(host.last("state").is_none());
    }

    #[test]
    fn reconnect_replaces_old_connection() {
        let hub = Hub::new();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(Inbox::default())).unwrap();
        let old = hub.join(req("ROOM42", Role::Guest, "g", ""), Box::new(Inbox::default())).unwrap();
        let fresh = Inbox::default();
        hub.join(req("ROOM42", Role::Guest, "g", ""), Box::new(fresh.clone())).unwrap();
        // the stale connection closing must not remove the fresh one
        hub.leave("ROOM42", old);
        hub.message("ROOM42", hc, r#"{"t":"state","seq":7}"#);
        assert_eq!(fresh.last("state").unwrap()["seq"], 7);
        assert_eq!(hub.room_info("ROOM42").unwrap()["listeners"], 2);
        assert!(hub.is_member("room42", "g"));
        assert!(!hub.is_member("ROOM42", "stranger"));
        assert!(!hub.is_member("NOPE99", "g"));
    }

    #[test]
    fn host_leaving_keeps_room_and_end_closes_it() {
        let hub = Hub::new();
        let g = Inbox::default();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(Inbox::default())).unwrap();
        hub.join(req("ROOM42", Role::Guest, "g", ""), Box::new(g.clone())).unwrap();
        hub.leave("ROOM42", hc);
        assert!(g.kinds().contains(&"host-away".to_string()));
        assert_eq!(hub.room_info("ROOM42").unwrap()["hostOnline"], false);

        let hc2 = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(Inbox::default())).unwrap();
        assert!(g.kinds().contains(&"host-back".to_string()));
        hub.message("ROOM42", hc2, r#"{"t":"end"}"#);
        assert!(g.kinds().contains(&"end".to_string()));
        assert!(hub.room_info("ROOM42").is_none());
    }

    #[test]
    fn control_requests_reach_only_the_host_and_are_rate_limited() {
        let hub = Hub::new();
        let host = Inbox::default();
        let g = Inbox::default();
        let other = Inbox::default();
        let hc = hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        let gc = hub.join(req("ROOM42", Role::Guest, "g", ""), Box::new(g.clone())).unwrap();
        hub.join(req("ROOM42", Role::Guest, "o", ""), Box::new(other.clone())).unwrap();
        host.clear();
        hub.message("ROOM42", gc, r#"{"t":"control","action":"next","trackId":"sp:1"}"#);
        let c = host.last("control").expect("host gets it");
        assert_eq!(c["action"], "next");
        assert!(c.contains_key("from"));
        assert!(other.last("control").is_none(), "other listeners don't");
        hub.message("ROOM42", hc, r#"{"t":"control","action":"next"}"#); // routed nowhere
        for _ in 0..(CONTROLS_PER_MINUTE + 5) {
            hub.message("ROOM42", gc, r#"{"t":"control","action":"seek","pos":10}"#);
        }
        let got = host.kinds().iter().filter(|k| *k == "control").count() as u32;
        assert_eq!(got, CONTROLS_PER_MINUTE);
        assert!(g.kinds().contains(&"warn".to_string()));
    }

    #[test]
    fn floods_and_suggestion_spam_are_dropped() {
        let hub = Hub::new();
        let host = Inbox::default();
        let g = Inbox::default();
        hub.join(req("ROOM42", Role::Host, "h", SECRET), Box::new(host.clone())).unwrap();
        let gc = hub.join(req("ROOM42", Role::Guest, "g", ""), Box::new(g.clone())).unwrap();
        host.clear();
        for _ in 0..20 {
            hub.message("ROOM42", gc, r#"{"t":"suggest","track":{"id":"sp:1"}}"#);
        }
        let got = host.kinds().iter().filter(|k| *k == "suggest").count();
        assert_eq!(got as u32, SUGGESTS_PER_MINUTE);
        assert!(g.kinds().contains(&"warn".to_string()));
        for _ in 0..200 {
            hub.message("ROOM42", gc, r#"{"t":"ping","c":1}"#);
        }
        let pongs = g.kinds().iter().filter(|k| *k == "pong").count() as u32;
        assert!(pongs < BURST, "{pongs}");
    }

    #[test]
    fn room_codes() {
        assert!(valid_room_code("K7Q2MX"));
        assert!(!valid_room_code("abc"));
        assert!(!valid_room_code("K7Q2/X"));
        assert!(!valid_room_code(&"A".repeat(17)));
    }
}
