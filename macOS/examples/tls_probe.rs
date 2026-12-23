//! Read-only Mattermost connectivity check. No credentials or session data.
use matterflow::api::Api;
#[tokio::main]
async fn main() {
    let url = std::env::args()
        .nth(1)
        .expect("supply the HTTPS server URL");
    assert!(url.starts_with("https://"));
    let api = Api::new(&url).unwrap();
    let system_only = std::env::args().any(|a| a == "--system-only");
    match api.with_system_first(system_only, Api::probe).await {
        Ok((api, site)) => println!(
            "Mattermost {} OK, embedded_root={}",
            site.version, api.embedded_root
        ),
        Err((error, reason)) => {
            eprintln!("Probe failed: {error:?} TLS={reason:?}");
            std::process::exit(1);
        }
    }
}
