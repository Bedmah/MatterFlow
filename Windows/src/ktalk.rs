//! Mattermost plugin contract. All authenticated requests stay on the bound MM origin.
use super::{Api, Error, Result, bytes, id};
use crate::model::Post;
use serde_json::{Value, json};
use std::time::Duration;
use url::Url;

pub const PLUGIN: &str = "com.yadro.ktalk-yadro-plugin";
pub const STARTED: &str = "custom_com.yadro.ktalk-yadro-plugin_ktalk_meeting_started";
pub const POST: &str = "custom_ktalk_meeting";

pub fn card(p: &Post) -> bool {
    p.kind == POST
        && p.delete_at == 0
        && p.props["is_sensitive"] != true
        && p.props["is_burn_on_read"] != true
}

// Links from messages and socket events are untrusted. Never fetch previews,
// forward the MM session, or interpret a custom URI as a meeting.
pub fn link(raw: &str) -> Option<Url> {
    if raw.len() > 4096
        || raw.contains('\\')
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
        || !raw.get(..8)?.eq_ignore_ascii_case("https://")
        || raw[8..].split(['/', '?', '#']).next()?.contains('@')
    {
        return None;
    }
    let u = Url::parse(raw).ok()?;
    let host = u.domain()?;
    if !host.contains('.')
        || host.ends_with('.')
        || u.path().trim_matches('/').is_empty()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return None;
    }
    Some(u)
}

fn response(v: Value) -> Result<Option<Url>> {
    if !v.is_object()
        || !matches!(&v["error"], Value::Null | Value::Bool(false))
            && v["error"].as_str() != Some("")
    {
        return Err(Error::Protocol);
    }
    match &v["meeting_url"] {
        Value::Null => Ok(None),
        Value::String(raw) if raw.is_empty() => Ok(None),
        Value::String(raw) => link(raw).map(Some).ok_or(Error::Address),
        _ => Err(Error::Protocol),
    }
}

impl Api {
    pub async fn ktalk_create(
        &self,
        channel: &str,
        root: &str,
        sound: bool,
    ) -> Result<Option<Url>> {
        id(channel)?;
        if !root.is_empty() {
            id(root)?;
        }
        if self.token.is_empty() {
            return Err(Error::Unauthorized);
        }
        let endpoint = format!("{}/plugins/{PLUGIN}/api/v1/meetings", self.base);
        let req = self
            .http
            .post(endpoint)
            .timeout(Duration::from_secs(18))
            .json(&json!({
                "channel_id":channel, "topic":"", "root_id":root, "call_everyone":sound
            }));
        let resp = self.request(req).await?;
        let data = bytes(resp, 64 * 1024).await?;
        if data.is_empty() {
            return Ok(None);
        }
        response(serde_json::from_slice(&data).map_err(|_| Error::Protocol)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_invalid_join_targets_and_plugin_errors() {
        for raw in [
            "javascript:alert(1)",
            "https://a:b@talk.example/a",
            "file:///test",
            "http://talk.example/a",
            "https://127.0.0.1/a",
            "https://talk.example/",
            "https://talk.example/a\n",
            "https://talk.example\\@evil.example/a",
        ] {
            assert!(link(raw).is_none());
        }
        let good = "https://talk.example/room?a=b";
        assert!(response(json!({"error":"denied","meeting_url":good})).is_err());
        assert_eq!(
            response(json!({"error":"","meeting_url":good}))
                .unwrap()
                .unwrap()
                .as_str(),
            good
        );
        assert!(response(json!({})).unwrap().is_none());
        let mut p = Post {
            kind: POST.into(),
            ..Default::default()
        };
        assert!(card(&p));
        p.delete_at = 1;
        assert!(!card(&p));
    }
}
