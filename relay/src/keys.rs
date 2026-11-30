//! Personal SoundCloud access keys for friends.
//!
//! A key is signed with the relay's `ADMIN_KEY` (HMAC-SHA256), so the relay doesn't need to store
//! anything: it can check any key it's shown. That matters on hosts like Render's free tier, whose
//! disk is wiped on every restart.
//!
//! Format: `tk1.<id>.<name>.<signature>` (name and signature are base64url).
//! Revoke a key by adding its id to `REVOKED_KEYS` (comma-separated), or every key at once by
//! changing `ADMIN_KEY`.
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use base64::Engine;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

type HmacSha256 = Hmac<Sha256>;

pub struct Keys {
    admin: String,
    revoked: HashSet<String>,
    daily_limit: u32,
    /// key id -> (day number, stream requests that day)
    usage: Mutex<HashMap<String, (u64, u32)>>,
    /// key id -> (hour number, API requests that hour)
    hourly: Mutex<HashMap<String, (u64, u32)>>,
}

/// API requests (search, pages, lookups) per invite per hour.
pub const HOURLY_REQUESTS: u32 = 900;

#[derive(Debug, Clone, PartialEq)]
pub struct KeyInfo {
    pub id: String,
    pub name: String,
}

fn sign(admin: &str, payload: &str) -> Vec<u8> {
    let mut mac = HmacSha256::new_from_slice(admin.as_bytes()).expect("hmac takes any key length");
    mac.update(payload.as_bytes());
    mac.finalize().into_bytes()[..18].to_vec()
}

impl Keys {
    pub fn new(admin: String, revoked: &str, daily_limit: u32) -> Self {
        Self {
            admin,
            revoked: revoked.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
            daily_limit,
            usage: Mutex::new(HashMap::new()),
            hourly: Mutex::new(HashMap::new()),
        }
    }

    pub fn admin_ok(&self, presented: &str) -> bool {
        // constant-time comparison via HMAC of both sides
        !presented.is_empty() && sign(&self.admin, presented) == sign(&self.admin, &self.admin)
    }

    pub fn issue(&self, name: &str) -> (String, String) {
        let name: String = name.chars().filter(|c| !c.is_control()).take(40).collect();
        let name = if name.trim().is_empty() { "friend".to_string() } else { name.trim().to_string() };
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let id = format!("{:010x}", (nanos ^ (nanos >> 23)) as u64 & 0xff_ffff_ffff);
        let payload = format!("tk1.{id}.{}", B64.encode(name.as_bytes()));
        let sig = B64.encode(sign(&self.admin, &payload));
        (format!("{payload}.{sig}"), id)
    }

    pub fn verify(&self, key: &str) -> Option<KeyInfo> {
        let key = key.trim();
        if key.len() > 200 {
            return None;
        }
        let (payload, sig) = key.rsplit_once('.')?;
        let mut parts = payload.split('.');
        let (Some("tk1"), Some(id), Some(name), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
            return None;
        };
        let sig = B64.decode(sig).ok()?;
        if sig.len() < 16 {
            return None;
        }
        let mut mac = HmacSha256::new_from_slice(self.admin.as_bytes()).ok()?;
        mac.update(payload.as_bytes());
        mac.verify_truncated_left(&sig).ok()?;
        if self.revoked.contains(id) {
            return None;
        }
        let name = String::from_utf8(B64.decode(name).ok()?).ok()?;
        Some(KeyInfo { id: id.to_string(), name })
    }

    /// Counts one API request for this key; false once it's over the hourly limit.
    pub fn allow_request(&self, id: &str) -> bool {
        let hour = crate::hub::now_ms() / 3_600_000;
        let mut m = self.hourly.lock().unwrap();
        let e = m.entry(id.to_string()).or_insert((hour, 0));
        if e.0 != hour {
            *e = (hour, 0);
        }
        e.1 += 1;
        e.1 <= HOURLY_REQUESTS
    }

    /// Counts one play for this key; false once it's over the daily limit.
    pub fn allow_play(&self, id: &str) -> bool {
        let day = crate::hub::now_ms() / 86_400_000;
        let mut usage = self.usage.lock().unwrap();
        let entry = usage.entry(id.to_string()).or_insert((day, 0));
        if entry.0 != day {
            *entry = (day, 0);
        }
        if entry.1 >= self.daily_limit {
            return false;
        }
        entry.1 += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issued_keys_verify_and_carry_the_name() {
        let k = Keys::new("an-admin-key-that-is-long".into(), "", 10);
        let (key, id) = k.issue("Sam");
        assert!(key.starts_with("tk1."));
        assert_eq!(k.verify(&key), Some(KeyInfo { id, name: "Sam".into() }));
    }

    #[test]
    fn tampered_or_foreign_keys_fail() {
        let k = Keys::new("an-admin-key-that-is-long".into(), "", 10);
        let (key, _) = k.issue("Sam");
        let other = Keys::new("a-different-admin-key-here".into(), "", 10);
        assert!(other.verify(&key).is_none());
        let renamed = key.replacen(&B64.encode("Sam"), &B64.encode("Eve"), 1);
        assert!(k.verify(&renamed).is_none());
        assert!(k.verify("tk1.abc").is_none());
        assert!(k.verify("").is_none());
        assert!(k.verify("tk1.a.b.c.d").is_none());
    }

    #[test]
    fn revoked_keys_fail() {
        let k = Keys::new("an-admin-key-that-is-long".into(), "", 10);
        let (key, id) = k.issue("Sam");
        let k2 = Keys::new("an-admin-key-that-is-long".into(), &format!("zzz, {id}"), 10);
        assert!(k2.verify(&key).is_none());
    }

    #[test]
    fn daily_limit() {
        let k = Keys::new("an-admin-key-that-is-long".into(), "", 2);
        assert!(k.allow_play("a") && k.allow_play("a"));
        assert!(!k.allow_play("a"));
        assert!(k.allow_play("b"));
    }

    #[test]
    fn admin_check() {
        let k = Keys::new("an-admin-key-that-is-long".into(), "", 2);
        assert!(k.admin_ok("an-admin-key-that-is-long"));
        assert!(!k.admin_ok("an-admin-key-that-is-lonG"));
        assert!(!k.admin_ok(""));
    }
}
