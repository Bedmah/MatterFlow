use super::*;
use crate::files::local;
use futures_util::TryStreamExt;
use std::path::{Path, PathBuf};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio_util::io::ReaderStream;
fn key(s: &str) -> Result<&str> {
    if s.is_empty()
        || s.len() > 200
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    {
        Err(Error::Protocol)
    } else {
        Ok(s)
    }
}
// A missing map entry must not silently disappear between valid IDs.
// Keep pagination cursors and read positions at the last coherent page.
fn checked_history(page: PostList) -> Result<PostList> {
    // Repeated order entries still refer to one object. Keep the raw
    // pagination boundary, PostList::ordered removes each ID just once.
    if page
        .posts
        .iter()
        .any(|(id, post)| id.is_empty() || &post.id != id)
        || page.order.iter().any(|id| !page.posts.contains_key(id))
    {
        return Err(Error::Protocol);
    }
    Ok(page)
}
#[test]
fn history27_rejects_missing_or_mismatched_page_entries() {
    let mut list = PostList {
        order: vec!["a".into()],
        posts: Default::default(),
        prev_post_id: None,
        has_next: None,
    };
    assert!(matches!(checked_history(list), Err(Error::Protocol)));
    list = PostList {
        order: vec!["a".into()],
        posts: Default::default(),
        prev_post_id: None,
        has_next: None,
    };
    list.posts.insert(
        "a".into(),
        Post {
            id: "b".into(),
            ..Default::default()
        },
    );
    assert!(matches!(checked_history(list), Err(Error::Protocol)));
    let mut list = PostList {
        order: vec!["a".into()],
        posts: Default::default(),
        prev_post_id: None,
        has_next: None,
    };
    list.posts.insert(
        "a".into(),
        Post {
            id: "a".into(),
            ..Default::default()
        },
    );
    list.posts.insert(
        "root".into(),
        Post {
            id: "root".into(),
            ..Default::default()
        },
    );
    let mut list = checked_history(list).unwrap();
    list.order.push("a".into());
    assert_eq!(checked_history(list).unwrap().ordered().len(), 1);
}
struct PartialFile(Option<PathBuf>);
impl Drop for PartialFile {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}
impl Api {
    pub async fn usernames(&self, names: &[String]) -> Result<Vec<User>> {
        self.post("users/usernames", json!(names)).await
    }
    pub async fn config(&self) -> Result<Value> {
        self.get("config/client?format=old").await
    }
    pub async fn preferences(&self) -> Result<Vec<Preference>> {
        self.get("users/me/preferences").await
    }
    pub async fn new_category(&self, team: &str, user: &str, name: &str) -> Result<Category> {
        let uid = id(user)?;
        let team = id(team)?;
        self.post(&format!("users/{uid}/teams/{team}/channels/categories"), json!({"user_id":uid,"team_id":team,"type":"custom","display_name":name,"channel_ids":[]})).await
    }
    pub async fn categories(&self, team: &str) -> Result<Vec<Category>> {
        let mut board: Sidebar = self
            .get(&format!("users/me/teams/{}/channels/categories", id(team)?))
            .await?;
        let mut ids = std::collections::HashSet::new();
        board
            .categories
            .retain(|v| v.team_id == team && !v.id.is_empty() && ids.insert(v.id.clone()));
        board.categories.sort_by_key(|c| {
            board
                .order
                .iter()
                .position(|v| v == &c.id)
                .unwrap_or(usize::MAX)
        });
        Ok(board.categories)
    }
    pub async fn statuses(&self, users: &[String]) -> Result<Vec<Presence>> {
        self.post("users/status/ids", json!(users)).await
    }
    pub async fn custom_emoji(&self, page: usize) -> Result<Vec<Emoji>> {
        self.get(&format!("emoji?page={page}&per_page=200&sort=name"))
            .await
    }
    pub async fn small_picture(&self, file:&str)->Result<Vec<u8>> {
        let path=format!("files/{}",id(file)?);
        bytes(self.request(self.http.get(self.url(&path))).await?,3<<20).await
    }
    pub async fn media(&self, m: &MediaKey) -> Result<Vec<u8>> {
        let path = match m {
            MediaKey::Standard(name) => {
                if name.len() > 180 || !name.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
                    return Err(Error::Protocol);
                }
                self.ready()?;
                let r = self
                    .check(
                        self.http
                            .get(format!("{}/static/emoji/{name}.png", self.base))
                            .send()
                            .await?,
                    )
                    .await?;
                return bytes(r, 128 * 1024).await;
            }
            MediaKey::Avatar(u, t) => format!("users/{}/image?_={t}", id(u)?),
            MediaKey::Preview(f) => format!("files/{}/preview", id(f)?),
            MediaKey::Thumbnail(f) => format!("files/{}/thumbnail", id(f)?),
            MediaKey::Full(f) => format!("files/{}", id(f)?),
            MediaKey::Named(n) => format!("emoji/{}/image", self.emoji_by_name(n).await?.id),
            MediaKey::Emoji(e) => format!("emoji/{}/image", id(e)?),
        };
        bytes(
            self.request(self.http.get(self.url(&path))).await?,
            if matches!(m, MediaKey::Full(_)) {
                32 << 20
            } else {
                3 << 20
            },
        )
        .await
    }
    pub async fn directory(&self, team: &str, term: &str) -> Result<Vec<Channel>> {
        self.post(
            &format!("teams/{}/channels/search", id(team)?),
            json!({"term":term,"include_search_by_id":false}),
        )
        .await
    }
    pub async fn room_stats(&self,ch:&str)->Result<(u64,Option<u64>)>{
        let v:Value=self.get(&format!("channels/{}/stats",id(ch)?)).await?;
        if v["channel_id"].as_str().is_some_and(|s|s!=ch){return Err(Error::Protocol)}
        Ok((v["member_count"].as_u64().ok_or(Error::Protocol)?,
            v["pinnedpost_count"].as_u64().or_else(||v["pinned_post_count"].as_u64())))
    }
    async fn member_roles(&self, ch: &str, users: &[User]) -> Result<(Vec<String>, bool)> {
        let mut missing: std::collections::HashSet<_> =
            users.iter().map(|u| u.id.as_str()).collect();
        if missing.is_empty() {
            return Ok((vec![], false));
        }
        let keys: Vec<_> = users.iter().map(|u| &u.id).collect();
        let roles: Vec<Value> = self
            .post(&format!("channels/{}/members/ids", id(ch)?), json!(keys))
            .await?;
        let mut admins = vec![];
        for v in roles {
            let Some(uid) = v["user_id"].as_str() else {
                continue;
            };
            if v["channel_id"] != ch || !missing.remove(uid) {
                continue;
            }
            if v["scheme_admin"] == true
                || v["roles"]
                    .as_str()
                    .is_some_and(|s| s.split_whitespace().any(|r| r == "channel_admin"))
            {
                admins.push(uid.to_owned());
            }
        }
        Ok((admins, !missing.is_empty()))
    }
    pub async fn page_admins(&self, ch: &str, users: &[User]) -> Result<Vec<String>> {
        self.member_roles(ch, users).await.map(|p| p.0)
    }
    pub async fn channel_roster(&self, ch: &str, start: usize) -> Result<ChannelRoster> {
        let mut list = ChannelRoster {
            page: start,
            ..Default::default()
        };
        let mut seen = std::collections::HashSet::new();
        loop {
            let mut users = match self.participants(ch, list.page).await {
                Ok(page) => page,
                Err(Error::Rejected(400)) => {
                    // Older servers can reject the admin sort. Keep their visible users
                    // available, but don't claim to have the complete admin section.
                    let path = format!(
                        "users?in_channel={}&page={}&per_page=100",
                        id(ch)?,
                        list.page
                    );
                    let page: Vec<User> = self.get(&path).await?;
                    list.incomplete |= page.len() == 100;
                    page
                }
                Err(e @ (Error::Expired | Error::Terms | Error::Unauthorized)) => return Err(e),
                Err(_) if list.page > start => {
                    list.incomplete = true;
                    list.page -= 1;
                    break;
                }
                Err(e) => return Err(e),
            };
            list.more = users.len() == 100;
            users.retain(|u| seen.insert(u.id.clone()));
            if users.is_empty() {
                list.incomplete |= list.more;
                list.more = false;
                break;
            }
            let (admins, partial) = match self.member_roles(ch, &users).await {
                Ok(data) => data,
                Err(e @ (Error::Expired | Error::Terms | Error::Unauthorized)) => return Err(e),
                Err(_) => (vec![], true),
            };
            list.incomplete |= partial;
            // Mattermost orders scheme admins first. Fetch only the admin prefix eagerly.
            let more_admins = list.more && !list.incomplete && admins.len() == users.len();
            list.admins.extend(admins);
            list.users.extend(users);
            if !more_admins {
                break;
            }
            list.page += 1;
        }
        Ok(list)
    }
    pub async fn invite_candidates(&self, team: &str, ch: &str, term: &str) -> Result<Vec<User>> {
        let term = term.trim().trim_start_matches('@').trim();
        if term.is_empty() {
            return Ok(vec![]);
        }
        let mut users: Vec<User> = self
            .post(
                "users/search",
                json!({
                    "term":term, "team_id":id(team)?, "not_in_channel_id":id(ch)?,
                    "allow_inactive":false, "limit":30
                }),
            )
            .await?;
        let mut seen = std::collections::HashSet::new();
        users.retain(|u| u.contactable() && id(&u.id).is_ok() && seen.insert(u.id.clone()));
        Ok(users)
    }
    pub async fn unread_tail(
        &self,
        ch: &str,
        user: &str,
        flat: bool,
        crt: bool,
    ) -> Result<Membership> {
        let page = self.channel_page(ch, None, !flat).await?;
        let tail = page
            .iter()
            .filter(|p| {
                p.channel_id == ch
                    && p.delete_at == 0
                    && (flat || p.root_id.is_empty())
                    && !p.kind.starts_with("system_")
            })
            .max_by_key(|p| p.create_at)
            .ok_or(Error::Missing)?;
        let m: Membership = self
            .post(
                &format!("users/{}/posts/{}/set_unread", id(user)?, id(&tail.id)?),
                json!({"collapsed_threads_supported":crt}),
            )
            .await?;
        if m.channel_id != ch || !m.valid_for(user) {
            return Err(Error::Protocol);
        }
        Ok(m)
    }
    pub async fn participants(&self, ch: &str, page: usize) -> Result<Vec<User>> {
        self.get(&format!(
            "users?in_channel={}&page={page}&per_page=100&sort=admin&active=true",
            id(ch)?
        ))
        .await
    }
    pub async fn upload_avatar(&self, user: &str, path: &Path) -> Result<()> {
        let path = path.to_owned();
        let (name, b) = tokio::task::spawn_blocking(move || crate::files::read(&path))
            .await
            .map_err(|_| Error::LocalFile)??;
        if !matches!(
            image::guess_format(&b),
            Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg)
        ) {
            return Err(Error::LocalFile);
        }
        let form = reqwest::multipart::Form::new()
            .part("image", reqwest::multipart::Part::bytes(b).file_name(name));
        self.request(
            self.http
                .post(self.url(&format!("users/{}/image", id(user)?)))
                .multipart(form),
        )
        .await?;
        Ok(())
    }
    // Playbooks exposes its own versioned API under the configured Site URL.
    // Never use a manifest-provided host or send a session to a link in a card.
    pub async fn playbooks(
        &self,
        team: &str,
        runs: bool,
        page: usize,
        detail: Option<&str>,
    ) -> Result<Value> {
        let kind = if runs { "runs" } else { "playbooks" };
        let team = id(team)?;
        let url = format!("{}/plugins/playbooks/api/v0/{kind}", self.base);
        let path = match detail {
            Some(key) => format!("{url}/{}", id(key)?),
            None => format!("{url}?team_id={team}&page={page}&per_page=30"),
        };
        let mut data: Value = decode(self.request(self.http.get(path)).await?).await?;
        let valid = |v: &Value| {
            v["team_id"].as_str() == Some(team)
                && v["id"].as_str().is_some_and(|s| id(s).is_ok())
                && v["delete_at"].as_i64().unwrap_or(0) == 0
        };
        if let Some(key) = detail {
            if !valid(&data) || data["id"] != key {
                return Err(Error::Forbidden);
            }
        } else if data["items"].is_null() && data["total_count"] == 0 {
            data["items"] = json!([]);
        } else {
            let items = data["items"].as_array_mut().ok_or(Error::Protocol)?;
            items.retain(valid);
            items.truncate(30);
        }
        Ok(data)
    }
    /// Read on demand. The current active endpoint does not expose media state.
    /// Older versions also expose a per-channel snapshot with session details.
    pub async fn call_snapshot(&self, channel: &str) -> Result<CallSnapshot> {
        let channel = id(channel)?;
        let base = format!("{}/plugins/com.mattermost.calls", self.base);
        let active = match self
            .request(self.http.get(format!("{base}/calls/{channel}/active")))
            .await
        {
            Ok(resp) => {
                #[derive(Deserialize)]
                struct Status {
                    active: bool,
                }
                let value: Status = decode(resp).await?;
                if !value.active {
                    return Ok(CallSnapshot::default());
                }
                true
            }
            Err(Error::Missing) => false,
            Err(e) => return Err(e),
        };
        let response = match self
            .request(self.http.get(format!("{base}/{channel}")))
            .await
        {
            Ok(resp) => resp,
            Err(Error::Missing) if active => {
                return Ok(CallSnapshot {
                    active: true,
                    ..Default::default()
                });
            }
            Err(e) => return Err(e),
        };
        let state: Value = decode(response).await?;
        if state["channel_id"].as_str() != Some(channel) {
            return Err(Error::Protocol);
        }
        let call = &state["call"];
        if call.is_null() {
            return Ok(CallSnapshot::default());
        }
        id(call["id"].as_str().ok_or(Error::Protocol)?)?;
        let mut summary = CallSnapshot {
            active: true,
            thread: ["thread_id", "post_id"]
                .iter()
                .find_map(|key| id(call[*key].as_str()?).ok().map(str::to_owned)),
            sharing: call["screen_sharing_session_id"]
                .as_str()
                .map(|s| !s.is_empty()),
            ..Default::default()
        };
        if let Some(sessions) = call["sessions"].as_array() {
            let mut people = std::collections::HashSet::new();
            let mut video = std::collections::HashSet::new();
            let mut complete = true;
            for sess in sessions {
                let name = id(sess["user_id"].as_str().ok_or(Error::Protocol)?)?;
                people.insert(name);
                match sess["video"].as_bool() {
                    Some(true) => {
                        video.insert(name);
                    }
                    Some(false) => {}
                    None => complete = false,
                }
            }
            summary.participants = Some(people.len());
            summary.camera = complete.then_some(video.len())
        }
        Ok(summary)
    }

    pub async fn plugin_names(&self) -> Result<Vec<String>> {
        let list: Vec<Value> = self.get("plugins/webapp").await?;
        Ok(list
            .iter()
            .filter_map(|v| v["id"].as_str().map(str::to_owned))
            .collect())
    }
    pub async fn submit_form(&self, form: Value) -> Result<Value> {
        self.post("actions/dialogs/submit", form).await
    }
    pub async fn integration(&self, team: &str, c: &Command) -> Result<Value> {
        match c {
            Command::Action(p, action, option) => {
                self.post(
                    &format!("posts/{}/actions/{}", id(p)?, key(action)?),
                    json!({"selected_option":option}),
                )
                .await
            }
            Command::Slash(ch, root, text) => {
                self.post(
                    "commands/execute",
                    json!({"channel_id":id(ch)?,"team_id":id(team)?,"root_id":root,"command":text}),
                )
                .await
            }
            _ => Err(Error::Protocol),
        }
    }
    pub async fn command(&self, team: &str, user: &str, c: &Command) -> Result<Option<Channel>> {
        let uid = id(user)?;
        let categories = || -> Result<String> {
            Ok(format!(
                "users/{uid}/teams/{}/channels/categories",
                id(team)?
            ))
        };
        let put = |s: &str, data: Value| self.http.put(self.url(s)).json(&data);
        let delete = |s: &str| self.http.delete(self.url(s));
        let post = |s: &str, data: Value| self.http.post(self.url(s)).json(&data);
        let b=match c{
 Command::Category(v) if v.id.is_empty()=>post(&categories()?,json!({"user_id":uid,"team_id":id(team)?,"type":"custom","display_name":v.display_name,"channel_ids":v.channel_ids})),
 Command::Category(v)=>put(&format!("{}/{}",categories()?,key(&v.id)?),json!(v)),
 Command::Move(list)=>put(&categories()?,json!(list)),
 Command::RemoveCategory(cid)=>delete(&format!("{}/{}",categories()?,key(cid)?)),
 Command::ReadChannels(ids)=>{if ids.is_empty(){return Err(Error::Protocol)}for ch in ids{id(ch)?;} post("channels/members/me/mark_read",json!(ids))},
 Command::Order(list)=>put(&format!("{}/order",categories()?),json!(list)),
 Command::Preference(cat,name,value)=>{
 let body=json!([{"category":cat,"user_id":uid,"name":name,"value":value.as_deref().unwrap_or("")}]);
 if value.is_some(){put("users/me/preferences",body)}else{post("users/me/preferences/delete",body)}
 },
 Command::Join(ch,u,yes)=>if *yes{post(&format!("channels/{}/members",id(ch)?),json!({"user_id":id(u)?}))}else{delete(&format!("channels/{}/members/{}",id(ch)?,id(u)?))},
 Command::ChatSound(ch,mode)=>{if !matches!(mode.as_str(),"default"|"on"|"off"){return Err(Error::Protocol)}put(&format!("channels/{}/members/{uid}/notify_props",id(ch)?),json!({"desktop_sound":mode}))},
 Command::ChatAlerts(ch,mode)=>{if !matches!(mode.as_str(),"default"|"all"|"mention"|"none"){return Err(Error::Protocol)}put(&format!("channels/{}/members/{uid}/notify_props",id(ch)?),json!({"desktop":mode}))},
 Command::Mute(ch,on)=>put(&format!("channels/{}/members/{uid}/notify_props",id(ch)?),json!({"mark_unread":if *on{"mention"}else{"all"}})),
 Command::Create(title,slug,private)=>return self.post("channels",json!({"team_id":id(team)?,"display_name":title,"name":slug,"type":if *private{"P"}else{"O"}})).await.map(Some),
 Command::Group(users)=>{let mut all=users.clone();all.push(uid.to_owned());return self.post("channels/group",json!(all)).await.map(Some)},
 Command::Profile(v)=>put("users/me/patch",json!({"first_name":v.first_name,"last_name":v.last_name,"nickname":v.nickname,"position":v.position})),
 Command::Notify(mode)=>{let mut props=self.me().await?.notify_props;props["desktop"]=json!(mode);put("users/me/patch",json!({"notify_props":props}))},
 Command::Status(v)=>put(&format!("users/{uid}/status"),json!({"user_id":uid,"status":v})),
 Command::Custom(status)=>{let path=format!("users/{uid}/status/custom");match status{None=>delete(&path),Some(v)=>put(&path,v.clone())}},
 Command::Pin(p,on)=>post(&format!("posts/{}/{}",id(p)?,if *on{"pin"}else{"unpin"}),json!({})),
 Command::Follow(p,on)=>{let s=format!("users/{uid}/teams/{}/threads/{}/following",id(team)?,id(p)?);if *on{put(&s,json!({}))}else{delete(&s)}},
 Command::Action(..)|Command::Slash(..)=>{self.integration(team,c).await?;return Ok(None)},
 };
        self.request(b).await?;
        Ok(None)
    }
    pub async fn tracked(&self, team: &str) -> Result<Vec<Thread>> {
        Ok(self
            .tracked_page(team, None, PAGE)
            .await?
            .threads
            .unwrap_or_default())
    }
    pub async fn tracked_page(
        &self,
        team: &str,
        before: Option<&str>,
        size: usize,
    ) -> Result<Threads> {
        let mut path = format!(
            "users/me/teams/{}/threads?per_page={}&extended=true",
            id(team)?,
            size.clamp(1, 100)
        );
        if let Some(cursor) = before {
            path.push_str(&format!("&before={}", id(cursor)?));
        }
        self.get(&path).await
    }
    pub async fn unread_topics(&self, team: &str) -> Result<Vec<Thread>> {
        let mut list = vec![];
        let mut before = String::new();
        let mut expected = None;
        let mut seen = std::collections::HashSet::new();
        loop {
            let mut path = format!(
                "users/me/teams/{}/threads?per_page=100&unread=true",
                id(team)?
            );
            if !before.is_empty() {
                path.push_str(&format!("&before={}", id(&before)?));
            }
            let raw: Value = self.get(&path).await?;
            let total = raw["total_unread_threads"]
                .as_u64()
                .ok_or(Error::Protocol)?;
            if total > 10000 || expected.replace(total).is_some_and(|prev| prev != total) {
                return Err(Error::Protocol);
            }
            let page: Threads = serde_json::from_value(raw).map_err(|_| Error::Protocol)?;
            let posts = match page.threads {
                Some(threads) => threads,
                None if total == 0 => Vec::new(),
                None => return Err(Error::Protocol),
            };
            let len = posts.len();
            if len > 100
                || posts.iter().any(|t| {
                    t.id.is_empty()
                        || !seen.insert(t.id.clone())
                        || t.unread_replies < 0
                        || t.unread_mentions < 0
                })
            {
                return Err(Error::Protocol);
            }
            let Some(last) = posts.last() else { break };
            before = last.id.clone();
            for mut v in posts {
                if v.unread_mentions > 0 || v.unread_replies > 0 {
                    v.participants = None;
                    v.post = v.post.filter(|p|p.delete_at==0).map(|p| Post {
 id:p.id,user_id:p.user_id,create_at:p.create_at,
 message:if p.props["is_sensitive"]==true||p.props["is_burn_on_read"]==true||p.kind.contains("burn_on_read"){String::new()}else{p.message.chars().take(240).collect()},
                        channel_id: p.channel_id,
                        ..Default::default()
                    });
                    list.push(v);
                }
            }
            if len < 100 || list.len() >= total as usize {
                break;
            }
            if seen.len() >= 10000 {
                return Err(Error::Protocol);
            }
        }
        if expected != Some(list.len() as u64) {
            return Err(Error::Protocol);
        }
        Ok(list)
    }
    pub async fn read_thread(&self, team: &str, root: &str, at: i64) -> Result<()> {
        self.request(self.http.put(self.url(&format!(
            "users/me/teams/{}/threads/{}/read/{at}",
            id(team)?,
            id(root)?
        ))))
        .await?;
        Ok(())
    }
    pub async fn thread_page(&self, p: &str, cursor: Option<(&str, i64)>) -> Result<Vec<Post>> {
        let mut path = format!("posts/{}/thread?perPage=60&direction=up&collapsedThreads=true", id(p)?);
        if let Some((before, ts)) = cursor {
            path.push_str(&format!("&fromPost={}&fromCreateAt={ts}", id(before)?))
        }
        let result = checked_history(self.get(&path).await?)?;
        let mut posts: Vec<_> = result
            .posts
            .into_values()
            .filter(|v| v.id == p || v.root_id == p)
            .collect();
        posts.sort_by_key(|v| v.create_at);
        Ok(posts)
    }
    pub async fn pinned(&self, ch: &str) -> Result<Vec<Post>> {
        let v: PostList = self.get(&format!("channels/{}/pinned", id(ch)?)).await?;
        Ok(v.ordered())
    }
    pub async fn saved(&self, team: &str) -> Result<Vec<Post>> {
        Ok(self.saved_page(team, 0, PAGE).await?.0)
    }
    pub async fn saved_page(
        &self,
        team: &str,
        page: usize,
        size: usize,
    ) -> Result<(Vec<Post>, bool)> {
        let size = size.clamp(1, 100);
        let v: PostList = self
            .get(&format!(
                "users/me/posts/flagged?team_id={}&page={page}&per_page={size}",
                id(team)?
            ))
            .await?;
        let more = v.has_next.unwrap_or(v.order.len() >= size);
        Ok((v.ordered(), more))
    }
    pub async fn search_files(&self, team: &str, term: &str) -> Result<Vec<FileInfo>> {
        let list: FileList = self
            .post(
                &format!("teams/{}/files/search", id(team)?),
                json!({"terms":term,"is_or_search":false}),
            )
            .await?;
        let mut map = list.file_infos.unwrap_or_default();
        Ok(list
            .order
            .unwrap_or_default()
            .into_iter()
            .filter_map(|k| map.remove(&k))
            .collect())
    }
    pub async fn remind(&self, user: &str, post: &str, seconds: i64) -> Result<()> {
        if seconds <= jiff::Timestamp::now().as_second()
            || jiff::Timestamp::from_second(seconds).is_err()
        {
            return Err(Error::Rejected(400));
        }
        let path = format!("users/{}/posts/{}/reminder", id(user)?, id(post)?);
        self.request(
            self.http
                .post(self.url(&path))
                .json(&json!({"target_time":seconds})),
        )
        .await?;
        Ok(())
    }
    pub async fn get_post(&self, p: &str) -> Result<Post> {
        self.get(&format!("posts/{}", id(p)?)).await
    }
    /// Resolve replies to roots before requesting the same timeline on both sides.
    // Seek by the server's ordered IDs. A non-empty response with no visible
    // roots is still a page. Resume from its raw edge, never from a filtered ID.
    pub async fn removed_since(&self, ch: &str, at: i64) -> Result<Vec<crate::removals::Position>> {
        #[derive(serde::Deserialize)]
        struct Delta {
            posts: std::collections::HashMap<String, crate::removals::Position>,
        }
        let data: Delta = self
            .get(&format!(
                "channels/{}/posts?since={}&collapsedThreads=false",
                id(ch)?,
                at.max(1)
            ))
            .await?;
        Ok(data
            .posts
            .into_iter()
            .filter_map(|(k, p)| {
                (k == p.id
                    && p.channel_id == ch
                    && p.delete_at > 0
                    && p.create_at > 0
                    && id(&k).is_ok())
                .then_some(p)
            })
            .collect())
    }
    pub async fn unread_window(&self, ch: &str, crt: bool, edge: i64) -> Result<WindowPage> {
        let path = format!(
            "users/me/channels/{}/posts/unread?limit_before=30&limit_after=60&collapsedThreads={crt}&collapsedThreadsExtended={crt}",
            id(ch)?
        );
        let list = checked_history(self.get(&path).await?)?;
        let mut posts: Vec<_> = list
            .ordered()
            .into_iter()
            .filter(|p| p.channel_id == ch && (!crt || p.root_id.is_empty()))
            .collect();
        posts.sort_by_key(|p| p.create_at);
        if !posts.iter().any(|p| p.create_at > edge && p.delete_at == 0) {
            return Err(Error::Missing);
        }
        Ok(WindowPage {
            before: posts.first().map(|p| p.id.clone()),
            after: posts.last().map(|p| p.id.clone()),
            posts,
        })
    }
    pub async fn thread_since(
        &self,
        root: &str,
        ts: i64,
        cursor: Option<&str>,
    ) -> Result<Vec<Post>> {
        let mut path = format!(
            "posts/{}/thread?perPage=60&direction=down&fromCreateAt={ts}&collapsedThreads=true",
            id(root)?
        );
        if let Some(pid) = cursor {
            path.push_str("&fromPost=");
            path.push_str(id(pid)?);
        }
        let result = checked_history(self.get(&path).await?)?;
        let mut posts: Vec<_> = result
            .posts
            .into_values()
            .filter(|p| p.id == root || p.root_id == root)
            .collect();
        posts.sort_by_key(|p| p.create_at);
        Ok(posts)
    }
    pub async fn window_page(
        &self,
        ch: &str,
        edge: Option<&str>,
        forward: bool,
        crt: bool,
    ) -> Result<WindowPage> {
        let mut cursor = edge.map(str::to_owned);
        let mut result = WindowPage::default();
        for _ in 0..8 {
            let mut path = format!(
                "channels/{}/posts?per_page={PAGE}&collapsedThreads={crt}&collapsedThreadsExtended={crt}",
                id(ch)?
            );
            if let Some(ref p) = cursor {
                path.push_str(if forward { "&after=" } else { "&before=" });
                path.push_str(id(p)?);
            }
            let list = checked_history(self.get(&path).await?)?;
            // The server cursor points to the neighbour, but "before" is exclusive.
            // Use the oldest returned ID, otherwise a post is skipped. Older
            // servers omit prev_post_id, so fall back to the raw page length.
            let more = forward
                || list
                    .prev_post_id
                    .as_deref()
                    .map_or(list.order.len() >= PAGE, |id| !id.is_empty());
            let next = if forward {
                list.order.first()
            } else {
                list.order.last()
            }
            .cloned();
            if next.is_none() || next == cursor || next.as_deref() == edge {
                return Ok(result);
            }
            result.posts = list
                .ordered()
                .into_iter()
                .filter(|p| p.channel_id == ch && (!crt || p.root_id.is_empty() || p.delete_at > 0))
                .collect();
            if !more {
                return Ok(result);
            }
            cursor = next;
            if !result.posts.is_empty() {
                break;
            }
        }
        if forward {
            result.after = cursor
        } else {
            result.before = cursor
        }
        Ok(result)
    }
    pub async fn around_center(&self, center: Post, flat: bool) -> Result<(String, WindowPage)> {
        let ch = center.channel_id.clone();
        let cursor = id(&center.id)?;
        if center.delete_at != 0 || (!flat && !center.root_id.is_empty()) {
            return Err(Error::Missing);
        }
        let (mut window, after) = tokio::try_join!(
            self.window_page(&ch, Some(cursor), false, !flat),
            self.window_page(&ch, Some(cursor), true, !flat)
        )?;
        window.posts.push(center);
        window.posts.extend(after.posts);
        window.after = after.after;
        Ok((ch, window))
    }
    pub async fn around_mode(&self, pid: &str, flat: bool) -> Result<(String, WindowPage)> {
        let p = self.get_post(pid).await?;
        if p.id != pid {
            return Err(Error::Protocol);
        }
        self.around_center(p, flat).await
    }
    pub async fn channel_page(
        &self,
        ch: &str,
        before: Option<&str>,
        crt: bool,
    ) -> Result<Vec<Post>> {
        Ok(self.window_page(ch, before, false, crt).await?.posts)
    }
    pub async fn post_files(
        &self,
        ch: &str,
        text: &str,
        pending: &str,
        root: &str,
        files: &[String],
    ) -> Result<Post> {
        if files.is_empty() {
            return self.send(ch, text, pending, root).await;
        }
        let p:Post=self.post("posts",json!({"channel_id":id(ch)?,"message":text,"pending_post_id":pending,"root_id":root,"file_ids":files})).await?;
        if p.channel_id != ch || id(&p.id).is_err() {
            return Err(Error::Protocol);
        }
        Ok(p)
    }
    pub async fn upload_path(
        &self,
        ch: &str,
        path: &Path,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<String> {
        self.upload_selected(ch, path, None, progress).await
    }
    pub async fn upload_selected(
        &self,
        ch: &str,
        path: &Path,
        selected: Option<&crate::files::Selection>,
        progress: impl Fn(u64, u64) + Send + Sync + 'static,
    ) -> Result<String> {
        local(path)?;
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .filter(|v| !v.contains(['"', '\\', '/']) && !v.chars().any(char::is_control))
            .ok_or(Error::LocalFile)?;
        let meta = tokio::fs::symlink_metadata(path)
            .await
            .map_err(|_| Error::LocalFile)?;
        let stamp = crate::files::Stamp::read(&meta)?;
        if let Some(selected) = selected
            && selected.stamp().await? != stamp
        {
            return Err(Error::FileChanged);
        }
        let size = stamp.size;
        let cfg = self.config().await?;
        if cfg["EnableFileAttachments"] == "false" || cfg["EnableFileAttachments"] == false {
            return Err(Error::Forbidden);
        }
        if cfg["MaxFileSize"]
            .as_str()
            .and_then(|s| s.parse::<u64>().ok())
            .or_else(|| cfg["MaxFileSize"].as_u64())
            .is_some_and(|max| size > max)
        {
            return Err(Error::TooLarge);
        }
        let mut options = tokio::fs::OpenOptions::new();
        options.read(true);
        #[cfg(windows)]
        {
            // Do not follow a reparse point substituted while waiting for
            // config. Relay files have a writer lease that already denies
            // other writers. For user-selected files deny writes ourselves.
            options.custom_flags(0x0020_0000);
            if selected.is_some() {
                options.share_mode(1 | 4);
            }
        }
        let file = options.open(path).await.map_err(|_| Error::LocalFile)?;
        let actual = file.metadata().await.map_err(|_| Error::LocalFile)?;
        if crate::files::Stamp::read(&actual)? != stamp {
            return Err(Error::FileChanged);
        }
        let mut sent = 0;
        let reader = ReaderStream::with_capacity(file.take(size), 64 * 1024).inspect_ok(move |b| {
            sent += b.len() as u64;
            progress(sent, size)
        });
        let part =
            reqwest::multipart::Part::stream_with_length(reqwest::Body::wrap_stream(reader), size)
                .file_name(name.to_owned());
        let form = reqwest::multipart::Form::new()
            .text("channel_id", id(ch)?.to_owned())
            .part("files", part);
        let resp = self
            .request(
                self.http
                    .post(self.url("files"))
                    .multipart(form)
                    .timeout(Duration::from_secs(3600)),
            )
            .await?;
        let v: Value = decode(resp).await?;
        Ok(id(v["file_infos"][0]["id"].as_str().ok_or(Error::Protocol)?)?.into())
    }
    pub async fn download_path(
        &self,
        f: &FileInfo,
        path: &Path,
        progress: impl Fn(u64, u64),
    ) -> Result<()> {
        local(path)?;
        let tmp = path.with_file_name(format!(".matterflow-{:032x}.part", rand::random::<u128>()));
        let mut partial = PartialFile(None);
        let mut out = tokio::fs::File::create_new(&tmp)
            .await
            .map_err(|_| Error::LocalFile)?;
        partial.0 = Some(tmp.clone());
        self.download_into(f, &mut out, progress).await?;
        drop(out);
        #[cfg(any(windows,target_os="macos"))]
        crate::files::mark_download(&tmp)?;
        tokio::fs::hard_link(&tmp, path)
            .await
            .map_err(|_| Error::LocalFile)?;
        drop(partial);
        Ok(())
    }
    /// One inclusive range of an immutable Mattermost file. Keep authentication,
    /// rate limits and the TLS policy on the same path as normal downloads.
    pub async fn video_range(&self, file:&str, size:u64, start:u64, end:u64) -> Result<(reqwest::Response,bool)> {
        if start > end || end>=size || size>512<<20 {return Err(Error::Protocol)}
        let req=self.http.get(self.url(&format!("files/{}",id(file)?)))
            .header(reqwest::header::ACCEPT_ENCODING,"identity")
            .header(reqwest::header::RANGE,format!("bytes={start}-{end}"))
            .timeout(Duration::from_secs(3600));
        let r=tokio::time::timeout(Duration::from_secs(20),self.request(req)).await.map_err(|_|Error::Timeout)??;
        let h=r.headers();
        if h.get(reqwest::header::CONTENT_ENCODING).is_some_and(|s|!s.as_bytes().eq_ignore_ascii_case(b"identity")){return Err(Error::Protocol)}
        let span=h.get(reqwest::header::CONTENT_RANGE);
        let partial=match r.status().as_u16(){
            206 if span.and_then(|v|v.to_str().ok())==Some(format!("bytes {start}-{end}/{size}").as_str())=>true,
            200 if span.is_none()=>false,
            _=>return Err(Error::Protocol)
        };
        let expected=if partial{end-start+1}else{size};
        if r.content_length().is_some_and(|n|n!=expected){return Err(Error::Protocol)}
        Ok((r,partial))
    }
    pub async fn download_into(
        &self,
        f: &FileInfo,
        out: &mut tokio::fs::File,
        progress: impl Fn(u64, u64),
    ) -> Result<()> {
        let size = u64::try_from(f.size).map_err(|_| Error::Protocol)?;
        let mut r = self
            .request(
                self.http
                    .get(self.url(&format!("files/{}", id(&f.id)?)))
                    .timeout(Duration::from_secs(3600)),
            )
            .await?;
        let mut done = 0;
        while let Some(b) = r.chunk().await? {
            done += b.len() as u64;
            if done > size {
                return Err(Error::TooLarge);
            }
            out.write_all(&b).await.map_err(|_| Error::LocalFile)?;
            progress(done, size)
        }
        if size != done {
            return Err(Error::Protocol);
        }
        out.flush().await.map_err(|_| Error::LocalFile)?;
        Ok(())
    }
}
impl Api {
    pub async fn emoji_by_name(&self, name: &str) -> Result<Emoji> {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|v| v.is_ascii_alphanumeric() || matches!(v, b'-' | b'_' | b'+'))
        {
            return Err(Error::Protocol);
        }
        let emoji: Emoji = self.get(&format!("emoji/name/{name}")).await?;
        if emoji.name != name {
            return Err(Error::Protocol);
        }
        id(&emoji.id)?;
        Ok(emoji)
    }
    pub async fn find_emoji(&self, q: &str) -> Result<Vec<Emoji>> {
        self.post("emoji/search", json!({"term":q})).await
    }
    pub async fn read_all_threads(&self, team: &str) -> Result<()> {
        self.request(
            self.http
                .put(self.url(&format!("users/me/teams/{}/threads/read", id(team)?))),
        )
        .await?;
        Ok(())
    }
    pub async fn latest_reply(&self, root: &str) -> Result<Option<Post>> {
        let list: PostList = self
            .get(&format!(
                "posts/{}/thread?perPage=2&direction=up",
                id(root)?
            ))
            .await?;
        Ok(list
            .posts
            .into_values()
            .filter(|p| p.root_id == root && p.delete_at == 0)
            .max_by_key(|p| p.create_at))
    }
    pub async fn working_posts(&self, team: &str, scheduled: bool) -> Result<Vec<WorkingPost>> {
        let team = id(team)?;
        let mut posts: Vec<WorkingPost> = if scheduled {
            let mut rows: std::collections::HashMap<String, Option<Vec<WorkingPost>>> = self
                .get(&format!(
                    "posts/scheduled/team/{team}?includeDirectChannels=true"
                ))
                .await?;
            if !rows.contains_key(team) {
                return Err(Error::Protocol);
            }
            [team, "directChannels"]
                .into_iter()
                .flat_map(|k| rows.remove(k).flatten().unwrap_or_default())
                .collect()
        } else {
            self.get::<Option<Vec<WorkingPost>>>(&format!("users/me/teams/{team}/drafts"))
                .await?
                .unwrap_or_default()
        };
        posts.retain(|p| {
            id(&p.channel_id).is_ok()
                && (!scheduled || id(&p.id).is_ok())
                && (p.root_id.is_empty() || id(&p.root_id).is_ok())
        });
        posts.sort_by_key(|p| {
            if scheduled {
                p.scheduled_at
            } else {
                p.update_at.saturating_neg()
            }
        });
        Ok(posts)
    }
    pub async fn save_work(&self, post: &WorkingPost, scheduled: bool) -> Result<WorkingPost> {
        id(&post.channel_id)?;
        if !post.root_id.is_empty() {
            id(&post.root_id)?;
        }
        for f in post.file_ids.iter().flatten() {
            id(f)?;
        }
        let req = if !scheduled {
            self.http.post(self.url("drafts"))
        } else if post.id.is_empty() {
            self.http.post(self.url("posts/schedule"))
        } else {
            self.http
                .put(self.url(&format!("posts/schedule/{}", id(&post.id)?)))
        };
        let saved: WorkingPost = decode(self.request(req.json(post)).await?).await?;
        if saved.channel_id != post.channel_id
            || saved.root_id != post.root_id
            || saved.file_ids.as_deref().unwrap_or_default()
                != post.file_ids.as_deref().unwrap_or_default()
            || saved
                .fields
                .get("user_id")
                .is_some_and(|who| Some(who) != post.fields.get("user_id"))
            || scheduled && (id(&saved.id).is_err() || !post.id.is_empty() && post.id != saved.id)
        {
            return Err(Error::Protocol);
        }
        Ok(saved)
    }
    pub async fn remove_work(&self, p: &WorkingPost, scheduled: bool) -> Result<()> {
        let route = if scheduled {
            format!("posts/schedule/{}", id(&p.id)?)
        } else {
            let mut url = format!("users/me/channels/{}/drafts", id(&p.channel_id)?);
            if !p.root_id.is_empty() {
                url.push('/');
                url.push_str(id(&p.root_id)?);
            }
            url
        };
        self.request(self.http.delete(self.url(&route))).await?;
        Ok(())
    }
}

impl Api {
    pub async fn mention_groups(&self, user: Option<&str>, page: usize) -> Result<Vec<GroupRef>> {
        let path = match user {
            Some(uid) => format!("users/{}/groups", id(uid)?),
            None => format!(
                "groups?filter_allow_reference=true&include_member_count=true&per_page=100&page={page}"
            ),
        };
        let mut value: Value = self.get(&path).await?;
        if value.is_object() {
            value = value["groups"].take();
        }
        serde_json::from_value(value).map_err(|_| Error::Protocol)
    }
    pub async fn group_people(&self, group: &str, page: usize) -> Result<Vec<User>> {
        let mut value: Value = self
            .get(&format!(
                "groups/{}/members?per_page=60&page={page}",
                id(group)?
            ))
            .await?;
        if value.is_object() {
            value = value["members"].take();
        }
        serde_json::from_value(value).map_err(|_| Error::Protocol)
    }
}
