use matterflow::api::{Api, Error, Session, ktalk::PLUGIN};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

#[tokio::test]
async fn ktalk_loopback_only_plugin_posts() {
    let mock = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/chat", mock.local_addr().unwrap());
    let channel = "c".repeat(26);
    let root = "r".repeat(26);
    let api = Api::restore(
        &serde_json::from_value::<Session>(
            json!({"base":base,"user_id":"a".repeat(26),"token":"synthetic"}),
        )
        .unwrap(),
    )
    .unwrap();
    let server = tokio::spawn(async move {
        for i in 0..5 {
            let (mut client, _) = mock.accept().await.unwrap();
            let mut bytes = Vec::new();
            let (header, body) = loop {
                let mut buf = [0; 1024];
                let read = client.read(&mut buf).await.unwrap();
                assert!(read > 0 && bytes.len() < 8192);
                bytes.extend_from_slice(&buf[..read]);
                let raw = String::from_utf8_lossy(&bytes).to_lowercase();
                if let Some((head, body)) = raw.split_once("\r\n\r\n") {
                    let len = head
                        .lines()
                        .find_map(|s| s.strip_prefix("content-length: "))
                        .unwrap_or("0")
                        .parse::<usize>()
                        .unwrap();
                    if body.len() >= len {
                        break (head.to_string(), body.to_string());
                    }
                }
            };
            assert!(header.contains("authorization: bearer synthetic"));
            if i == 0 {
                assert!(header.starts_with("get /chat/api/v4/plugins/webapp "));
            } else {
                assert!(
                    header.starts_with(&format!("post /chat/plugins/{PLUGIN}/api/v1/meetings "))
                );
                assert_eq!(
                    serde_json::from_str::<Value>(&body).unwrap(),
                    json!({
                        "topic":"","root_id": if i==2 {"r".repeat(26)}else{String::new()},
                        "channel_id":"c".repeat(26),"call_everyone":i==2
                    })
                );
            }
            let (code, data) = match i {
                0 => ("200 OK", json!([{"id":PLUGIN}])),
                1 => (
                    "201 Created",
                    json!({"meeting_url":"https://talk.example/one"}),
                ),
                2 => ("201 Created", json!({})),
                3 => ("403 Forbidden", json!({})),
                _ => ("302 Found\r\nLocation: /wrong", json!({})),
            };
            let text = data.to_string();
            client.write_all(format!("HTTP/1.1 {code}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{text}",text.len()).as_bytes()).await.unwrap();
        }
    });
    assert!(api.ktalk_create("invalid", "", false).await.is_err());
    assert!(api.ktalk_create(&channel, "../", false).await.is_err());
    assert_eq!(api.plugin_names().await.unwrap(), vec![PLUGIN]);
    assert_eq!(
        api.ktalk_create(&channel, "", false)
            .await
            .unwrap()
            .unwrap()
            .as_str(),
        "https://talk.example/one"
    );
    assert!(
        api.ktalk_create(&channel, &root, true)
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(
        api.ktalk_create(&channel, "", false).await.unwrap_err(),
        Error::Forbidden
    );
    assert!(api.ktalk_create(&channel, "", false).await.is_err());
    server.await.unwrap();
}
