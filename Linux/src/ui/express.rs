//! eXpress uses the default browser. Never launch a web session on startup.
#![allow(dead_code)]
use super::*;
use std::{path::PathBuf, time::Instant};
pub mod platform {
    pub fn valid(r: [i32; 4]) -> bool {
        r[2] > 100 && r[3] > 100
    }
}
pub const HOME: &str = "https://corp.express/";
#[cfg(not(any(test, feature = "lab")))]
pub const LAB: &str = HOME;
#[cfg(any(test, feature = "lab"))]
pub const LAB: &str = "http://127.0.0.1:18073/";
fn parse_url(input: &str, lab: bool, config: bool) -> Option<url::Url> {
    if input.len() > 8192 || input.contains(['\\', '\0']) || input.chars().any(|c| c.is_control()) {
        return None;
    }
    let u = url::Url::parse(input).ok()?;
    if !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
        || config && (u.fragment().is_some() || u.query().is_some())
    {
        return None;
    }
    if lab {
        #[cfg(not(any(test, feature = "lab")))]
        return None;
        #[cfg(any(test, feature = "lab"))]
        if u.origin().ascii_serialization() != "http://127.0.0.1:18073" {
            return None;
        }
    } else if u.scheme() != "https" {
        return None;
    }
    Some(u)
}
pub fn canonical(input: &str, lab: bool) -> Option<String> {
    parse_url(input.trim(), lab, true).map(String::from)
}
pub fn trusted_origins(s: &str) -> Option<Vec<String>> {
    if s.len() > 2048 {
        return None;
    }
    s.split_whitespace()
        .map(|origin| {
            let u = parse_url(origin, false, true)?;
            (u.path() == "/").then(|| u.origin().ascii_serialization())
        })
        .collect()
}
#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    #[default]
    Off,
    Ready,
    Unknown,
    Blocked,
}
impl Phase {
    pub fn label(self, en: bool) -> &'static str {
        match (self, en) {
            (Self::Blocked, true) => "Blocked",
            (Self::Blocked, false) => "Заблокировано",
            (_, true) => "System browser",
            _ => "Системный браузер",
        }
    }
}
#[derive(Default)]
pub struct Express {
    pub phase: Phase,

    pub signed: bool,
    pub home: bool,
    pub unread: Option<u32>,
    pub activity: bool,
    pub hosted_notifications: bool,
    pub requested: Option<usize>,
    pub site_visible: Option<bool>,
    pub loaded: bool,
    pub login_route: bool,
    pub title: String,
    pub instance: u64,
    pub last_notice: Option<(i64, usize)>,
    pub received: u64,
    pub queued: u64,
    pub accepted: u64,
    pub displayed: u64,
    pub clicked: u64,
    pub permission_checked: bool,
    pub detach_closed: bool,

    pub revision: u64,
    pub shown: bool,
    pub lab: bool,
    pub root: PathBuf,
    pub next_retry: Option<Instant>,
    pub resume_visible: bool,
    pub zoom: i32,
    pub toggle: bool,
    pub drop_test: bool,
    pub permission_error: bool,
    pub decisions: [Option<bool>; 5],
    pub allow_notifications: bool,
}
impl Express {
    pub fn new(lab: bool) -> Self {
        Self {
            lab,
            zoom: 100,
            ..Default::default()
        }
    }
    pub fn active(&self) -> bool {
        false
    }
    pub fn stop(&mut self, p: Phase) {
        self.phase = p
    }
    pub fn start(&mut self, ctx: &Context, url: &str, _: &str, clear: bool, restore: bool) {
        if clear || restore {
            return;
        }
        if let Some(u) =
            canonical(url, false).filter(|u| matterflow::policy::Policy::read().allows(u))
        {
            ctx.open_url(OpenUrl::new_tab(u));
            self.phase = Phase::Unknown
        } else {
            self.phase = Phase::Blocked
        }
    }
}
