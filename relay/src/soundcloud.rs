//! SoundCloud broker: lets everyone in a listening session search and play SoundCloud without
//! their own API keys. The relay holds the app's Client ID/Secret (environment variables), gets an
//! app-level token with the Client Credentials flow, and answers a few read-only API calls for
//! people who are currently in a session. The audio itself comes from SoundCloud's signed CDN links,
//! which the listener's Tempo downloads directly; the secret never leaves the relay.
use crate::hub::Hub;
use crate::keys::Keys;
use axum::body::Body;
use axum::extract::{Path, RawQuery, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

const API: &str = "https://api.soundcloud.com";
const AUTH: &str = "https://secure.soundcloud.com/oauth/token";
/// Query parameters a listener may pass through.
const ALLOWED_QUERY: &[&str] =
    &["q", "limit", "offset", "linked_partitioning", "access", "cursor", "page_size", "show_tracks"];

struct Token {
    access: String,
    refresh: Option<String>,
    expires: Instant,
}

pub struct Broker {
    http: reqwest::Client,
    no_redirect: reqwest::Client,
    id: String,
    secret: String,
    token: tokio::sync::Mutex<Option<Token>>,
}

impl Broker {
    pub fn new(id: String, secret: String) -> Self {
        let http = reqwest::Client::builder().user_agent("tempo-relay").build().expect("http client");
        let no_redirect = reqwest::Client::builder()
            .user_agent("tempo-relay")
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .expect("http client");
        Self { http, no_redirect, id, secret, token: Default::default() }
    }

    /// App token, cached; renewed with the refresh token where possible (SoundCloud limits how
    /// many new client-credentials tokens an app may create).
    async fn token(&self, force_new: bool) -> Result<String, String> {
        let mut slot = self.token.lock().await;
        if !force_new {
            if let Some(t) = slot.as_ref() {
                if Instant::now() < t.expires {
                    return Ok(t.access.clone());
                }
            }
        }
        let refresh = slot.as_ref().and_then(|t| t.refresh.clone());
        let mut res = None;
        if let Some(r) = refresh {
            let attempt = self
                .http
                .post(AUTH)
                .header("accept", "application/json; charset=utf-8")
                .form(&[
                    ("grant_type", "refresh_token"),
                    ("client_id", self.id.as_str()),
                    ("client_secret", self.secret.as_str()),
                    ("refresh_token", r.as_str()),
                ])
                .send()
                .await
                .map_err(|e| e.to_string())?;
            if attempt.status().is_success() {
                res = Some(attempt);
            }
        }
        let res = match res {
            Some(r) => r,
            None => self
                .http
                .post(AUTH)
                .basic_auth(&self.id, Some(&self.secret))
                .header("accept", "application/json; charset=utf-8")
                .form(&[("grant_type", "client_credentials")])
                .send()
                .await
                .map_err(|e| e.to_string())?,
        };
        let ok = res.status().is_success();
        let v: Value = res.json().await.unwrap_or(Value::Null);
        if !ok {
            return Err(format!(
                "SoundCloud auth failed: {}",
                v["error_description"].as_str().or(v["error"].as_str()).unwrap_or("unknown")
            ));
        }
        let access = v["access_token"].as_str().ok_or("SoundCloud returned no token")?.to_string();
        let secs = v["expires_in"].as_u64().unwrap_or(3600).saturating_sub(120).max(60);
        *slot = Some(Token {
            access: access.clone(),
            refresh: v["refresh_token"].as_str().map(String::from),
            expires: Instant::now() + Duration::from_secs(secs),
        });
        Ok(access)
    }
}

/// Which SoundCloud API paths a listener may ask for, as (path, kind).
pub fn allowed_path(path: &str) -> Option<&'static str> {
    let parts: Vec<&str> = path.trim_matches('/').split('/').collect();
    let urn_ok = |s: &str| !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b':');
    match parts.as_slice() {
        ["tracks"] => Some("search"),
        ["tracks", urn] if urn_ok(urn) => Some("track"),
        ["tracks", urn, "streams"] if urn_ok(urn) => Some("streams"),
        ["tracks", urn, "download"] if urn_ok(urn) => Some("download"),
        ["tracks", urn, "related"] if urn_ok(urn) => Some("search"),
        // artist pages
        ["users", urn] if urn_ok(urn) => Some("user"),
        ["users", urn, "tracks"] if urn_ok(urn) => Some("search"),
        ["users", urn, "playlists"] if urn_ok(urn) => Some("search"),
        // what an artist liked and reposted (both public on SoundCloud)
        ["users", urn, "likes", "tracks"] if urn_ok(urn) => Some("search"),
        ["users", urn, "reposts", "tracks"] if urn_ok(urn) => Some("search"),
        ["playlists", urn, "tracks"] if urn_ok(urn) => Some("search"),
        _ => None,
    }
}

