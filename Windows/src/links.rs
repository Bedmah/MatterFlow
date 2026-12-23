//! Mattermost deep links remain scoped to the current origin and installation path.
use super::*;

#[derive(Debug, PartialEq)]
pub(super) enum Destination {
    Post(String),
    Channel(String),
    Thread(String),
    Profile(String),
    Direct(String),
}
pub(crate) fn valid_uri(raw: &str) -> bool {
    if raw.len() > 4096
        || !raw.is_ascii()
        || raw
            .bytes()
            .any(|b| b.is_ascii_whitespace() || b.is_ascii_control() || b"\\\"'<>#".contains(&b))
    {
        return false;
    }
    let Some((scheme, body)) = raw.split_once("://") else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("mattermost")
        || body.starts_with('/')
        || body.split('/').any(|p| matches!(p, "." | ".."))
        || body.replace("%40", "").contains('%')
    {
        return false;
    }
    let Ok(u) = url::Url::parse(&format!("https://{body}")) else {
        return false;
    };
    if u.host_str().is_none()
        || !u.username().is_empty()
        || u.password().is_some()
        || u.path().contains("//")
        || u.port() == Some(0)
    {
        return false;
    }
    if u.query_pairs().any(|(key, value)| {
        key != "thread" || value.len() != 26 || !value.bytes().all(|b| b.is_ascii_alphanumeric())
    }) {
        return false;
    }
    let parts = u.path().trim_matches('/').split('/').collect::<Vec<_>>();
    let Some(last) = parts.last() else {
        return false;
    };
    if u.query().is_none()
        && (parts.len() == 1 || u.path().ends_with('/'))
        && parts.iter().all(|v| {
            v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    {
        return true;
    }
    if matches!(parts.as_slice(), [..,"channels"|"messages",_,id] if id.len()==26 && id.bytes().all(|c|c.is_ascii_alphanumeric()))
    {
        return true;
    }
    if last.is_empty() {
        return false;
    }
    matches!(
        parts.as_slice(),
        [
            ..,
            "pl" | "thread" | "threads" | "user" | "profile" | "channel" | "channels" | "messages",
            _
        ]
    )
}
fn for_site(site: &str, raw: &str) -> Option<String> {
    if !valid_uri(raw) {
        return None;
    }
    let scheme = url::Url::parse(site).ok()?.scheme().to_owned();
    let body = raw.split_once("://")?.1;
    Some(format!("{scheme}://{body}"))
}
fn parse(site: &str, url: &str) -> Option<(String, Destination)> {
    use Destination::*;
    let base = url::Url::parse(site).ok()?;
    let u = url::Url::parse(url).ok()?;
    if base.origin() != u.origin() || !u.username().is_empty() || u.password().is_some() {
        return None;
    }
    let path = u
        .path()
        .strip_prefix(base.path().trim_end_matches('/'))?
        .strip_prefix('/')?
        .trim_end_matches('/');
    let parts = path.split('/').collect::<Vec<_>>();
    let id = |v: &str| v.len() == 26 && v.bytes().all(|b| b.is_ascii_alphanumeric());
    let name = |v: &str| {
        !v.is_empty()
            && v.len() <= 128
            && v != "."
            && v != ".."
            && v.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let user = |v: &str| {
        let v = v
            .strip_prefix('@')
            .or_else(|| v.strip_prefix("%40"))
            .unwrap_or(v);
        name(v).then(|| v.to_owned())
    };
    let (team, action) = match parts.as_slice() {
        ["pl", p] if id(p) => ("", Post(p.to_string())),
        [t, "pl", p] if id(p) => (*t, Post(p.to_string())),
        [t, "threads" | "thread", p] if id(p) => (*t, Thread(p.to_string())),
        [t, "messages" | "channels", ch, p] if id(p) && user(ch).is_some() => {
            (*t, Post(p.to_string()))
        }
        ["messages", v] if v.starts_with('@') || v.starts_with("%40") => ("", Direct(user(v)?)),
        [t, "channels", ch] if name(ch) => (
            *t,
            u.query_pairs()
                .find(|(k, v)| k == "thread" && id(v))
                .map(|(_, v)| Thread(v.into_owned()))
                .unwrap_or_else(|| Channel(ch.to_string())),
        ),
        [t, "messages", v] if v.starts_with('@') || v.starts_with("%40") => (*t, Direct(user(v)?)),
        [t, "messages", v] if name(v) => (*t, Channel(v.to_string())),
        ["_redirect", "user", v] | ["profile" | "user", v] | [_, "profile" | "user", v] => {
            ("", Profile(user(v)?))
        }
        ["_redirect", "channel", v] if name(v) => ("", Channel(v.to_string())),
        _ => return None,
    };
    (team.is_empty() || name(team)).then(|| (team.to_owned(), action))
}
// A browser may hand off the server home or a team root. Never interpret a
// generic HTTPS URL as an account switch, even when it shares the origin.
fn home_team<'a>(site: &str, target: &'a url::Url) -> Option<&'a str> {
    let base = url::Url::parse(site).ok()?;
    if base.origin() != target.origin()
        || target.query().is_some()
        || !target.username().is_empty()
        || target.password().is_some()
    {
        return None;
    }
    let path = target.path().trim_end_matches('/');
    let suffix = path.strip_prefix(base.path().trim_end_matches('/'))?;
    if suffix.is_empty() {
        return Some("");
    }
    let team = suffix.strip_prefix('/')?;
    (team.len() <= 128
        && team
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)))
    .then_some(team)
}

