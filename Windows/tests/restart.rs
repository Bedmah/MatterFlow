//! Manual companion to tests/local.rs. Restart only the disposable local fixture.
use matterflow::{
    api::Api,
    realtime::{Event, listen},
};
use tokio::{
    sync::mpsc,
    time::{Duration, timeout},
};
#[tokio::test]
#[ignore = "stop and start the disposable loopback fixture after READY"]
async fn reconnect_after_restart() {
    let pw = std::env::var("FLOW_TEST_PASSWORD").unwrap();
    let (client, u) = Api::new("http://127.0.0.1:18065")
        .unwrap()
        .login("flowanna", &pw, "")
        .await
        .unwrap();
    let (tx, mut rx) = mpsc::channel(24);
    let job = tokio::spawn(listen(client.clone(), u.id.clone(), tx, || {}));
    timeout(Duration::from_secs(90), async {
        assert!(matches!(rx.recv().await, Some(Event::Online)));
        println!("READY");
        while let Some(e) = rx.recv().await {
            if matches!(e, Event::Offline(..)) {
                println!("disconnected");
                break;
            }
        }
        while let Some(e) = rx.recv().await {
            if matches!(e, Event::Online) {
                println!("reconnected");
                return;
            }
        }
        panic!("session dropped");
    })
    .await
    .unwrap();
    assert_eq!(client.me().await.unwrap().id, u.id);
    assert!(client.teams().await.unwrap().len() >= 2);
    job.abort();
    client.logout().await.unwrap();
}
