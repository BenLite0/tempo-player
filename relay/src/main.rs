//! Standalone relay. Configure with environment variables:
//! - `PORT`         port to listen on (default 8080; Render, Koyeb, Railway etc. set this for you)
//! - `PUBLIC_URL`   public base URL, if the Host header can't be trusted (optional)
//! - `DOWNLOAD_URL` where the join page links people who don't have Tempo yet (optional)
//! - `SOUNDCLOUD_CLIENT_ID` / `SOUNDCLOUD_CLIENT_SECRET`  your SoundCloud app's credentials
//!   (optional). With them, everyone in a session can play and search SoundCloud without keys.
//! - `ADMIN_KEY`    a long random password (optional). Lets you create SoundCloud invites for
//!   friends from Tempo, so they get SoundCloud outside sessions too.
//! - `REVOKED_KEYS` comma-separated invite ids to cancel (optional)
//! - `KEY_DAILY_LIMIT` SoundCloud plays per invite per day (default 1000)
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let cfg = tempo_relay::Config {
        public_url: std::env::var("PUBLIC_URL").ok().filter(|s| !s.is_empty()),
        download_url: std::env::var("DOWNLOAD_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://github.com/BenLite0/tempo-player/releases/latest".into()),
        soundcloud: match (std::env::var("SOUNDCLOUD_CLIENT_ID"), std::env::var("SOUNDCLOUD_CLIENT_SECRET")) {
            (Ok(id), Ok(secret)) if !id.trim().is_empty() && !secret.trim().is_empty() => {
                Some((id.trim().to_string(), secret.trim().to_string()))
            }
            _ => None,
        },
        admin_key: std::env::var("ADMIN_KEY").ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty()),
        revoked_keys: std::env::var("REVOKED_KEYS").unwrap_or_default(),
        key_daily_limit: std::env::var("KEY_DAILY_LIMIT").ok().and_then(|s| s.parse().ok()).unwrap_or(1000),
    };
    if cfg.admin_key.as_ref().is_some_and(|k| k.len() < 16) {
        println!("ADMIN_KEY is shorter than 16 characters; invites are disabled.");
    }
    println!("SoundCloud for sessions: {}", if cfg.soundcloud.is_some() { "on" } else { "off" });
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("tempo-relay listening on :{port}");
    tempo_relay::serve(listener, cfg).await
}