pub fn filter_query(raw: Option<&str>) -> Vec<(String, String)> {
    let Some(raw) = raw else { return vec![] };
    url_pairs(raw).into_iter().filter(|(k, _)| ALLOWED_QUERY.contains(&k.as_str())).take(10).collect()
}

fn url_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), decode(v))
        })
        .collect()
}

fn decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < b.len() => {
                match u8::from_str_radix(std::str::from_utf8(&b[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(v) => {
                        out.push(v);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn json_error(status: StatusCode, msg: &str) -> Response {
    (status, axum::Json(json!({ "error": msg }))).into_response()
}

#[derive(Clone)]
pub struct ScState {
    pub hub: Arc<Hub>,
    pub broker: Option<Arc<Broker>>,
    pub keys: Option<Arc<Keys>>,
}

/// Who is asking: someone in a session, or a friend with an access key.
enum Caller {
    Member,
    Key(String),
}

fn caller(st: &ScState, headers: &HeaderMap) -> Option<Caller> {
    let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    if let Some(keys) = &st.keys {
        if let Some(info) = keys.verify(&h("x-tempo-key")) {
            return Some(Caller::Key(info.id));
        }
    }
    st.hub.is_member(&h("x-tempo-room"), &h("x-tempo-client")).then_some(Caller::Member)
}

const NO_ACCESS: &str = "SoundCloud through this relay needs an invite from its owner, or being in a listening session.";

/// `GET /soundcloud/config`: the app's Client ID (public), for signing in.
pub async fn config(State(st): State<ScState>, headers: HeaderMap) -> Response {
    let Some(broker) = &st.broker else {
        return json_error(StatusCode::NOT_FOUND, "This relay doesn't have SoundCloud set up.");
    };
    if !matches!(caller(&st, &headers), Some(Caller::Key(_))) {
        return json_error(StatusCode::FORBIDDEN, NO_ACCESS);
    }
    axum::Json(json!({ "clientId": broker.id })).into_response()
}

/// `POST /soundcloud/token`: finishes a friend's own SoundCloud sign-in (or refreshes it) by adding
/// the app secret, which only the relay has. Body: `{grantType, code, redirectUri, codeVerifier}`
/// or `{grantType: "refresh_token", refreshToken}`.
pub async fn token(State(st): State<ScState>, headers: HeaderMap, axum::Json(body): axum::Json<Value>) -> Response {
    let Some(broker) = &st.broker else {
        return json_error(StatusCode::NOT_FOUND, "This relay doesn't have SoundCloud set up.");
    };
    if !matches!(caller(&st, &headers), Some(Caller::Key(_))) {
        return json_error(StatusCode::FORBIDDEN, NO_ACCESS);
    }
    let s = |k: &str| body[k].as_str().unwrap_or("").to_string();
    let mut form: Vec<(&str, String)> = vec![("client_id", broker.id.clone()), ("client_secret", broker.secret.clone())];
    match s("grantType").as_str() {
        "authorization_code" => {
            // Only Tempo's own local sign-in page may receive codes.
            if !s("redirectUri").starts_with("http://127.0.0.1:") {
                return json_error(StatusCode::BAD_REQUEST, "Unexpected redirect URI.");
            }
            form.extend([
                ("grant_type", "authorization_code".to_string()),
                ("code", s("code")),
                ("redirect_uri", s("redirectUri")),
                ("code_verifier", s("codeVerifier")),
            ]);
        }
        "refresh_token" => form.extend([("grant_type", "refresh_token".to_string()), ("refresh_token", s("refreshToken"))]),
        _ => return json_error(StatusCode::BAD_REQUEST, "Unsupported grant type."),
    }
    let res = match broker.http.post(AUTH).header("accept", "application/json; charset=utf-8").form(&form).send().await {
        Ok(r) => r,
        Err(e) => return json_error(StatusCode::BAD_GATEWAY, &e.to_string()),
    };
    let code = StatusCode::from_u16(res.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
    let v: Value = res.json().await.unwrap_or(Value::Null);
    (code, axum::Json(v)).into_response()
}

/// `POST /soundcloud/keys` with `Authorization: Bearer <ADMIN_KEY>` and `{name}`: creates an invite.
pub async fn create_key(State(st): State<ScState>, headers: HeaderMap, axum::Json(body): axum::Json<Value>) -> Response {
    let Some(keys) = &st.keys else {
        return json_error(StatusCode::NOT_FOUND, "Set ADMIN_KEY on the relay to create invites.");
    };
    let presented = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .unwrap_or("");
    if !keys.admin_ok(presented) {
        return json_error(StatusCode::UNAUTHORIZED, "Wrong admin key.");
    }
    let (key, id) = keys.issue(body["name"].as_str().unwrap_or(""));
    axum::Json(json!({ "key": key, "id": id, "soundcloud": st.broker.is_some() })).into_response()
}

/// `GET /sc/{*path}` with headers `x-tempo-room` and `x-tempo-client` naming a current session member.
pub async fn proxy(
    State(st): State<ScState>,
    Path(path): Path<String>,
    RawQuery(raw): RawQuery,
    headers: HeaderMap,
) -> Response {
    let Some(broker) = st.broker.clone() else {
        return json_error(StatusCode::NOT_FOUND, "This relay doesn't have SoundCloud set up.");
    };
    let Some(who) = caller(&st, &headers) else {
        return json_error(StatusCode::FORBIDDEN, NO_ACCESS);
    };
    let Some(kind) = allowed_path(&path) else {
        return json_error(StatusCode::NOT_FOUND, "Not available through the relay.");
    };
    // Each invite gets a daily play allowance and an hourly request allowance, so one person can't
    // use up the app's shared limits.
    if let (Caller::Key(id), Some(keys)) = (&who, &st.keys) {
        if !keys.allow_request(id) {
            return json_error(StatusCode::TOO_MANY_REQUESTS, "Too many SoundCloud requests through this relay. Try again in a while.");
        }
    }
    if let (Caller::Key(id), "streams" | "download", Some(keys)) = (&who, kind, &st.keys) {
        if !keys.allow_play(id) {
            return json_error(StatusCode::TOO_MANY_REQUESTS, "You've reached today's SoundCloud limit on this relay. It resets at midnight UTC.");
        }
    }
    let url = format!("{API}/{}", path.trim_matches('/'));
    let query = if kind == "search" { filter_query(raw.as_deref()) } else { vec![] };

    for attempt in 0..2 {
        let token = match broker.token(attempt == 1).await {
            Ok(t) => t,
            Err(e) => return json_error(StatusCode::BAD_GATEWAY, &e),
        };
        let client = if kind == "download" { &broker.no_redirect } else { &broker.http };
        let res = match client
            .get(&url)
            .query(&query)
            .header("Authorization", format!("OAuth {token}"))
            .header("accept", "application/json; charset=utf-8")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => return json_error(StatusCode::BAD_GATEWAY, &e.to_string()),
        };
        let status = res.status();
        if status.as_u16() == 401 && attempt == 0 {
            continue; // token revoked or expired early: get a fresh one
        }
        if kind == "download" && status.is_redirection() {
            let loc = res.headers().get("location").and_then(|l| l.to_str().ok()).unwrap_or("").to_string();
            return axum::Json(json!({ "redirectUri": loc })).into_response();
        }
        let code = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        let body = res.bytes().await.unwrap_or_default();
        return Response::builder()
            .status(code)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .body(Body::from(body))
            .unwrap_or_else(|_| json_error(StatusCode::BAD_GATEWAY, "bad response"));
    }
    json_error(StatusCode::BAD_GATEWAY, "SoundCloud rejected the relay's credentials.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_read_only_track_paths() {
        assert_eq!(allowed_path("tracks"), Some("search"));
        assert_eq!(allowed_path("/tracks/soundcloud:tracks:123/streams"), Some("streams"));
        assert_eq!(allowed_path("tracks/soundcloud:tracks:123/download"), Some("download"));
        assert_eq!(allowed_path("tracks/soundcloud:tracks:123"), Some("track"));
        assert_eq!(allowed_path("me"), None);
        assert_eq!(allowed_path("me/likes/tracks"), None);
        assert_eq!(allowed_path("users/soundcloud:users:9"), Some("user"));
        assert_eq!(allowed_path("users/soundcloud:users:9/tracks"), Some("search"));
        assert_eq!(allowed_path("users/soundcloud:users:9/followings"), None);
        assert_eq!(allowed_path("users/soundcloud:users:9/likes/tracks"), Some("search"));
        assert_eq!(allowed_path("users/soundcloud:users:9/reposts/tracks"), Some("search"));
        assert_eq!(allowed_path("users/soundcloud:users:9/likes/playlists"), None);
        assert_eq!(allowed_path("tracks/../me"), None);
        assert_eq!(allowed_path("tracks/1/comments"), None);
        assert_eq!(allowed_path("playlists/1"), None);
    }

    #[test]
    fn query_is_filtered_and_decoded() {
        let q = filter_query(Some("q=daft%20punk+live&limit=20&client_secret=x&access=playable%2Cpreview"));
        assert_eq!(
            q,
            vec![
                ("q".to_string(), "daft punk live".to_string()),
                ("limit".to_string(), "20".to_string()),
                ("access".to_string(), "playable,preview".to_string()),
            ]
        );
        assert_eq!(decode("100%"), "100%");
        assert_eq!(decode("%zz"), "%zz");
    }
}
