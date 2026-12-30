use futures_util::{SinkExt, StreamExt};
use matterflow::{
    api::{Api, Error, normalize},
    realtime::{Event, listen},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{Duration, timeout},
};
use tokio_tungstenite::{accept_async, tungstenite::Message};
const USER: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaa";
const CH: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbb";
async fn local() -> (TcpListener, Api) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let api = Api::new(&format!(
        "http://{}/work/chat/",
        listener.local_addr().unwrap()
    ))
    .unwrap();
    (listener, api)
}
async fn request(l: &TcpListener, method: &str, route: &str) -> (TcpStream, String) {
    site_request(l, method, &format!("api/v4/{route}")).await
}
async fn site_request(l: &TcpListener, method: &str, route: &str) -> (TcpStream, String) {
    let (mut s, _) = l.accept().await.unwrap();
    let mut b = Vec::new();
    while !b.ends_with(b"\r\n\r\n") {
        b.push(s.read_u8().await.unwrap());
        assert!(b.len() < 12000)
    }
    let headers = String::from_utf8(b).unwrap();
    assert!(headers.starts_with(&format!("{method} /work/chat/{route} HTTP/1.1")));
    let n: usize = headers
        .lines()
        .find_map(|h| {
            h.to_lowercase()
                .strip_prefix("content-length: ")?
                .parse()
                .ok()
        })
        .unwrap_or_default();
    let mut payload = vec![0; n];
    s.read_exact(&mut payload).await.unwrap();
    (s, headers + &String::from_utf8(payload).unwrap())
}
async fn reply(mut s: TcpStream, status: u16, extra: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status} test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}\r\n{body}",
        body.len()
    );
    s.write_all(response.as_bytes()).await.unwrap();
}
#[test]
fn beta21_roles_decode(){
    let m:matterflow::model::Membership=serde_json::from_value(json!({"channel_id":CH,"msg_count":1,"mention_count":0,"scheme_admin":true})).unwrap();
    assert!(m.scheme_admin)
}
#[tokio::test]
async fn beta21_channel_actions(){
    let (listen,api)=local().await;
    let pid="cccccccccccccccccccccccccc";
    let server=tokio::spawn(async move{
        let (s,_)=request(&listen,"GET",&format!("channels/{CH}/stats")).await;
        reply(s,200,"",&json!({"channel_id":CH,"member_count":57,"pinnedpost_count":3}).to_string()).await;
        let (s,raw)=request(&listen,"POST",&format!("channels/{CH}/members/ids")).await;
        assert!(raw.ends_with(&json!([USER]).to_string()));
        reply(s,200,"",&json!([{"channel_id":CH,"user_id":USER,"scheme_admin":true}]).to_string()).await;
        let (s,_)=request(&listen,"GET",&format!("channels/{CH}/posts?per_page=60&collapsedThreads=true&collapsedThreadsExtended=true")).await;
        reply(s,200,"",&json!({"order":[pid],"posts":{(pid):{"id":pid,"channel_id":CH,"create_at":50}}}).to_string()).await;
        let (s,raw)=request(&listen,"POST",&format!("users/{USER}/posts/{pid}/set_unread")).await;
        assert!(raw.ends_with(&json!({"collapsed_threads_supported":true}).to_string()));
        reply(s,200,"",&json!({"channel_id":CH,"msg_count":30,"msg_count_root":12,"last_viewed_at":49,"mention_count":0}).to_string()).await;
        for code in [403,200]{
            let (s,_)=request(&listen,"DELETE",&format!("posts/{pid}")).await;
            reply(s,code,"","{}").await;
        }
    });
    let person=matterflow::model::User{id:USER.into(),..Default::default()};
    assert_eq!(api.room_stats(CH).await.unwrap(),(57,Some(3)));
    assert_eq!(api.page_admins(CH,&[person]).await.unwrap(),[USER]);
    let m=api.unread_tail(CH,USER,false,true).await.unwrap();
    assert_eq!((m.last_viewed_at,m.msg_count_root),(49,12));
    assert_eq!(api.delete(pid).await,Err(Error::Forbidden));
    api.delete(pid).await.unwrap();
    server.await.unwrap();
}
#[test]
fn base_restrictions() {
    assert_eq!(
        normalize("CHAT.example.net/one/two/").unwrap(),
        "https://chat.example.net/one/two"
    );
    for bad in [
        "http://chat.example",
        "https://user:pw@example.net",
        "https://chat/?x",
        "file:///c:/",
        "https://a#fragment",
        "https://host\\@example.net",
        "http://localhost.example",
    ] {
        assert_eq!(normalize(bad), Err(Error::Address))
    }
}
#[tokio::test]
async fn playbooks_routes_stay_on_site_and_filter_team() {
    let (listen, api) = local().await;
    let job = tokio::spawn(async move {
        for (path, body) in [
            (
                format!("runs?team_id={USER}&page=2&per_page=30"),
                json!({"items":[{"id":CH,"team_id":USER,"name":"run"},{"id":USER,"team_id":CH,"name":"other"}],"has_more":true}),
            ),
            (
                format!("playbooks/{CH}"),
                json!({"team_id":USER,"id":CH,"title":"check","checklists":[]}),
            ),
            (format!("runs/{CH}"), json!({"team_id":CH,"id":CH})),
        ] {
            let (mut socket, _) = listen.accept().await.unwrap();
            let mut line = vec![];
            while !line.ends_with(b"\r\n\r\n") {
                line.push(socket.read_u8().await.unwrap())
            }
            let text = String::from_utf8(line).unwrap();
            assert!(text.starts_with(&format!(
                "GET /work/chat/plugins/playbooks/api/v0/{path} HTTP/1.1"
            )));
            reply(socket, 200, "", &body.to_string()).await;
        }
    });
    let rows = api.playbooks(USER, true, 2, None).await.unwrap();
    assert_eq!(rows["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        api.playbooks(USER, false, 0, Some(CH)).await.unwrap()["title"],
        "check"
    );
    assert!(matches!(
        api.playbooks(USER, true, 0, Some(CH)).await,
        Err(Error::Forbidden)
    ));
    assert!(matches!(
        api.playbooks(USER, true, 0, Some("../other")).await,
        Err(Error::Protocol)
    ));
    job.await.unwrap();
}
#[tokio::test]
async fn password_mfa_and_redirect_safety() {
    let (l, a) = local().await;
    let job = tokio::spawn(async move {
        let (s, data) = request(&l, "POST", "users/login").await;
        assert!(data.contains("\"login_id\":\"sample\""));
        reply(
            s,
            401,
            "",
            r#"{"id":"api.user.check_user_mfa.bad_code.app_error"}"#,
        )
        .await;
        let (s, data) = request(&l, "POST", "users/login").await;
        assert!(data.contains("\"token\":\"123456\""));
        reply(
            s,
            307,
            &format!("Location: http://{}/leak\r\n", l.local_addr().unwrap()),
            "{}",
        )
        .await;
        assert!(
            timeout(Duration::from_millis(300), l.accept())
                .await
                .is_err()
        );
    });
    assert!(matches!(
        a.clone().login("sample", "unit-secret", "").await,
        Err(Error::Mfa)
    ));
    assert!(matches!(
        a.login("sample", "unit-secret", "123456").await,
        Err(Error::Rejected(307))
    ));
    job.await.unwrap()
}
#[tokio::test]
async fn login_lockout_explains_429_without_losing_backoff() {
    for (id, expected) in [
        ("api.user.check_user_login_attempts.too_many.app_error", Error::LoginLocked),
        ("api.user.check_user_login_attempts.too_many_ldap.app_error", Error::LoginLocked),
        ("", Error::Rate(12)),
    ] {
        let (l, a) = local().await;
        let server = tokio::spawn(async move {
            let (s, _) = request(&l, "POST", "users/login").await;
            reply(s, 429, "Retry-After: 12\r\n", &json!({"id": id}).to_string()).await;
        });
        let result = a.clone().login("sample", "unit-secret", "").await;
        assert_eq!(result.err(), Some(expected));
        server.await.unwrap();
        assert!(matches!(a.me().await, Err(Error::Rate(_))));
    }
}
#[tokio::test]
async fn failure_classification_and_shared_backoff() {
    let (l, a) = local().await;
    let job = tokio::spawn(async move {
        for (status, data) in [
            (401, "{}"),
            (401, r#"{"id":"api.context.session_expired.app_error"}"#),
            (403, "{}"),
            (503, "{}"),
            (429, "{}"),
        ] {
            let (s, _) = request(&l, "GET", "users/me").await;
            reply(s, status, "Retry-After: 12\r\n", data).await
        }
    });
    for expected in [
        Error::Unauthorized,
        Error::Expired,
        Error::Forbidden,
        Error::Server(503),
        Error::Rate(12),
    ] {
        assert_eq!(a.me().await.err(), Some(expected))
    }
    job.await.unwrap();
    assert!(matches!(a.clone().teams().await, Err(Error::Rate(_))));
}
#[tokio::test]
async fn lost_confirmation_no_replay() {
    let (l, a) = local().await;
    let job = tokio::spawn(async move {
        let (s, data) = request(&l, "POST", "posts").await;
        assert!(data.contains("pending_post_id"));
        drop(s);
        assert!(
            timeout(Duration::from_millis(450), l.accept())
                .await
                .is_err()
        );
    });
    let e = a.send(CH, "hello", "pending-key", "").await.err().unwrap();
    assert!(e.uncertain());
    job.await.unwrap();
}
#[tokio::test]
async fn socket_gap_reconnect_and_revocation() {
    let (l, a) = local().await;
    let job = tokio::spawn(async move {
        let (s, _) = request(&l, "POST", "users/login").await;
        let profile = json!({"id":USER,"username":"sample"}).to_string();
        reply(s, 200, "Token: fixture-token\r\n", &profile).await;
        for mode in 0..2 {
            let (s, headers) = request(&l, "GET", "users/me").await;
            assert!(headers.contains("Bearer fixture-token"));
            reply(s, 200, "", &profile).await;
            let (s, _) = request(&l, "GET", "config/client?format=old").await;
            reply(s, 200, "", "{}").await;
            let (socket, _) = l.accept().await.unwrap();
            let mut ws = accept_async(socket).await.unwrap();
            let msg = ws.next().await.unwrap().unwrap();
            let v: Value = serde_json::from_str(msg.to_text().unwrap()).unwrap();
            assert!(
                v["data"]["token"] == "fixture-token" && v["action"] == "authentication_challenge"
            );
            ws.send(Message::text(r#"{"seq_reply":1,"status":"OK"}"#))
                .await
                .unwrap();
            ws.send(Message::text(r#"{"event":"hello","seq":0}"#))
                .await
                .unwrap();
            if mode == 0 {
                ws.send(Message::text(r#"{"event":"typing","seq":3}"#))
                    .await
                    .unwrap();
            } else {
                ws.send(Message::Close(None)).await.unwrap();
            }
        }
        let (s, _) = request(&l, "GET", "users/me").await;
        reply(
            s,
            401,
            "",
            r#"{"id":"api.context.session_expired.app_error"}"#,
        )
        .await;
    });
    let (api, u) = a.login("sample", "p", "").await.unwrap();
    let (tx, mut rx) = mpsc::channel(10);
    let live = tokio::spawn(listen(api, u.id, tx, || {}));
    timeout(Duration::from_secs(8), async {
        assert!(matches!(rx.recv().await, Some(Event::Online)));
        assert!(matches!(
            rx.recv().await,
            Some(Event::Offline(Error::Protocol, _))
        ));
        assert!(matches!(rx.recv().await, Some(Event::Online)));
        assert!(matches!(
            rx.recv().await,
            Some(Event::Offline(Error::Expired, _))
        ));
        live.await.unwrap();
        job.await.unwrap();
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn public_login_pkce_on_subpath() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    use sha2::{Digest, Sha256};
    let (server, api) = local().await;
    let unused = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = unused.local_addr().unwrap();
    let redirect = format!("http://{addr}/complete");
    drop(unused);
    let (tx, rx) = tokio::sync::oneshot::channel();
    let provider = async {
        let authorize = url::Url::parse(&rx.await.unwrap_or_else(|_| String::new())).unwrap();
        assert_eq!(authorize.path(), "/work/chat/oauth/authorize");
        let args = authorize
            .query_pairs()
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(args["code_challenge_method"], "S256");
        assert_eq!(args["redirect_uri"], redirect);
        assert_eq!(args["client_id"], CH);
        let mut sock = TcpStream::connect(addr).await.unwrap();
        sock.write_all(
            format!(
                "GET /complete?state={}&code=abc HTTP/1.1\r\nHost: {addr}\r\n\r\n",
                args["state"]
            )
            .as_bytes(),
        )
        .await
        .unwrap();
        let mut out = String::new();
        sock.read_to_string(&mut out).await.unwrap();
        assert!(out.starts_with("HTTP/1.1 200"));
        let (sock, payload) = site_request(&server, "POST", "oauth/access_token").await;
        let body = payload.split_once("\r\n\r\n").unwrap().1;
        let fields = url::form_urlencoded::parse(body.as_bytes())
            .collect::<std::collections::HashMap<_, _>>();
        assert_eq!(fields["code"], "abc");
        assert!(!fields.contains_key("client_secret"));
        assert_eq!(
            URL_SAFE_NO_PAD.encode(Sha256::digest(fields["code_verifier"].as_bytes())),
            args["code_challenge"]
        );
        reply(
            sock,
            200,
            "",
            r#"{"access_token":"lab-only","token_type":"Bearer"}"#,
        )
        .await;
        for (route, body) in [
            ("users/me", json!({"id":USER})),
            ("config/client?format=old", json!({})),
        ] {
            let (sock, headers) = request(&server, "GET", route).await;
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer lab-only")
            );
            reply(sock, 200, "", &body.to_string()).await;
        }
    };
    let login = api.public_login(CH, &redirect, move |url| tx.send(url).unwrap());
    let (out, ()) = timeout(Duration::from_secs(8), async {
        tokio::join!(login, provider)
    })
    .await
    .unwrap();
    assert_eq!(out.unwrap().1.id, USER);
}
#[tokio::test]
async fn calls_on_demand_and_channel_isolation() {
    let (server, api) = local().await;
    let job = tokio::spawn(async move {
        let base = "plugins/com.mattermost.calls";
        let active = format!("{base}/calls/{CH}/active");
        let channel = format!("{base}/{CH}");
        for (url, status, data) in [
            (&active, 200, json!({"active":false})),
            (&active, 200, json!({"active":true})),
            (
                &channel,
                200,
                json!({"channel_id":CH,"call":{"id":USER,"thread_id":CH,"sessions":[{"user_id":USER,"video":true},{"user_id":USER,"video":false},{"user_id":CH,"video":false}],"screen_sharing_session_id":"sharing"}}),
            ),
            (&active, 200, json!({"active":true})),
            (&channel, 200, json!({"channel_id":USER})),
            (&active, 403, json!({"message":"denied"})),
        ] {
            let (sock, _) = site_request(&server, "GET", url).await;
            reply(sock, status, "", &data.to_string()).await;
        }
    });
    assert!(!api.call_snapshot(CH).await.unwrap().active);
    let call = api.call_snapshot(CH).await.unwrap();
    assert!(call.active);
    assert_eq!(call.camera, Some(1));
    assert_eq!(call.participants, Some(2));
    assert_eq!(call.sharing, Some(true));
    assert_eq!(call.thread.as_deref(), Some(CH));
    assert!(matches!(api.call_snapshot(CH).await, Err(Error::Protocol)));
    assert!(matches!(api.call_snapshot(CH).await, Err(Error::Forbidden)));
    job.await.unwrap();
}
#[tokio::test]
async fn scheduled_posts_follow_server_contract() {
    use matterflow::model::WorkingPost;
    let (l, a) = local().await;
    let scheduled = json!({"id":USER,"channel_id":CH,"message":"QA","scheduled_at":1900000000000_i64,"props":{"test":true}});
    let server = tokio::spawn(async move {
        for (verb, path, response) in [
            ("POST", "posts/schedule".into(), scheduled.clone()),
            (
                "GET",
                format!("posts/scheduled/team/{USER}?includeDirectChannels=true"),
                json!({USER:[scheduled.clone()],"directChannels":null}),
            ),
            ("PUT", format!("posts/schedule/{USER}"), scheduled),
            (
                "DELETE",
                format!("posts/schedule/{USER}"),
                json!({"status":"OK"}),
            ),
        ] {
            let (socket, raw) = request(&l, verb, &path).await;
            if verb == "PUT" {
                assert!(raw.contains("\"test\":true"));
            }
            reply(socket, 200, "", &response.to_string()).await;
        }
    });
    let p = WorkingPost {
        message: "QA".into(),
        channel_id: CH.into(),
        scheduled_at: 1900000000000,
        ..Default::default()
    };
    let saved = a.save_work(&p, true).await.unwrap();
    let mut rows = a.working_posts(USER, true).await.unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(saved.id, rows[0].id);
    rows[0].scheduled_at += 60000;
    a.save_work(&rows[0], true).await.unwrap();
    a.remove_work(&saved, true).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn sidebar_preview_uses_cursor_past_system_posts() {
    let (listener, api) = local().await;
    let server = async {
        let (s, _) = request(
            &listener,
            "GET",
            &format!(
                "channels/{CH}/posts?page=0&per_page=1&collapsedThreads=true&skipFetchThreads=true"
            ),
        )
        .await;
        let item = |id: &str, at: i64, kind: &str, root: &str| json!({"id":id,"create_at":at,"channel_id":CH,"user_id":USER,"message":"ok","type":kind,"root_id":root});
        let response =
            json!({"order":[USER],"posts":{(USER):item(USER,222,"system_leave_channel","")}});
        reply(s, 200, "", &response.to_string()).await;
        let (s,_)=request(&listener,"GET",&format!("channels/{CH}/posts?before={USER}&per_page=60&collapsedThreads=true&skipFetchThreads=true")).await;
        let response = json!({"order":["r","s","b"],"posts":{"r":item("r",220,"","parent"),"s":item("s",218,"system_join_channel",""),"b":item("b",134,"custom_notice","")}});
        reply(s, 200, "", &response.to_string()).await;
    };
    let (_, r) = timeout(Duration::from_secs(5), async {
        tokio::join!(server, api.latest_visible(CH, true))
    })
    .await
    .unwrap();
    let p = r.unwrap().unwrap();
    assert_eq!((p.id.as_str(), p.create_at), ("b", 134));
}

#[tokio::test]
async fn history_wire_boundary_and_exclusive_cursor() {
    use matterflow::api::PAGE;
    let (listen, api) = local().await;
    let make = |n: usize, prev: Option<&str>| {
        let mut data = json!({"order":[],"posts":{}});
        for i in (1..=n).rev() {
            let id = format!("{i:026}");
            data["order"].as_array_mut().unwrap().push(json!(id));
            data["posts"][&id] =
                json!({"id":id,"channel_id":CH,"user_id":USER,"message":"test","create_at":i});
        }
        if let Some(id) = prev {
            data["prev_post_id"] = id.into()
        }
        data
    };
    let path = format!(
        "channels/{CH}/posts?per_page={PAGE}&collapsedThreads=true&collapsedThreadsExtended=true"
    );
    let oldest = format!("{:026}", 1);
    for (n, prev, more) in [
        (0, None, false),
        (3, None, false),
        (PAGE, Some(""), false),
        (PAGE, None, true),
        (2, Some(USER), true),
    ] {
        let serve = async {
            let (s, _) = request(&listen, "GET", &path).await;
            reply(s, 200, "", &make(n, prev).to_string()).await;
        };
        let (page, ()) = tokio::join!(api.window_page(CH, None, false, true), serve);
        let page = page.unwrap();
        assert_eq!(page.posts.len(), n);
        assert_eq!(page.before.as_ref(), more.then_some(&oldest));
    }
    let serve = async {
        let (s, _) = request(&listen, "GET", &format!("{path}&before={oldest}")).await;
        reply(s, 200, "", &make(PAGE, Some(USER)).to_string()).await;
    };
    let (page, ()) = tokio::join!(api.window_page(CH, Some(&oldest), false, true), serve);
    let page = page.unwrap();
    assert!(page.before.is_none() && page.posts.is_empty());
}

#[tokio::test]
async fn channel21_sorted_admin_prefix_and_partial_roles() {
    let (listen, api) = local().await;
    let server = tokio::spawn(async move {
        for page in 0..3 {
            let (s, _) = request(
                &listen,
                "GET",
                &format!("users?in_channel={CH}&page={page}&per_page=100&sort=admin&active=true"),
            )
            .await;
            let ids: Vec<_> = (0..if page == 0 { 100 } else { 3 })
                .map(|n| format!("u{:025}", 100 * page + n))
                .collect();
            let users: Vec<_> = ids.iter().map(|u| json!({"id":u,"username":u})).collect();
            reply(s, 200, "", &json!(users).to_string()).await;
            let (s, raw) = request(&listen, "POST", &format!("channels/{CH}/members/ids")).await;
            assert!(raw.ends_with(&json!(ids).to_string()));
            let mut roles: Vec<_> = ids
                .iter()
                .enumerate()
                .map(|(i, u)| {
                    json!({
                        "user_id":u,"channel_id":CH,"scheme_admin":page==0||i==0,
                        "roles":if i==1{"channel_user channel_admin"}else{"channel_user"}
                    })
                })
                .collect();
            if page == 2 {
                roles[1]["channel_id"] = json!(USER)
            }
            roles.push(json!({"user_id":USER,"channel_id":CH,"scheme_admin":true}));
            reply(s, 200, "", &json!(roles).to_string()).await;
        }
    });
    let list = api.channel_roster(CH, 0).await.unwrap();
    assert_eq!(
        (list.page, list.users.len(), list.admins.len()),
        (1, 103, 102)
    );
    assert!(!list.more && !list.incomplete && !list.admins.contains(USER));
    let partial = api.channel_roster(CH, 2).await.unwrap();
    assert!(partial.incomplete);
    assert_eq!(partial.admins.len(), 1);
    server.await.unwrap();
}

#[tokio::test]
async fn channel21_search_excludes_members_and_invite_checks_permissions() {
    use matterflow::model::Command;
    let (listen, api) = local().await;
    let team = "tttttttttttttttttttttttttt";
    let uid = "cccccccccccccccccccccccccc";
    let server = tokio::spawn(async move {
        let (s, raw) = request(&listen, "POST", "users/search").await;
        let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
        assert_eq!(
            body,
            json!({"team_id":team,"not_in_channel_id":CH,"term":"alex","allow_inactive":false,"limit":30})
        );
        reply(
            s,
            200,
            "",
            &json!([
                {"id":uid,"username":"alex"},{"id":uid,"username":"alex"},
                {"id":USER,"username":"archived","delete_at":2},
                {"id":CH,"username":"bot","is_bot":true}
            ])
            .to_string(),
        )
        .await;
        for code in [403, 201] {
            let (s, raw) = request(&listen, "POST", &format!("channels/{CH}/members")).await;
            assert!(raw.ends_with(&json!({"user_id":uid}).to_string()));
            reply(s, code, "", "{}").await;
        }
    });
    assert!(
        api.invite_candidates(team, CH, " @ ")
            .await
            .unwrap()
            .is_empty()
    );
    let users = api.invite_candidates(team, CH, " @alex ").await.unwrap();
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].id, uid);
    let add = Command::Join(CH.into(), uid.into(), true);
    assert!(matches!(
        api.command(team, USER, &add).await,
        Err(Error::Forbidden)
    ));
    api.command(team, USER, &add).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn channel21_legacy_server_keeps_visible_page() {
    let (listen, api) = local().await;
    let server = tokio::spawn(async move {
        let path = format!("users?in_channel={CH}&page=0&per_page=100");
        let (s, _) = request(&listen, "GET", &format!("{path}&sort=admin&active=true")).await;
        reply(s, 400, "", "{}").await;
        let (s, _) = request(&listen, "GET", &path).await;
        reply(
            s,
            200,
            "",
            &json!([{"id":USER,"username":"test"}]).to_string(),
        )
        .await;
        let (s, _) = request(&listen, "POST", &format!("channels/{CH}/members/ids")).await;
        reply(s, 403, "", "{}").await;
    });
    let list = api.channel_roster(CH, 0).await.unwrap();
    assert!(list.incomplete && list.admins.is_empty());
    assert_eq!(list.users[0].id, USER);
    server.await.unwrap();
}

#[tokio::test]
async fn channel_mute_round_trip() {
    use matterflow::model::Command;
    let (listen, api) = local().await;
    let team = "tttttttttttttttttttttttttt";
    let server = tokio::spawn(async move {
        for mode in ["mention", "all"] {
            let (s, raw) = request(&listen, "PUT", &format!("channels/{CH}/members/{USER}/notify_props")).await;
            let body: Value = serde_json::from_str(raw.split_once("\r\n\r\n").unwrap().1).unwrap();
            assert_eq!(body, json!({"mark_unread":mode}));
            reply(s, 200, "", r#"{"status":"OK"}"#).await;
            let (s, _) = request(&listen, "GET", &format!("users/me/teams/{team}/channels/members")).await;
            reply(s, 200, "", &json!([{"channel_id":CH,"msg_count":2,"mention_count":0,
                "notify_props":{"mark_unread":mode,"desktop":"none"}}]).to_string()).await;
        }
    });
    for muted in [true, false] {
        api.command(team, USER, &Command::Mute(CH.into(), muted)).await.unwrap();
        assert_eq!(api.members(team).await.unwrap()[0].muted(), muted);
    }
    server.await.unwrap();
}

#[tokio::test]
async fn proxy_sign_in_during_connect_is_not_a_certificate_error() {
    for (status, expected) in [(407, Error::ProxyAuth), (502, Error::Network)] {
        let proxy = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = proxy.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = proxy.accept().await.unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                request.push(socket.read_u8().await.unwrap());
                assert!(request.len() < 8192);
            }
            assert!(request.starts_with(b"CONNECT "));
            let reply = format!("HTTP/1.1 {status} Proxy\r\nContent-Length: 0\r\n\r\n");
            socket.write_all(reply.as_bytes()).await.unwrap();
        });
        let client = reqwest::Client::builder()
            .proxy(reqwest::Proxy::https(format!("http://{addr}")).unwrap())
            .timeout(std::time::Duration::from_secs(5))
            .build().unwrap();
        let error = client.get("https://qa.example.invalid").send().await.unwrap_err();
        server.await.unwrap();
        assert_eq!(Error::from(error), expected);
    }
}
