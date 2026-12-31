use crate::{
    api::{Api, Error, Result},
    model::{Post, Reaction, User},
};
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    sync::mpsc,
    time::{Instant, sleep, timeout},
};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{
        Message,
        handshake::{client::generate_key, derive_accept_key},
        protocol::{Role, WebSocketConfig},
    },
};

pub enum Event {
    Meeting(String,String,String),
    Online,
    PersonalReminder(String, i64),
    Offline(Error, u64),
    Post(Box<Post>, bool),
    Deleted(String, String),
    DeletedAt(crate::removals::Position),
    Removed(String),
    Reload,
    ThreadCursors(String),
    Viewed(String),
    ChannelNotify(String, Value),
    ExplicitUnread(String, i64, i64),
    Categories,
    Dialog(Value),
    Reaction(Reaction, bool),
    Profile(Box<User>),
    Presence(String, String),
    Acknowledgement(crate::peer_progress::Ack, bool),
    Boundary(String, String, i64),
    ReadersChanged(String, String),
    Typing(String, String, String),
    Settings,
    Threads,
    ThreadFollow(String, bool),
    Work(bool),
    Mention(String),
    Revoked,
    Permissions,
    TeamRemoved(String),
}
fn parse(v: &Value, me: &str) -> Result<Option<Event>> {
    let data = &v["data"];
    let dest = &v["broadcast"];
    let ch = || {
        data["channel_id"]
            .as_str()
            .or_else(|| dest["channel_id"].as_str())
            .unwrap_or_default()
            .to_owned()
    };
    let kind = v["event"].as_str().unwrap_or_default();
    if matches!(
        kind,
        "channel_viewed" | "multiple_channels_viewed" | "post_unread" | "thread_read_changed"
    ) && (me.is_empty()
        || [&dest["user_id"], &data["user_id"]]
            .into_iter()
            .any(|id| !id.is_null() && id.as_str().is_none_or(|u| !u.is_empty() && u != me)))
    {
        return Ok(None);
    }
    let result = match kind {
        crate::api::ktalk::STARTED => {
            let Some(url)=data["meeting_url"].as_str().filter(|v|v.len()<=4096) else{return Ok(None)};
            Event::Meeting(ch(),data["root_id"].as_str().unwrap_or_default().into(),url.into())
        }
        "ephemeral_message" => {
            let Some(p) = data["post"]
                .as_str()
                .and_then(|v| serde_json::from_str::<Post>(v).ok())
            else {
                return Ok(None);
            };
            if p.user_id != me || p.props["type"] != "reminder" || p.channel_id.is_empty() {
                return Ok(None);
            }
            let Some(at) = p.props["target_time"]
                .as_i64()
                .and_then(|n| jiff::Timestamp::from_second(n).ok())
            else {
                return Ok(None);
            };
            Event::PersonalReminder(p.channel_id, at.as_millisecond())
        }
        "post_deleted" => {
            // Deletion events may contain only identifiers. Do not decode a message body.
            let mut p:crate::removals::Position = match &data["post"] {
                Value::String(raw) => serde_json::from_str(raw),
                Value::Object(_) => serde_json::from_value(data["post"].clone()),
                _ => Ok(Default::default()),
            }.map_err(|_|Error::Protocol)?;
            if p.channel_id.is_empty() { p.channel_id=ch(); }
            if p.id.is_empty() {p.id=data["post_id"].as_str().unwrap_or_default().into();}
            if p.id.is_empty() || p.channel_id.is_empty() || (!ch().is_empty() && p.channel_id!=ch()) {return Err(Error::Protocol)}
            if let Some(actor)=data["delete_by"].as_str().filter(|v|v.len()==26&&v.bytes().all(|c|c.is_ascii_alphanumeric())){p.actor=actor.into();}
            Event::DeletedAt(p)
        }
        "posted" | "post_edited" => {
            let mut post: Post =
                serde_json::from_str(data["post"].as_str().ok_or(Error::Protocol)?)
                    .map_err(|_| Error::Protocol)?;
            if post.delete_at != 0 {
                Event::DeletedAt(crate::removals::Position::from_post(&post))
            } else {
                post.direct_event = matches!(data["channel_type"].as_str(), Some("D" | "G"));
                Event::Post(Box::new(post), kind == "posted")
            }
        }
        "post_acknowledgement_added" | "post_acknowledgement_removed" => {
            let Some(a) = data["acknowledgement"]
                .as_str()
                .and_then(|v| serde_json::from_str::<crate::peer_progress::Ack>(v).ok())
            else {
                return Ok(None);
            };
            if !ch().is_empty() && ch() != a.channel_id {
                return Ok(None);
            }
            Event::Acknowledgement(a, kind == "post_acknowledgement_added")
        }
        "channel_deleted" => Event::Removed(ch()),
        "user_removed" if data["user_id"] == me || dest["user_id"] == me => Event::Removed(ch()),
        "leave_team" if data["user_id"] == me => Event::TeamRemoved(
            data["team_id"]
                .as_str()
                .or_else(|| dest["team_id"].as_str())
                .unwrap_or_default()
                .into(),
        ),
        "delete_team" => Event::TeamRemoved(
            data["team_id"]
                .as_str()
                .or_else(|| dest["team_id"].as_str())
                .unwrap_or_default()
                .into(),
        ),
        "permission_policy_updated"
        | "team_access_control_updated"
        | "channel_access_control_updated" => Event::Revoked,
        "user_role_updated" | "memberrole_updated"
            if data["user_id"] == me || dest["user_id"] == me =>
        {
            Event::Permissions
        }
        // A second client may create a channel without a separate user_added event.
        // Re-read memberships through the existing coalesced refresh, never grant
        // access based on a channel ID from the socket.
        "channel_created" if dest["user_id"] == me && !me.is_empty() => Event::Reload,
        "group_added" | "direct_added" | "channel_updated" | "channel_restored"
        | "added_to_team" | "user_added" | "update_team" => Event::Reload,
        "open_dialog" => Event::Dialog(
            serde_json::from_str(data["dialog"].as_str().ok_or(Error::Protocol)?)
                .map_err(|_| Error::Protocol)?,
        ),
        "reaction_added" | "reaction_removed" => Event::Reaction(
            serde_json::from_str(data["reaction"].as_str().ok_or(Error::Protocol)?)
                .map_err(|_| Error::Protocol)?,
            kind == "reaction_removed",
        ),
        "user_updated" => Event::Profile(Box::new(
            serde_json::from_value(data["user"].clone()).map_err(|_| Error::Protocol)?,
        )),
        "custom_io.github.686f6c61.read-receipts_read" if dest["user_id"] == me => {
            let (Some(channel), Some(reader), Some(at)) = (
                data["channel_id"].as_str(),
                data["reader_id"].as_str(),
                data["last_viewed_at"].as_i64(),
            ) else {
                return Ok(None);
            };
            if at < 0 || reader == me {
                return Ok(None);
            }
            Event::Boundary(channel.into(), reader.into(), at)
        }
        "custom_mention-read-receipts_read_receipt_updated" => {
            let (Some(channel), Some(post)) =
                (dest["channel_id"].as_str(), data["post_id"].as_str())
            else {
                return Ok(None);
            };
            Event::ReadersChanged(channel.into(), post.into())
        }
        "status_change" => Event::Presence(
            data["user_id"].as_str().unwrap_or_default().into(),
            data["status"].as_str().unwrap_or_default().into(),
        ),
        "typing" => Event::Typing(
            ch(),
            data["user_id"].as_str().unwrap_or_default().into(),
            data["parent_id"]
                .as_str()
                .filter(|s| !s.is_empty())
                .or_else(|| data["root_id"].as_str())
                .unwrap_or_default()
                .into(),
        ),
        "preference_changed"
        | "preferences_changed"
        | "preferences_deleted"
        | "emoji_added"
        | "emoji_deleted" => Event::Settings,
        "sidebar_category_updated"
        | "sidebar_category_created"
        | "sidebar_category_deleted"
        | "sidebar_category_order_updated" => Event::Categories,
        // Server 12 sends the batched event even for a single /view.
        // Timestamps are hints, never proof that every newer post was read.
        "multiple_channels_viewed" => {
            // Some Mattermost gateways serialize the map as a JSON string.
            let raw = &data["channel_times"];
            let parsed = raw
                .as_str()
                .and_then(|v| serde_json::from_str::<Value>(v).ok());
            let Some(times) = parsed.as_ref().unwrap_or(raw).as_object() else {
                return Ok(None);
            };
            let mut ids = times.iter().filter(|(id, t)| {
                !id.trim().is_empty()
                    && t.as_i64()
                        .or_else(|| t.as_str()?.parse().ok())
                        .is_some_and(|v| v >= 0)
            });
            let Some((id, _)) = ids.next() else {
                return Ok(None);
            };
            Event::Viewed(if ids.next().is_some() {
                String::new()
            } else {
                id.clone()
            })
        }
        "channel_viewed" => Event::Viewed(ch()),
        "channel_member_updated" => {
            let raw = &data["channelMember"];
            let decoded = raw.as_str().and_then(|s| serde_json::from_str::<Value>(s).ok());
            let member = decoded.as_ref().unwrap_or(raw);
            if [ &dest["user_id"], &member["user_id"] ].iter()
                .any(|v| v.as_str().is_some_and(|id| !id.is_empty() && id != me))
            {
                return Ok(None);
            }
            match (member["channel_id"].as_str(), &member["notify_props"]) {
                (Some(id), props @ Value::Object(_)) if !id.is_empty()
                    && member["user_id"] == me && !me.is_empty()
                    && props["mark_unread"].is_string() =>
                    Event::ChannelNotify(id.into(), props.clone()),
                _ => Event::Reload,
            }
        }
        "post_unread" => {
            let room = ch();
            match (data["last_viewed_at"].as_i64(), data["msg_count"].as_i64()) {
                (Some(at), Some(count)) if !room.is_empty() && at >= 0 && count >= 0 => {
                    Event::ExplicitUnread(room, at, count)
                }
                _ => Event::Reload,
            }
        }
        "draft_created" | "draft_updated" | "draft_deleted" => Event::Work(false),
        "scheduled_post_created" | "scheduled_post_updated" | "scheduled_post_deleted" => {
            Event::Work(true)
        }
        "thread_follow_changed" => match (data["thread_id"].as_str(), data["state"].as_bool()) {
            (Some(id), Some(on)) if !id.is_empty() => Event::ThreadFollow(id.into(), on),
            _ => Event::Threads,
        },
        "thread_read_changed" => {
            if dest["user_id"]
                .as_str()
                .is_some_and(|u| !u.is_empty() && u != me)
            {
                return Ok(None);
            }
            Event::ThreadCursors(dest["team_id"].as_str().unwrap_or_default().into())
        }
        "thread_updated" => Event::Threads,
        _ => return Ok(None),
    };
    Ok(Some(result))
}
type Socket = WebSocketStream<reqwest::Upgraded>;
fn recheck_policy(api: &Api, previous: &mut Option<crate::policy::Revision>) -> Result<()> {
    let current = crate::policy::Revision::current().map_err(|_| Error::Policy)?;
    if current != *previous {
        crate::api::check_policy(&crate::policy::Policy::read(), &api.base, api.embedded_root)?;
        *previous = current;
    }
    Ok(())
}

