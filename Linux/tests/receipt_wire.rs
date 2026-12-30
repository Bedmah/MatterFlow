//! Two synthetic sessions. Only an ephemeral loopback listener is contacted.
use futures_util::{SinkExt, StreamExt};
use matterflow::{
    api::{Api, Error, Session},
    realtime::{Event, listen},
};
use serde_json::{Value, json};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{broadcast, mpsc},
    time::{Duration, timeout},
};
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[tokio::test]
async fn read_providers_two_sessions() {
    timeout(Duration::from_secs(14), scenario()).await.unwrap();
}
async fn scenario() {
    let tcp = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", tcp.local_addr().unwrap());
    let a = "a".repeat(26);
    let b = "b".repeat(26);
    let room = "c".repeat(26);
    let p = "p".repeat(26);
    let q = "q".repeat(26);
    let session = |id: &String| {
        Api::restore(
            &serde_json::from_value::<Session>(json!({"base":url,"user_id":id,"token":id}))
                .unwrap(),
        )
        .unwrap()
    };
    let alice = session(&a);
    let bob = session(&b);
    let (fanout, _) = broadcast::channel::<Value>(16);
    let cursor = Arc::new(AtomicUsize::new(0));
    let ac = a.clone();
    let bc = b.clone();
    let ch = room.clone();
    let post = p.clone();
    let host = tokio::spawn(async move {
        loop {
            let (mut client, _) = tcp.accept().await.unwrap();
            let (a, b, room, p) = (ac.clone(), bc.clone(), ch.clone(), post.clone());
            let tx = fanout.clone();
            let at = cursor.clone();
            tokio::spawn(async move {
                let mut bytes = [0u8; 8192];
                let mut len = 0;
                loop {
                    let n = client.peek(&mut bytes).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    if n >= 24 {
                        break;
                    }
                    tokio::task::yield_now().await
                }
                if bytes.starts_with(b"GET /api/v4/websocket") {
                    let mut ws = accept_async(client).await.unwrap();
                    let auth: Value =
                        serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap())
                            .unwrap();
                    assert_eq!(auth["data"]["token"], a);
                    let mut rx = tx.subscribe();
                    ws.send(Message::Text(
                        json!({"event":"hello","seq":0}).to_string().into(),
                    ))
                    .await
                    .unwrap();
                    let mut seq = 1;
                    while let Ok(mut msg) = rx.recv().await {
                        msg["seq"] = seq.into();
                        seq += 1;
                        if ws
                            .send(Message::Text(msg.to_string().into()))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    return;
                }
                while !bytes[..len].windows(4).any(|w| w == b"\r\n\r\n") {
                    let n = client.read(&mut bytes[len..]).await.unwrap();
                    if n == 0 {
                        return;
                    }
                    len += n;
                }
                let req = String::from_utf8_lossy(&bytes[..len]).to_lowercase();
                let first = req.lines().next().unwrap();
                let method = first.starts_with("post ");
                assert!(req.contains(&format!(
                    "authorization: bearer {}",
                    if method { &b } else { &a }
                )));
                let mut code = 200;
                let data = if first.contains("/seen/") {
                    if !first.contains(&room) {
                        code = if first.contains(&"f".repeat(26)) {
                            403
                        } else {
                            404
                        };
                        String::new()
                    } else if method {
                        let n = at.fetch_add(1, Ordering::SeqCst) + 1;
                        let time = match n {
                            1 => 100,
                            2 => 200,
                            _ => 50,
                        };
                        tx.send(json!({"event":"custom_io.github.686f6c61.read-receipts_read","broadcast":{"user_id":a},"data":{"reader_id":b,"channel_id":room,"last_viewed_at":time}})).unwrap();
                        String::new()
                    } else if at.load(Ordering::SeqCst) == 0 {
                        code = 204;
                        String::new()
                    } else {
                        json!({"reader_id":b,"last_viewed_at":200}).to_string()
                    }
                } else if first.contains("read-receipts/mark") {
                    tx.send(json!({"event":"custom_mention-read-receipts_read_receipt_updated","broadcast":{"channel_id":room},"data":{"reader_id":b,"post_id":p,"read_at":"220"}})).unwrap();
                    json!({"status":"ok"}).to_string()
                } else if first.contains("read-receipts?post_ids=") {
                    assert!(first.contains(&p));
                    json!({"receipts":{(p):{(b):220}}}).to_string()
                } else {
                    panic!("unrecognized route")
                };
                let out = format!(
                    "HTTP/1.1 {code} Response\r\nContent-Type: application/json\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{data}",
                    data.len()
                );
                client.write_all(out.as_bytes()).await.unwrap();
            });
        }
    });
    let (tx, mut rx) = mpsc::channel(10);
    let live = tokio::spawn(listen(alice.clone(), a, tx, || {}));
    assert!(matches!(rx.recv().await, Some(Event::Online)));
    assert!(alice.dm_receipt(&room, false).await.unwrap().is_none());
    let mut observed = 0;
    for (pos, want) in [
        (100, [true, false]),
        (200, [true, true]),
        (50, [true, true]),
    ] {
        bob.dm_receipt(&room, true).await.unwrap();
        let Some(Event::Boundary(c, user, n)) = rx.recv().await else {
            panic!("missing marker")
        };
        assert_eq!((&c, &user, n), (&room, &b, pos));
        observed = observed.max(n);
        assert_eq!([observed >= 100, observed >= 200], want);
    }
    bob.mention_receipts(std::slice::from_ref(&p), true)
        .await
        .unwrap();
    assert!(matches!(rx.recv().await,Some(Event::ReadersChanged(c,id))if c==room&&id==p));
    assert_eq!(
        alice
            .mention_receipts(&[p.clone(), q.clone()], false)
            .await
            .unwrap(),
        vec![(p, vec![b.clone()])]
    );
    live.abort();
    assert_eq!(
        alice.dm_receipt(&room, false).await.unwrap(),
        Some((b, 200))
    );
    assert_eq!(
        alice.dm_receipt(&q, false).await.unwrap_err(),
        Error::Missing
    );
    assert_eq!(
        alice.dm_receipt(&"f".repeat(26), false).await.unwrap_err(),
        Error::Forbidden
    );
    host.abort();
    let _ = host.await;
    assert!(alice.dm_receipt(&room, false).await.is_err());
}
