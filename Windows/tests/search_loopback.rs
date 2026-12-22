//! Synthetic loopback only. No account or authentication material.
use matterflow::api::Api;
use std::io::{BufRead, BufReader, Read, Write};

#[tokio::test]
async fn mm_search_merges_each_transliteration_without_unconfirmed_accounts() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let api = Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap();
    let server = std::thread::spawn(move || {
        for term in [
            "a",
            "employee1",
            "Шифр",
            "shifr",
            "Шифров",
            "shifrov",
            "Пример",
            "primer",
            "Альин",
            "alin",
            "alyin",
        ] {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(std::time::Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&socket);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /api/v4/users/search "));
            let mut length = 0usize;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line.trim().is_empty() {
                    break;
                }
                if let Some(size) = line.to_lowercase().strip_prefix("content-length:") {
                    length = size.trim().parse().unwrap()
                }
            }
            assert!(length > 0 && length < 1024);
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            assert_eq!(
                serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["term"],
                term
            );
            let body = if term.chars().any(|c| !c.is_ascii()) {
                r#"[{"username":"employee2","id":"second","first_name":"Ivan"},{"username":"machine","id":"bot","is_bot":true},{"username":"inactive","id":"disabled","delete_at":1}]"#
            } else {
                r#"[{"username":"employee1","id":"synthetic"}]"#
            };
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    });
    for input in ["a", "@employee1"] {
        assert_eq!(api.people(input).await.unwrap()[0].username, "employee1")
    }
    for input in ["Шифр", "Шифров", "Пример", "Альин"] {
        let users = api.people(input).await.unwrap();
        assert_eq!(users.len(), 2, "{input}");
        for name in ["employee1", "employee2"] {
            assert!(users.iter().any(|u| u.username == name))
        }
    }
    server.join().unwrap()
}