fn recheck_trust(api: &Api, opened: u64) -> Result<()> {
    if api.http.current()?.1 != opened {
        // Drop the old socket. The listener reauthenticates over a new TLS
        // connection, and reports the certificate error if trust was revoked.
        return Err(Error::Network);
    }
    Ok(())
}

async fn connect(api: &Api, revision: &mut Option<crate::policy::Revision>) -> Result<(Socket, u64)> {
    api.ready()?;
    // Use the very same proxy, subpath and certificate policy as REST.
    let key = generate_key();
    let (client, opened) = api.http.current()?;
    let r = client
        .get(api.url("websocket"))
        .header("Connection", "Upgrade")
        .header("Upgrade", "websocket")
        .header("Sec-WebSocket-Version", "13")
        .header("Sec-WebSocket-Key", &key)
        .send()
        .await?;
    if r.status() != 101 {
        api.check(r).await?;
        return Err(Error::Protocol);
    }
    let header = |k: &str| {
        r.headers()
            .get(k)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
    };
    if !header("Upgrade").eq_ignore_ascii_case("websocket")
        || !header("Connection")
            .split(',')
            .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
        || header("Sec-WebSocket-Accept") != derive_accept_key(key.as_bytes())
        || r.headers().contains_key("sec-websocket-extensions")
    {
        return Err(Error::Protocol);
    }
    let stream = r.upgrade().await?;
    let cfg = WebSocketConfig::default()
        .max_message_size(Some(4 * 1024 * 1024))
        .max_frame_size(Some(4 * 1024 * 1024));
    let mut ws = WebSocketStream::from_raw_socket(stream, Role::Client, Some(cfg)).await;
    // A policy deployed during the TLS/HTTP upgrade must apply before the token.
    recheck_policy(api, revision)?;
    recheck_trust(api, opened)?;
    let auth =
        json!({"seq":1,"action":"authentication_challenge","data":{"token":api.token.as_str()}});
    ws.send(Message::Text(auth.to_string().into()))
        .await
        .map_err(|_| Error::Network)?;
    Ok((ws, opened))
}
async fn pump(
    settings: &crate::activity::Settings,
    api: &Api,
    me: &str,
    tx: &mpsc::Sender<Event>,
    wake: &impl Fn(),
    typing: &mut mpsc::Receiver<(String, String)>,
) -> Result<()> {
    let mut revision = crate::policy::Revision::current().map_err(|_| Error::Policy)?;
    let (mut ws, opened) = timeout(Duration::from_secs(15), connect(api, &mut revision))
        .await
        .map_err(|_| Error::Timeout)??;
    let mut next = None;
    let mut hello = false;
    let mut pinged = false;
    let mut policy = crate::activity::Activity::default();
    let mut sample = tokio::time::interval(Duration::from_secs(2));
    sample.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut received = Instant::now();
    let mut supported = true;
    let mut serial = 20_u64;
    loop {
        let wait = if !hello || pinged { 10 } else { 25 };
        let recv = tokio::select! {
        msg=tokio::time::timeout_at(received+Duration::from_secs(wait),ws.next())=>msg,
        _=sample.tick()=>{
            // This timer remains active even when presence updates are disabled.
            recheck_policy(api, &mut revision)?;
            recheck_trust(api, opened)?;
            if supported && hello && !pinged && let Some(active)=policy.sample(settings){
                serial+=1;
                let pkt=json!({"action":"user_update_active_status","seq":serial,"data":{"user_is_active":active,"manual":false}});
                timeout(Duration::from_secs(4),ws.send(Message::Text(pkt.to_string().into()))).await.map_err(|_|Error::Timeout)?.map_err(|_|Error::Network)?;
            }
            continue;
        },
        Some((channel,root))=typing.recv(),if hello&&!pinged=>{
        let pkt=json!({"action":"user_typing","seq":10,"data":{"channel_id":channel,"parent_id":root}});
        timeout(Duration::from_secs(4),ws.send(Message::Text(pkt.to_string().into()))).await.map_err(|_|Error::Timeout)?.map_err(|_|Error::Network)?;
        continue;
        }};
        let msg = match recv {
            Ok(Some(Ok(m))) => m,
            Err(_) if hello && !pinged => {
                timeout(
                    Duration::from_secs(6),
                    ws.send(Message::Ping(Default::default())),
                )
                .await
                .map_err(|_| Error::Timeout)?
                .map_err(|_| Error::Network)?;
                received = Instant::now();
                pinged = true;
                continue;
            }
            _ => return Err(Error::Network),
        };
        received = Instant::now();
        pinged = false;
        match msg {
            Message::Ping(_) => {
                timeout(Duration::from_secs(6), ws.flush())
                    .await
                    .map_err(|_| Error::Timeout)?
                    .map_err(|_| Error::Network)?;
            }
            Message::Close(_) => return Err(Error::Network),
            Message::Text(s) => {
                let v: Value = serde_json::from_str(&s).map_err(|_| Error::Protocol)?;
                if v["seq_reply"].as_i64().unwrap_or(0) > 0 {
                    if v["status"] == "FAIL" {
                        if v["seq_reply"].as_u64().unwrap_or_default() > 20 {
                            supported = false;
                            continue;
                        }
                        return Err(Error::Unauthorized);
                    }
                    continue;
                }
                let seq = v["seq"].as_u64().ok_or(Error::Protocol)?;
                if next.is_some_and(|x| x != seq) {
                    return Err(Error::Protocol);
                }
                next = Some(seq.wrapping_add(1));
                let event = if v["event"] == "hello" {
                    hello = true;
                    Some(Event::Online)
                } else if hello {
                    parse(&v, me)?
                } else {
                    return Err(Error::Protocol);
                };
                if let Some(evt) = event {
                    if let Event::Post(p, true) = &evt
                        && v["data"]["mentions"]
                            .as_str()
                            .and_then(|s| serde_json::from_str::<Vec<String>>(s).ok())
                            .is_some_and(|m| m.iter().any(|u| u == me))
                    {
                        tx.send(Event::Mention(p.id.clone()))
                            .await
                            .map_err(|_| Error::Network)?;
                    }
                    tx.send(evt).await.map_err(|_| Error::Network)?;
                    wake();
                }
            }
            _ => {}
        }
    }
}
pub async fn listen(api: Api, me: String, tx: mpsc::Sender<Event>, wake: impl Fn()) {
    let (_, rx) = mpsc::channel(1);
    listen_active(api, me, tx, wake, rx).await
}
pub async fn listen_active(
    api: Api,
    me: String,
    tx: mpsc::Sender<Event>,
    wake: impl Fn(),
    typing: mpsc::Receiver<(String, String)>,
) {
    listen_with_presence(Default::default(), api, me, tx, wake, typing).await
}
pub async fn listen_with_presence(
    settings: crate::activity::Settings,
    api: Api,
    me: String,
    tx: mpsc::Sender<Event>,
    wake: impl Fn(),
    mut typing: mpsc::Receiver<(String, String)>,
) {
    let mut attempt = 0;
    loop {
        let start = Instant::now();
        let mut err = pump(&settings, &api, &me, &tx, &wake, &mut typing)
            .await
            .err()
            .unwrap_or(Error::Network);
        if tx.is_closed() {
            break;
        }
        if start.elapsed() > Duration::from_secs(60) {
            attempt = 0
        }
        // A second request to /me cannot fix a proxy or mTLS challenge.
        if !matches!(err, Error::Rate(_) | Error::Expired | Error::ProxyAuth
            | Error::ProxyIpv6 | Error::ClientCertificate | Error::TlsHandshake | Error::Policy
            | Error::Certificate(_))
        {
            match api.me().await {
                Ok(u) if u.id != me => err = Error::Expired,
                Err(e) => err = e,
                _ => {}
            }
        }
        let delay = match err {
            Error::Rate(s) => s,
            _ => 1 << attempt,
        };
        if tx.send(Event::Offline(err, delay)).await.is_err() {
            break;
        }
        wake();
        if matches!(err, Error::Expired | Error::Terms) {
            break;
        }
        let jitter = rand::random_range(100..950);
        tokio::select! {_=sleep(Duration::from_millis(delay*1000+jitter))=>{},_=tx.closed()=>break}
        attempt = (attempt + 1).min(6)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn channel_notify_is_private_and_supports_nested_json() {
        let member = json!({"channel_id":"c","user_id":"me","notify_props":{"mark_unread":"mention"}});
        for body in [json!(member.to_string()), member] {
            let wire = json!({"event":"channel_member_updated","data":{"channelMember":body}});
            assert!(matches!(parse(&wire,"me"), Ok(Some(Event::ChannelNotify(id,p)))
                if id=="c" && p["mark_unread"]=="mention"));
            assert!(matches!(parse(&wire,"other"), Ok(None)));
        }
        assert!(matches!(parse(&json!({"event":"channel_member_updated"}),"me"), Ok(Some(Event::Reload))));
}
#[test]
    fn ktalk_socket_parses_routing_and_ignores_missing_links() {
        let mut v = serde_json::json!({"event":crate::api::ktalk::STARTED,"broadcast":{"channel_id":"channel"},"data":{"root_id":"root"}});
        assert!(parse(&v, "me").unwrap().is_none());
        v["data"]["meeting_url"] = "https://talk.example/room".into();
        assert!(
            matches!(parse(&v,"me").unwrap(),Some(Event::Meeting(c,r,url)) if c=="channel" && r=="root" && url=="https://talk.example/room")
        );
    }
    #[test]
    fn read27_explicit_unread_is_scoped_to_the_recipient() {
        let v = serde_json::json!({"event":"post_unread","broadcast":{"user_id":"me","channel_id":"room"},
            "data":{"msg_count":11,"last_viewed_at":110,"msg_count_root":8}});
        assert!(
            matches!(parse(&v,"me").unwrap(), Some(Event::ExplicitUnread(room,110,11)) if room=="room")
        );
        assert!(parse(&v, "other").unwrap().is_none());
    }
    #[test]
    fn mac006_encoded_and_misdirected_signals() {
        let mut v = serde_json::json!({"event":"multiple_channels_viewed","broadcast":{"user_id":"me"},"data":{"channel_times":r#"{"a":"42","b":-1}"#}});
        assert!(matches!(parse(&v,"me").unwrap(),Some(Event::Viewed(id)) if id=="a"));
        v["data"]["channel_times"] = serde_json::json!({"a":-1,"":12,"z":null});
        assert!(parse(&v, "me").unwrap().is_none());
        v["data"]["channel_times"] = serde_json::json!({"a":42});
        v["data"]["user_id"] = "other".into();
        for kind in [
            "channel_viewed",
            "multiple_channels_viewed",
            "post_unread",
            "thread_read_changed",
        ] {
            v["event"] = kind.into();
            assert!(parse(&v, "me").unwrap().is_none());
        }
    }
    #[test]
    fn read27_batch_event_is_a_scoped_invalidation() {
        let mut v = serde_json::json!({"event":"multiple_channels_viewed","broadcast":{"user_id":"me"},"data":{"channel_times":{"room":20}}});
        assert!(matches!(parse(&v,"me").unwrap(),Some(Event::Viewed(id)) if id=="room"));
        v["data"]["channel_times"]["other"] = 42.into();
        assert!(matches!(parse(&v,"me").unwrap(),Some(Event::Viewed(id)) if id.is_empty()));
        assert!(parse(&v, "different").unwrap().is_none());
    }
    #[test]
    fn live23_channel_viewed_is_not_mark_unread() {
        let parse_event = |kind: &str| {
            parse(
                &serde_json::json!({"event":kind,"data":{"channel_id":"room"}}),
                "me",
            )
            .unwrap()
            .unwrap()
        };
        assert!(matches!(parse_event("channel_viewed"),Event::Viewed(id) if id=="room"));
        assert!(matches!(parse_event("post_unread"), Event::Reload));
        assert!(matches!(
            parse_event("channel_member_updated"),
            Event::Reload
        ));
    }
    #[test]
    fn created_channel_refreshes_only_the_target_account() {
        let wire = json!({
            "event": "channel_created",
            "data": {"channel_id": "channel", "team_id": "team"},
            "broadcast": {"user_id": "account"}
        });
        assert!(matches!(parse(&wire, "account"), Ok(Some(Event::Reload))));
        assert!(matches!(parse(&wire, "other"), Ok(None)));
    }
    #[test]
    fn typing_keeps_parent() {
        let v = serde_json::json!({"event":"typing","broadcast":{"channel_id":"c"},"data":{"user_id":"peer","parent_id":"root"}});
        assert!(
            matches!(parse(&v,"me").unwrap(),Some(Event::Typing(c,u,r)) if c=="c" && u=="peer" && r=="root")
        );
    }
    #[test]
    fn first_direct_before_channel_list() {
        let data = json!({"event":"posted","data":{"channel_type":"D","post":json!({"id":"p","channel_id":"c","user_id":"u","message":"hi","create_at":42}).to_string()}});
        assert!(matches!(parse(&data,"me"),Ok(Some(Event::Post(p,true)))if p.direct_event));
    }
}

#[test]
fn ephemeral_reminder_is_private() {
    let v = json!({"event":"ephemeral_message","data":{"post":json!({"id":"ephemeral","user_id":"me","channel_id":"test","message":"ack","create_at":42,"props":{"type":"reminder","target_time":1800000000}}).to_string()}});
    assert!(matches!(
        parse(&v, "me").unwrap(),
        Some(Event::PersonalReminder(_, 1800000000000))
    ));
    assert!(parse(&v, "other").unwrap().is_none());
}
#[test]
fn deleted_sparse_event_with_no_message_body() {
    for post in [
        serde_json::json!({"id":"p","create_at":170,"user_id":"peer","root_id":"root"}),
        serde_json::json!({"id":"p","create_at":170,"user_id":"peer","root_id":"root"})
            .to_string()
            .into(),
    ] {
        let v = serde_json::json!({"event":"post_deleted","broadcast":{"channel_id":"ch"},"data":{"post":post}});
        assert!(
            matches!(parse(&v,"me"), Ok(Some(Event::DeletedAt(p))) if p.channel_id=="ch" && p.author=="peer" && p.root_id=="root" && p.create_at==170)
        );
    }
}