pub(crate) fn handoff_urls(site: &str) -> Option<(String, String)> {
    let mut base = url::Url::parse(site).ok()?;
    if base.scheme() != "https"
        || base.query().is_some()
        || base.fragment().is_some()
        || !base.username().is_empty()
        || base.password().is_some()
    {
        return None;
    }
    let prefix = base.path().trim_end_matches('/').to_owned();
    let uri = format!(
        "mattermost://{}/",
        base.as_str()
            .strip_prefix("https://")?
            .trim_end_matches('/')
    );
    if !valid_uri(&uri) {
        return None;
    }
    base.set_path(&format!("{prefix}/landing"));
    base.set_fragment(Some(&format!("{prefix}/")));
    Some((uri, base.into()))
}
impl Controller {
    pub fn accepts_uri(&self, uri: &str) -> bool {
        let Some(api) = self.api.as_ref() else {
            return false;
        };
        let Some(url) = for_site(&api.base, uri) else {
            return false;
        };
        let parsed = url::Url::parse(&url).ok();
        parse(&api.base, &url)
            .map(|p| p.0)
            .or_else(|| home_team(&api.base, parsed.as_ref()?).map(str::to_owned))
            .is_some_and(|team| {
                team.is_empty()
                    || team == "_redirect"
                    || self
                        .chat
                        .teams
                        .iter()
                        .any(|t| t.name == team || t.id == team)
            })
    }
    pub fn dispatch_uri(&mut self, uri: &str) {
        if self.accepts_uri(uri)
            && let Some(url) = self.api.as_ref().and_then(|a| for_site(&a.base, uri))
        {
            if let Some(api) = self.api.as_ref()
                && let Ok(u) = url::Url::parse(&url)
                && let Some(team) = home_team(&api.base, &u)
            {
                if let Some(t) = self
                    .chat
                    .teams
                    .iter()
                    .find(|t| t.name == team || t.id == team)
                    && t.id != self.chat.team
                {
                    self.team(t.id.clone());
                }
                return;
            }
            self.open_link(url);
        }
    }
    pub fn open_link(&mut self, url: String) {
        let Some(api) = self.api.clone() else { return };
        if valid_uri(&url) {
            self.dispatch_uri(&url);
            return;
        }
        let Some((team, dest)) = parse(&api.base, &url) else {
            if !matches!(url::Url::parse(&url),Ok(u) if matches!(u.scheme(),"http"|"https")&&u.username().is_empty()&&u.password().is_none())
            {
                return;
            }
            self.ctx.open_url(egui::OpenUrl::new_tab(url));
            return;
        };
        self.cancel("link");
        self.chat.pending_link = None;
        if !team.is_empty() && team != "_redirect" {
            let Some(t) = self
                .chat
                .teams
                .iter()
                .find(|v| v.name == team || v.id == team)
            else {
                self.error = Some(Error::Forbidden);
                return;
            };
            if t.id != self.chat.team {
                self.team(t.id.clone());
                self.chat.pending_link = Some(dest);
                return;
            }
        }
        self.follow(dest)
    }
    pub(super) fn follow(&mut self, dest: Destination) {
        use Destination::*;
        let Some(api) = self.api.clone() else { return };
        match dest {
            Post(id) => {
                self.dismiss();
                self.jump(id)
            }
            Thread(id) => self.run("link", async move {
                let post = api.get_post(&id).await?;
                if post.delete_at != 0 || post.id != id {
                    return Err(Error::Missing);
                }
                Ok(Reply::ThreadLink(
                    post.channel_id,
                    if post.root_id.is_empty() {
                        id
                    } else {
                        post.root_id
                    },
                ))
            }),
            Channel(name) => {
                if let Some(ch) = self
                    .chat
                    .channels
                    .iter()
                    .find(|v| v.name == name || v.id == name)
                {
                    self.open(ch.id.clone())
                } else {
                    self.error = Some(Error::Forbidden)
                }
            }
            Direct(ref name) | Profile(ref name) => {
                let direct = matches!(dest, Direct(_));
                let name = name.clone();
                self.run("link", async move {
                    Ok(Reply::PersonLink(
                        Box::new(api.username(&name).await?),
                        direct,
                    ))
                });
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links22_portal_handoff() {
        use Destination::*;
        let site = "https://chat.test:9443/org";
        let (native, web) = handoff_urls(site).unwrap();
        assert_eq!(native, "mattermost://chat.test:9443/org/");
        assert_eq!(web, "https://chat.test:9443/org/landing#/org/");
        assert_eq!(
            handoff_urls("https://chat.test/").unwrap().1,
            "https://chat.test/landing#/"
        );
        for invalid in [
            "http://chat.test",
            "https://u@chat.test",
            "https://chat.test/?key=x",
            "https://chat.test/#token",
        ] {
            assert!(handoff_urls(invalid).is_none())
        }
        let route = |raw: &str| parse(site, &for_site(site, raw)?);
        for login in ["@test.user", "%40test.user"] {
            for prefix in ["team/", "_redirect/", ""] {
                let raw = format!("{native}{prefix}messages/{login}");
                assert_eq!(route(&raw).unwrap().1, Direct("test.user".into()));
            }
        }
        assert_eq!(
            route(&format!("{native}_redirect/user/test.user"))
                .unwrap()
                .1,
            Profile("test.user".into())
        );
        assert_eq!(
            route(&format!(
                "{native}team/messages/@test.user/{}",
                "a".repeat(26)
            ))
            .unwrap()
            .1,
            Post("a".repeat(26))
        );
        for raw in [
            "mattermost://chat.test/org/team/messages/@sam",
            "mattermost://chat.test:9443/org2/team/messages/@sam",
            "mattermost://chat.test:9443/org/team/messages/@sam?token=bad",
            "mattermost://chat.test:9443/org/team/messages/%40demo%2fother",
        ] {
            assert_eq!(route(raw), None);
        }
        assert_eq!(home_team(site, &url::Url::parse(site).unwrap()), Some(""));
        assert_eq!(
            home_team(site, &url::Url::parse(&format!("{site}/team")).unwrap()),
            Some("team")
        );
        assert_eq!(
            home_team(site, &url::Url::parse(&format!("{site}2")).unwrap()),
            None
        );
    }
    #[test]
    fn uri_dispatch() {
        let base = "https://chat.test/mm";
        for uri in [
            "mattermost://chat.test/mm/t/channels/design",
            "mattermost://chat.test/mm/t/messages/@anna",
            "mattermost://chat.test/mm/_redirect/user/sam",
            "mattermost://chat.test/mm/t/threads/aaaaaaaaaaaaaaaaaaaaaaaaaa",
            "mattermost://chat.test/mm/t/pl/aaaaaaaaaaaaaaaaaaaaaaaaaa",
        ] {
            assert!(parse(base, &for_site(base, uri).unwrap()).is_some());
        }
        for bad in [
            "mattermost://user@chat.test/t/channels/x",
            "file:///tmp/x",
            "mattermost://chat.test/t/channels/%2e%2e",
            "mattermost://chat.test/t/channels/abc?url=https://evil",
            "mattermost://chat.test/t/channels/x --other",
            "mattermost://chat.test/t/channels/x%00",
            "mattermost://chat.test/t/channels/x/../y",
            "mattermost://chat.test/oauth/callback",
        ] {
            assert!(!valid_uri(bad), "{bad}");
        }
        assert!(
            parse(
                base,
                &for_site(base, "mattermost://other.test/mm/t/channels/x").unwrap()
            )
            .is_none()
        );
    }
    #[test]
    fn internal_link_origin_path_and_actions() {
        use Destination::*;
        let base = "https://chat.example.org/mm";
        let target = |s: &str| parse(base, &format!("{base}/{s}")).map(|x| x.1);
        let id = "a".repeat(26);
        assert_eq!(
            target(&format!("t/pl/{id}?v=1#anchor")),
            Some(Post(id.clone()))
        );
        assert_eq!(
            target(&format!("t/channels/town-square?thread={id}")),
            Some(Thread(id))
        );
        assert_eq!(
            target("t/channels/town-square"),
            Some(Channel("town-square".into()))
        );
        assert_eq!(target("_redirect/user/anne"), Some(Profile("anne".into())));
        assert_eq!(target("t/messages/@sam"), Some(Direct("sam".into())));
        for url in [
            "https://chat.example.org/mms/t/user/other",
            "http://chat.example.org/mm/t/user/a",
            "https://chat.example.org.evil.invalid/mm/t/user/a",
            "https://chat.example.org/mm/t/user/a%2Fb",
        ] {
            assert_eq!(parse(base, url), None)
        }
    }
}
