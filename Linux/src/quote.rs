//! Permalink replies use the authenticated post endpoint only, never the displayed URL.
use super::*;
use std::cell::RefCell;
use std::collections::VecDeque;
pub fn reminder_post(p: &Post) -> Option<&str> {
    if p.kind != "reminder" {
        return None;
    }
    p.props["post_id"]
        .as_str()
        .filter(|id| valid(id) && *id != p.id)
}
pub(super) fn valid(id: &str) -> bool {
    id.len() == 26
        && id
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}
pub fn link(base: &str, team: &str, id: &str) -> Option<String> {
    if base.is_empty()
        || team.is_empty()
        || !team
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
        || !valid(id)
    {
        return None;
    }
    Some(format!("{}/{team}/pl/{id}", base.trim_end_matches('/')))
}
pub fn parse<'a>(c: &Chat, base: &str, raw: &'a str) -> Option<(&'a str, &'a str)> {
    let raw = unindent(raw)?
        .strip_prefix('>')?
        .trim_start_matches([' ', '\t']);
    split(c, base, raw)
}

// Only the first line can be a card. Never consume a Markdown code block or
// follow the supplied URL. The authenticated API resolves the validated ID.
fn unindent(raw: &str) -> Option<&str> {
    let line = raw.trim_start_matches(' ');
    (raw.len() - line.len() <= 3).then_some(line)
}
pub fn display<'a>(c: &Chat, base: &str, p: &'a Post, cards: bool) -> Option<(&'a str, &'a str)> {
    if !cards && p.user_id != c.me.id {
        return None;
    }
    // A structured desktop reply may include a Markdown fallback for clients
    // without quote cards. Require matching metadata, ID and complete framing.
    if let Some(id) = p.props["mattermost_qt_reply_to_post_id"]
        .as_str()
        .filter(|v| valid(v) && *v != p.id)
        && let Some(prefix) = p.message.strip_prefix("> [Replying to ")
        && let Some((head, rest)) = prefix.split_once("\n> ")
        && let Some((author, target)) = head
            .strip_suffix(')')
            .and_then(|v| v.rsplit_once("](/_redirect/pl/"))
        && !author.trim().is_empty()
        && !author.contains(['\n', '\r'])
        && target == id
        && let Some((summary, body)) = rest.split_once("\n>\n\n")
        && !summary.contains(['\n', '\r'])
    {
        return Some((target, body));
    }
    parse(c, base, &p.message).or_else(|| {
        if !cards || !p.kind.is_empty() || p.props["attachments"].is_array() {
            return None;
        }
        split(c, base, unindent(&p.message)?)
    })
}
fn split<'a>(c: &Chat, base: &str, raw: &'a str) -> Option<(&'a str, &'a str)> {
    if !raw.starts_with(['h', 'H', '<', '[']) {
        return None;
    }
    let (line, rest) = raw.split_once('\n').unwrap_or((raw, ""));
    let line = line.trim_end_matches(['\r', ' ', '\t', '\u{a0}']);
    let body = match rest.split_once('\n') {
        Some((gap, body)) if matches!(gap.trim(), "" | ">") => body,
        _ => rest,
    };
    let url = if let Some(inner) = line.strip_prefix('[') {
        let (label, href) = inner.strip_suffix(')')?.split_once("](")?;
        (label == href).then_some(href)?
    } else {
        line.strip_prefix('<')
            .and_then(|v| v.strip_suffix('>'))
            .unwrap_or(line)
    };
    let base = base.trim_end_matches('/');
    let (origin, rest) = base.split_once("://")?;
    let host = rest.split('/').next()?;
    let n = origin.len() + 3 + host.len();
    if host.is_empty() || !url.get(..n)?.eq_ignore_ascii_case(&base[..n]) {
        return None;
    }
    let path = url[n..].strip_prefix(&base[n..])?.strip_prefix('/')?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let (team, id) = if let Some(id) = path.strip_prefix("pl/") {
        ("", id)
    } else {
        path.split_once("/pl/")?
    };
    if !valid(id) || !(matches!(team, "" | "_redirect") || c.teams.iter().any(|t| t.name == team)) {
        return None;
    }
    Some((id, body))
}
impl Chat {
    pub fn permalink(&self, base: &str, id: &str) -> Option<String> {
        let team = self.teams.iter().find(|t| t.id == self.team)?;
        link(base, &team.name, id)
    }
    pub fn outgoing(&self, base: &str, target: Option<&str>, body: &str) -> Result<String> {
        let message = if let Some(id) = target {
            format!(
                "> {}\n\n{body}",
                self.permalink(base, id).ok_or(Error::Address)?
            )
        } else {
            body.to_owned()
        };
        let limit = self.extra.cfg["MaxPostSize"]
            .as_str()
            .and_then(|s| s.parse::<usize>().ok())
            .filter(|n| *n > 0)
            .unwrap_or(16383);
        let length = message.chars().count();
        if length > limit {
            return Err(Error::MessageTooLong { limit, excess: length - limit });
        }
        Ok(message)
    }
}
pub enum State {
    Found(Box<Post>),
    Gone,
    Retry,
}
#[derive(Default)]
pub struct Cache {
    data: HashMap<String, (State, Instant)>,
    pending: RefCell<VecDeque<String>>,
    active: Option<String>,
    pub highlight: Option<(String, Instant)>,
}
impl Cache {
    pub fn lookup(&self, id: &str) -> Option<&State> {
        if let Some((s, t)) = self.data.get(id)
            && t.elapsed() < Duration::from_secs(90)
        {
            return Some(s);
        }
        if valid(id) && self.active.as_deref() != Some(id) {
            let mut q = self.pending.borrow_mut();
            if q.len() < 24 && !q.iter().any(|k| k == id) {
                q.push_back(id.into())
            }
        }
        // Keep the same slot during revalidation; never replace the card with a loading frame.
        self.data.get(id).map(|(s, _)| s)
    }
    pub fn changed(&mut self, p: &Post) {
        if p.delete_at != 0 {
            self.removed(&p.id);
            return;
        }
        if let Some((State::Found(old), _)) = self.data.get_mut(&p.id)
            && p.update_at >= old.update_at
            && old.channel_id == p.channel_id
        {
            old.message = p.message.chars().take(512).collect();
            old.update_at = p.update_at;
            if p.metadata.is_some() {
                old.metadata = p.metadata.clone();
            }
        }
    }
    pub fn invalidate(&mut self, id: &str) {
        if self.active.as_deref() == Some(id) {
            self.active = None;
        }
        self.data.remove(id);
    }
    pub fn removed(&mut self, id: &str) {
        self.invalidate(id);
        self.insert(id.into(), State::Gone);
    }
    pub fn finish(&mut self, id: String, state: State) {
        if self.active.take().as_ref() == Some(&id) {
            self.insert(id, state);
        }
    }
    fn insert(&mut self, id: String, state: State) {
        self.pending.get_mut().retain(|v| *v != id);
        if self.data.len() >= 96
            && let Some(old) = self
                .data
                .iter()
                .min_by_key(|(_, (_, t))| *t)
                .map(|(k, _)| k.clone())
        {
            self.data.remove(&old);
        }
        self.data.insert(id, (state, Instant::now()));
    }
}
impl Controller {
    pub fn quote_tick(&mut self) {
        if self.running("quote") || self.paused {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let Some(id) = self.chat.quotes.pending.get_mut().pop_front() else {
            return;
        };
        self.chat.quotes.active = Some(id.clone());
        self.run("quote", async move {
            let state = match api.get_post(&id).await {
                Ok(mut p) if p.id == id && p.delete_at == 0 => {
                    p.props = Default::default();
                    p.message = p.message.chars().take(512).collect();
                    p.metadata = p.metadata.map(|mut m| {
                        m.reactions = None;
                        if let Some(files) = &mut m.files {
                            files.truncate(1)
                        }
                        m
                    });
                    State::Found(Box::new(p))
                }
                Ok(_)
                | Err(Error::Missing | Error::Forbidden | Error::Unauthorized | Error::Expired) => {
                    State::Gone
                }
                Err(_) => State::Retry,
            };
            Ok(Reply::Quote(id, state))
        })
    }
    pub fn quote_jump(&mut self, id: String) {
        let c = &mut self.chat;
        if matches!(c.quotes.lookup(&id), Some(State::Retry)) {
            c.quotes.invalidate(&id);
            self.ctx.request_repaint();
            return;
        }
        if matches!(c.quotes.lookup(&id), Some(State::Gone)) {
            return;
        }
        if matches!(&c.panel, Panel::Thread(_))
            && c.results.iter().any(|p| p.id == id && p.delete_at == 0)
        {
            c.thread_ui.jump = Some(id);
            self.ctx.request_repaint();
            return;
        }
        // A loaded target outside the discussion can otherwise stay hidden
        // behind the full-width thread on a small window.
        if matches!(c.panel, Panel::Thread(_))
            && c.feed
                .posts
                .iter()
                .any(|p| p.id == id && p.channel_id == c.current && p.delete_at == 0)
        {
            self.dismiss();
        }
        self.jump(id)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn deletion_wins_against_late_preview() {
        let id = "abcdefghijklmnopqrstuvwxyz";
        let mut cache = Cache::default();
        for _ in 0..40 {
            assert!(cache.lookup(id).is_none());
        }
        assert_eq!(cache.pending.borrow().len(), 1);
        cache.active = cache.pending.get_mut().pop_front();
        cache.removed(id);
        cache.finish(id.into(), State::Found(Box::default()));
        assert!(matches!(cache.lookup(id), Some(State::Gone)));
    }
    #[test]
    fn structured_fallback_requires_the_same_link_and_property() {
        let c = Chat::default();
        let id = "abcdefghijklmnopqrstuvwxyz";
        let mut p = Post {
            user_id: "peer".into(),
            message: format!("> [Replying to A](/_redirect/pl/{id})\n> first\n>\n\nReplying to A"),
            ..Default::default()
        };
        assert!(display(&c, "", &p, true).is_none());
        p.props = serde_json::json!({"mattermost_qt_reply_to_post_id":id});
        assert_eq!(display(&c, "", &p, true), Some((id, "Replying to A")));
        assert!(display(&c, "", &p, false).is_none());
        p.message = p.message.replace("first", "first\nsecond");
        assert!(display(&c, "", &p, true).is_none());
        p.message = p
            .message
            .replace("first\nsecond", "first")
            .replace(id, "bbbbbbbbbbbbbbbbbbbbbbbbbb");
        assert!(display(&c, "", &p, true).is_none());
    }
    #[test]
    fn incoming_links_with_or_without_reply_text() {
        let c = Chat::default();
        let base = "https://chat.example.invalid/mattermost";
        let id = "abcdefghijklmnopqrstuvwxyz";
        let link = format!("{base}/_redirect/pl/{id}");
        let mut p = Post {
            user_id: "peer".into(),
            ..Default::default()
        };
        for prefix in [
            format!("> {link}"),
            format!(">{link}  "),
            format!("> <{link}>"),
            format!("> [{link}]({link})"),
            format!("  >  {link}"),
            link.replace("chat.example.invalid", "CHAT.example.invalid"),
            link.clone(),
        ] {
            for (separator, text) in [
                ("", ""),
                ("\n", "текст"),
                ("\r\n", "текст"),
                ("\n \n", "  ответ\n"),
            ] {
                p.message = format!("{prefix}{separator}{text}");
                assert_eq!(display(&c, base, &p, true), Some((id, text)), "{prefix:?}");
                assert!(display(&c, base, &p, false).is_none());
            }
        }
        for other in [
            format!("    > {link}"),
            format!("> {link} extra"),
            format!("> [see]({link})"),
            format!("> {link}?url=elsewhere"),
            format!("> {link}\n    code")
                .replace("chat.example.invalid", "chat.example.invalid.evil"),
            format!("> {link}").replace("/mattermost/", "/Mattermost/"),
        ] {
            p.message = other;
            assert!(display(&c, base, &p, true).is_none());
        }
    }
    #[test]
    fn text_limit_counts_unicode_and_reports_excess() {
        let mut c = Chat::default();
        let body = "я".repeat(16_383);
        assert!(c.outgoing("", None, &body).is_ok());
        assert_eq!(
            c.outgoing("", None, &format!("{body}🙂")),
            Err(Error::MessageTooLong { limit: 16_383, excess: 1 })
        );
        c.extra.cfg = serde_json::json!({"MaxPostSize": "3"});
        assert_eq!(
            c.outgoing("", None, "🙂й\n世界"),
            Err(Error::MessageTooLong { limit: 3, excess: 2 })
        );
    }
    #[test]
    fn exact_links_and_verbatim_body() {
        let mut c = Chat {
            team: "a".into(),
            ..Default::default()
        };
        c.teams.push(Team {
            id: "a".into(),
            name: "demo".into(),
            display_name: String::new(),
        });
        let id = "abcdefghijklmnopqrstuvwxyz";
        let base = "https://chat.example.invalid:8443/path";
        let body = "  ответ\n\n    код\n ";
        let wire = c.outgoing(base, Some(id), body).unwrap();
        assert_eq!(wire, format!("> {base}/demo/pl/{id}\n\n{body}"));
        assert_eq!(parse(&c, base, &wire), Some((id, body)));
        assert_eq!(
            parse(&c, base, &wire.replacen("\n\n", "\r\n\r\n", 1)),
            Some((id, body))
        );
        for other in [
            "http://chat.example.invalid:8443/path",
            "https://chat.example.invalid/path",
            "https://chat.example.invalid:8443",
            "https://chat.example.invalid.example:8443/path",
        ] {
            assert!(parse(&c, other, &wire).is_none())
        }
        for raw in [
            format!("code {wire}"),
            wire.replace("/demo/", "/bad/"),
            wire.replace(id, "a"),
            wire.replace("/pl/", "/../pl/"),
            format!("~~~\n{wire}"),
        ] {
            assert!(parse(&c, base, &raw).is_none())
        }
        for path in ["demo/pl", "_redirect/pl", "pl"] {
            let incoming = format!("> <{base}/{path}/{id}>\r\n\r\n{body}");
            assert_eq!(parse(&c, base, &incoming), Some((id, body)));
        }
        assert!(c.outgoing(base, Some(""), body).is_err());
        assert!(c.outgoing(base, Some(id), &"a".repeat(16383)).is_err())
    }
}
