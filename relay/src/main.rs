//! Standalone relay. Configure with environment variables:
//! - `PORT`         port to listen on (default 8080; Render, Koyeb, Railway etc. set this for you)
//! - `PUBLIC_URL`   public base URL, if the Host header can't be trusted (optional)
//! - `DOWNLOAD_URL` where the join page links people who don't have Tempo yet (optional)
#[tokio::main]
async fn main() -> std::io::Result<()> {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8080);
    let cfg = tempo_relay::Config {
        public_url: std::env::var("PUBLIC_URL").ok().filter(|s| !s.is_empty()),
        download_url: std::env::var("DOWNLOAD_URL")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "https://github.com/BenLite0/tempo-player/releases/latest".into()),
    };
    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port)).await?;
    println!("tempo-relay listening on :{port}");
    tempo_relay::serve(listener, cfg).await
}
