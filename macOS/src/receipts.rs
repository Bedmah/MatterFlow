//! Optional providers, scoped to one authenticated controller. The plugin endpoint
//! returns only the caller's own reader lists. WS is a refresh hint for those lists.
use super::*;
use matterflow::peer_progress::{Ack, Evidence, Message, Probe, ResultSet, Tracker};

// Keep at most one pending snapshot per controller. The worker exits when
// idle. Clear and account replacement are barriers, so a late encrypted
// snapshot cannot reappear after logout or overwrite a different account.
#[derive(Default)]
pub(super) struct Writer {
    queue: std::sync::Arc<std::sync::Mutex<Queue>>,
    worker: Option<std::thread::JoinHandle<()>>,
}
#[derive(Default)]
struct Queue {
    running: bool,
    next: Option<(u8, String, matterflow::peer_progress::Journal)>,
}
impl Writer {
    pub(super) fn schedule(
        &mut self,
        slot: u8,
        scope: &str,
        journal: &matterflow::peer_progress::Journal,
    ) {
        if scope.is_empty() {
            return;
        }
        let snapshot = (slot, scope.to_owned(), journal.clone());
        let Ok(mut q) = self.queue.lock() else { return };
        q.next = Some(snapshot);
        if q.running {
            return;
        }
        let queue = self.queue.clone();
        q.running = true;
        match std::thread::Builder::new()
            .name("read-history".into())
            .spawn(move || {
                loop {
                    let job = {
                        let Ok(mut q) = queue.lock() else { return };
                        if let Some(job) = q.next.take() {
                            job
                        } else {
                            q.running = false;
                            return;
                        }
                    };
                    let (slot, scope, journal) = job;
                    let _ = journal.save(slot, &scope);
                }
            }) {
            Ok(w) => self.worker = Some(w),
            Err(_) => {
                q.running = false;
            }
        }
    }
    pub(super) fn flush(&mut self) {
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
    pub(super) fn clear(&mut self, slot: u8) {
        if let Ok(mut q) = self.queue.lock() {
            q.next = None;
        }
        self.flush();
        matterflow::peer_progress::Journal::clear(slot);
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        self.flush()
    }
}

include!("preview_receipts.rs");

struct DialogProgress {
    tracker: Tracker,
    gate: Gate,
    used: Instant,
    unavailable: bool,
}
#[derive(Default)]
pub(super) struct Progress {
    pub(super) journal: matterflow::peer_progress::Journal,
    cache: HashMap<String, DialogProgress>,
    next: Option<Instant>,
    again: Option<Instant>,
    pub(super) front: bool,
    last_check: Option<Instant>,
}
fn message(p: &Post) -> Message<'_> {
    // Timeline rows come from history, server echo or accepted send. Local
    // pending/failed items are separate outbox entries and never enter it.
    Message {
        id: &p.id,
        channel_id: &p.channel_id,
        user_id: &p.user_id,
        root_id: &p.root_id,
        kind: &p.kind,
        create_at: p.create_at,
        delete_at: p.delete_at,
        accepted: regular(p),
    }
}
fn acks(p: &Post) -> &[Ack] {
    p.metadata
        .as_ref()
        .and_then(|m| m.acknowledgements.as_deref())
        .unwrap_or_default()
}
fn confirmed(p: &Post, who: &str) -> bool {
    acks(p).iter().any(|a| {
        a.user_id == who
            && a.channel_id == p.channel_id
            && a.post_id == p.id
            && a.acknowledged_at >= p.create_at
    })
}
impl Progress {
    pub(super) fn remove(&mut self, ch: &str) {
        self.cache.remove(ch);
        self.journal.remove(ch);
    }
    fn leave(&mut self) {
        for item in self.cache.values_mut() {
            item.tracker.leave()
        }
        self.front = false;
        self.again = None;
        self.next = None;
    }
    pub(super) fn wake(&mut self, send: bool) {
        let now = Instant::now();
        if send {
            self.again = Some(now + Duration::from_secs(10));
        }
        let when = now + Duration::from_millis(if send { 2500 } else { 160 });
        self.next = Some(self.next.map_or(when, |v| v.min(when)));
    }
    fn ensure_dialog(&mut self,c:&Chat,ch:&Channel,base:&str,who:&str)->Option<()> {
        if self.cache.len() >= 64
            && !self.cache.contains_key(&ch.id)
            && let Some(k) = self
                .cache
                .iter()
                .filter(|(id,_)| **id != c.current)
                .min_by_key(|(_, v)| v.used)
                .map(|(k, _)| k.clone())
        {
            self.cache.remove(&k);
        }
        if self
            .cache
            .get(&ch.id)
            .is_none_or(|v| !v.tracker.same_peer(who))
        {
            let tracker = Tracker::new(base, &c.me.id, &ch.id, &ch.kind, &ch.name)?;
            self.cache.insert(
                ch.id.clone(),
                DialogProgress {
                    tracker,
                    gate: Default::default(),
                    used: Instant::now(),
                    unavailable: false,
                },
            );
        }
        Some(())
    }
    fn request(
        &mut self,
        c: &Chat,
        base: &str,
        counts: &HashMap<String, (usize, Option<String>)>,
        edges: &HashMap<String, (String, i64)>,
        force: bool,
    ) -> Option<Probe> {
        let ch = c.active()?;
        let who = peer(c, &ch.id)?;
        self.ensure_dialog(c,ch,base,who)?;
        let d = self.cache.get_mut(&ch.id)?;
        if !force && matches!(d.gate.support, Support::Denied) {
            self.next = None;
            return None;
        }
        if !d.gate.ready()
            && (!force || matches!(d.gate.support, Support::Denied | Support::Offline))
        {
            self.next = d.gate.retry;
            return None;
        }
        let now = Instant::now();
        self.last_check = Some(now);
        d.used = now;
        let ids: HashSet<_> = c.feed.posts.iter().map(|p| p.id.as_str()).collect();
        d.tracker.retain(|id| ids.contains(id));
        let probe = d.tracker.begin(
            c.feed
                .posts
                .iter()
                .filter(|p| {
                    !confirmed(p, who)
                        && !counts.contains_key(&p.id)
                        && !edges
                            .get(&ch.id)
                            .is_some_and(|(reader, t)| reader == who && *t >= p.create_at)
                })
                .map(message),
        );
        self.next = probe.as_ref().map(|_| {
            self.again
                .take()
                .filter(|&t| t > now)
                .unwrap_or(now + Duration::from_secs(10))
        });
        probe
    }
}
impl Controller {
    fn progress_tick(&mut self, active: bool, force: bool) {
        let b = &mut self.receipts;
        if !active
            || self.paused
            || self.chat.loading
            || peer(&self.chat, &self.chat.current).is_none()
        {
            b.progress.front = false;
            return;
        }
        if !b.progress.front || force {
            b.progress.wake(false)
        }
        b.progress.front = true;
        let Some(mut time) = b.progress.next else {
            return;
        };
        if let Some(t) = b.progress.last_check {
            time = time.max(t + Duration::from_secs(1))
        }
        if !force && time > Instant::now() {
            self.ctx
                .request_repaint_after(time.saturating_duration_since(Instant::now()));
            return;
        }
        if self.running("receipt-peer") {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        let b = &mut self.receipts;
        let probe = b
            .progress
            .request(&self.chat, &api.base, &b.counts, &b.edges, force);
        if let Some(at) = b.progress.next {
            self.ctx
                .request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
        let Some(probe) = probe else { return };
        let id = probe.channel_id().to_owned();
        let me = self.chat.me.id.clone();
        let epoch = self.serial_session;
        self.run("receipt-peer", async move {
            let result = api.peer_progress(&me, probe).await;
            Ok(Reply::Receipts(Response::Standard(epoch, id, result)))
        });
    }
    pub(super) fn acknowledgement(&mut self, a: Ack, add: bool) {
        if peer(&self.chat, &a.channel_id) != Some(&a.user_id) {
            return;
        }
        for p in self
            .chat
            .feed
            .posts
            .iter_mut()
            .chain(&mut self.chat.results)
            .chain(self.chat.extra.snippets.get_mut(&a.channel_id))
            .chain(self.chat.extra.cache.get_mut(&a.channel_id).into_iter().flat_map(|t|t.posts.iter_mut()))
            .chain(self.chat.preview.held.get_mut(&a.channel_id))
            .filter(|p| {
                p.id == a.post_id
                    && p.channel_id == a.channel_id
                    && p.user_id == self.chat.me.id
                    && regular(p)
            })
        {
            let list = p
                .metadata
                .get_or_insert_with(Default::default)
                .acknowledgements
                .get_or_insert_default();
            list.retain(|v| v.user_id != a.user_id);
            if add && a.acknowledged_at >= p.create_at {
                list.push(a.clone())
            }
        }
        if self.chat.current == a.channel_id {
            self.receipts.progress.wake(false)
        }
    }
}

#[derive(Default, Clone, Copy)]
enum Support {
    #[default]
    Unknown,
    Yes,
    Denied,
    Route,
    Unsupported,
    Invalid,
    Offline,
}
#[derive(Default)]
struct Gate {
    support: Support,
    retry: Option<Instant>,
}
impl Gate {
    fn ready(&self) -> bool {
        self.retry.is_none_or(|t| t <= Instant::now())
    }
    fn update<T>(&mut self, result: Result<T>) -> Option<T> {
        let (support, wait) = match result {
            Ok(data) => {
                self.support = Support::Yes;
                self.retry = None;
                return Some(data);
            }
            Err(Error::Missing) => (Support::Route, 300),
            Err(Error::Server(501)) => (Support::Unsupported, 600),
            Err(Error::Protocol | Error::Rejected(_)) => (Support::Invalid, 120),
            Err(Error::Forbidden | Error::Unauthorized) => (Support::Denied, 600),
            Err(Error::Rate(s)) => (Support::Offline, s.max(60)),
            Err(_) => (Support::Offline, 90),
        };
        self.support = support;
        self.retry = Some(Instant::now() + Duration::from_secs(wait));
        None
    }
    fn text(&self, en: bool) -> &'static str {
        let labels = match self.support {
            Support::Unknown => ["поддержка не проверена", "not checked"],
            Support::Yes => ["доступно", "available"],
            Support::Route => ["маршрут недоступен (404)", "route unavailable (404)"],
            Support::Unsupported => ["сервер не поддерживает (501)", "not supported (501)"],
            Support::Invalid => ["неожиданный ответ сервера", "unexpected server response"],
            Support::Denied => ["нет доступа", "restricted"],
            Support::Offline => [
                "сеть или сервер недоступны",
                "network or server unavailable",
            ],
        };
        labels[en as usize]
    }
}
pub(super) enum Response {
    Standard(u64, String, Result<Option<ResultSet>>),
    Sidebar(Box<SidebarResult>),
    Dm(String, Result<Option<(String, i64)>>),
    Sent(String, i64, Result<Option<(String, i64)>>),
    Lists(Result<Vec<(String, Vec<String>)>>),
    Marked(Vec<String>, Result<Vec<(String, Vec<String>)>>),
}
#[derive(Default)]
pub struct Book {
    pub(super) progress: Progress,
    sidebar: SidebarChecks,
    last_event: Option<(bool, String)>,
    no_dm: bool,
    dm_empty: bool,
    list_empty: bool,
    front: bool,
    last_tail: Option<(String, i64)>,
    refresh: Option<Instant>,
    share: bool,
    dm: Gate,
    mentions: Gate,
    pub(super) edges: HashMap<String, (String, i64)>,
    counts: HashMap<String, (usize, Option<String>)>,
    fetched: HashSet<String>,
    sent: HashSet<String>,
    opened: String,
    viewed: Option<(String, i64)>,
    reported: Option<(String, i64)>,
    pub(super) thread: Option<(String, i64)>,
    visibility: [HashMap<String, Instant>; 2],
}
#[derive(PartialEq, Eq, Debug)]
pub enum Mark {
    Peer(Evidence),
    Sent,
    Read,
    Readers(usize),
}
fn valid(id: &str) -> bool {
    id.len() == 26 && id.bytes().all(|b| b.is_ascii_alphanumeric())
}
fn peer<'a>(c: &'a Chat, ch: &str) -> Option<&'a str> {
    c.channels
        .iter()
        .find(|v| v.id == ch)?
        .peer(&c.me.id)
        .filter(|p| valid(p) && *p != c.me.id)
}
fn regular(p: &Post) -> bool {
    valid(&p.id)
        && p.create_at > 0
        && p.delete_at == 0
        && p.kind.is_empty()
        && p.props["from_webhook"] != true
        && p.props["from_webhook"] != "true"
}
fn mentioned(p: &Post, me: Option<&User>) -> bool {
    let raw = &p.props["mentions"];
    let parsed = raw
        .as_str()
        .and_then(|v| serde_json::from_str::<Vec<String>>(v).ok());
    if parsed.is_some_and(|ids| ids.iter().any(|id| me.is_none_or(|m| m.id == *id)))
        || raw.as_array().is_some_and(|ids| {
            ids.iter()
                .any(|id| id.as_str().is_some_and(|id| me.is_none_or(|m| id == m.id)))
        })
    {
        return true;
    }
    p.message.split('@').skip(1).any(|s| {
        let name = s
            .split(|c: char| !c.is_ascii_alphanumeric() && !"._-".contains(c))
            .next()
            .unwrap_or("")
            .trim_end_matches('.');
        !name.is_empty()
            && me.is_none_or(|m| {
                name.eq_ignore_ascii_case(&m.username)
                    || ["channel", "all", "here"]
                        .iter()
                        .any(|a| name.eq_ignore_ascii_case(a))
            })
    })
}
impl Book {
    pub(super) fn opened(&mut self) {
        self.progress.leave();
        self.front = false;
        self.last_tail = None;
        self.refresh = None;
        self.opened.clear();
        self.fetched.clear();
        self.viewed = None;
        self.thread = None;
        self.visibility = Default::default();
    }
    pub(super) fn viewed(&mut self, ch: &str, at: i64) {
        self.viewed = Some((ch.into(), at))
    }
    pub(super) fn boundary(&mut self, c: &Chat, ch: &str, who: &str, at: i64) {
        if at < 0 || peer(c, ch) != Some(who) {
            return;
        }
        self.dm.support = Support::Yes;
        self.dm.retry = None;
        self.dm_empty = at == 0;
        self.no_dm = false;
        let edge = self
            .edges
            .entry(ch.into())
            .or_insert_with(|| (who.into(), 0));
        if edge.0 == who {
            edge.1 = edge.1.max(at)
        }
    }
    pub(super) fn event(&mut self, c: &Chat, ch: &str, who: &str, at: i64) {
        if at < 0 || peer(c, ch) != Some(who) {
            return;
        }
        self.boundary(c, ch, who, at);
        self.last_event = Some((false, jiff::Zoned::now().strftime("%H:%M:%S").to_string()));
    }
    pub(super) fn changed(&mut self, c: &Chat, ch: &str, id: &str) {
        if c.feed.posts.iter().chain(&c.results).any(|p| {
            p.id == id
                && p.channel_id == ch
                && p.user_id == c.me.id
                && regular(p)
                && mentioned(p, None)
        }) {
            self.mentions.retry = None;
            self.last_event = Some((true, jiff::Zoned::now().strftime("%H:%M:%S").to_string()));
            self.fetched.remove(id);
        }
    }
    pub fn mark(&self, c: &Chat, p: &Post) -> Mark {
        if p.user_id != c.me.id || !regular(p) {
            return Mark::Sent;
        }
        self.evidence(p,peer(c, &p.channel_id))
    }
    // Read the same server evidence as the bubble. No network activity or
    // repeated scan of all channels when rendering the sidebar.
    pub fn preview_mark(&self, c:&Chat, ch:&Channel, p:&Post)->Option<Mark> {
        if c.me.id.is_empty() || p.user_id!=c.me.id || ch.id!=p.channel_id
            || !regular(p) || c.drafts.has(&ch.id) || c.deleted_tail(ch).is_some()
            || c.removals.contains(&p.id) || !p.sidebar_post(!c.peer_dialog(ch)) {
            return None;
        }
        let who=ch.peer(&c.me.id).filter(|id|valid(id)&&*id!=c.me.id);
        Some(self.evidence(p,who))
    }
    fn evidence(&self,p:&Post,who:Option<&str>)->Mark {
        if who.is_some_and(|w| confirmed(p, w)) {
            return Mark::Peer(Evidence::Acknowledged);
        }
        if let Some((n, reader)) = self.counts.get(&p.id)
            && *n > 0
            && who.is_none_or(|w| reader.as_deref() == Some(w))
            && mentioned(p, None)
        {
            return Mark::Readers(*n);
        }
        if p.root_id.is_empty()
            && let Some(who) = who
        {
            if self
                .edges
                .get(&p.channel_id)
                .is_some_and(|(reader, at)| *at >= p.create_at && reader == who)
            {
                return Mark::Read;
            }
            if let Some(d) = self.progress.cache.get(&p.channel_id)
                && d.tracker.same_peer(who)
                && let Some(e @ (Evidence::ChatMarked | Evidence::ChatViewed)) =
                    d.tracker.evidence(&message(p), &[])
            {
                return Mark::Peer(e);
            }
        }
        Mark::Sent
    }
}

impl Controller {
    pub fn checking_receipts(&self) -> bool {
        self.running("receipt-read") || self.running("receipt-dm") || self.running("receipt-peer")
    }
    pub fn check_receipts(&mut self) {
        if self.paused || self.checking_receipts() {
            return;
        }
        let Some(api) = self.api.clone() else { return };
        self.progress_tick(true, true);
        let c = &self.chat;
        let channel = std::iter::once(c.current.as_str())
            .chain(c.channels.iter().map(|ch| ch.id.as_str()))
            .find(|id| peer(c, id).is_some_and(|p| c.users.get(p).is_none_or(|u| !u.is_bot)))
            .map(str::to_string);
        self.receipts.no_dm = channel.is_none();
        if let Some(ch) = channel {
            let a = api.clone();
            self.run("receipt-dm", async move {
                let result = a.dm_receipt(&ch, false).await;
                Ok(Reply::Receipts(Response::Dm(ch, result)))
            });
        }
        let ids = self
            .chat
            .feed
            .posts
            .iter()
            .rev()
            .chain(self.chat.results.iter())
            .filter(|p| p.user_id == self.chat.me.id && regular(p) && mentioned(p, None))
            .take(50)
            .map(|p| p.id.clone())
            .collect::<Vec<_>>();
        self.run("receipt-read", async move {
            Ok(Reply::Receipts(Response::Lists(
                api.mention_receipts(&ids, false).await,
            )))
        });
    }
    pub fn receipt_support(&self, en: bool) -> String {
        let b = &self.receipts;
        let t = |ru, eng| if en { eng } else { ru };
        let dm = t("Плагин ЛС", "DM plugin");
        let native = b.progress.cache.get(&self.chat.current).map_or(
            t(
                "откройте ЛС с отправленным сообщением",
                "open a DM with a sent post",
            ),
            |v| {
                if v.unavailable && matches!(v.gate.support, Support::Yes) {
                    t("нет доступных данных", "no data returned")
                } else {
                    v.gate.text(en)
                }
            },
        );
        let ack = if self
            .chat
            .feed
            .posts
            .iter()
            .any(|p| b.mark(&self.chat, p) == Mark::Peer(Evidence::Acknowledged))
        {
            t("получено", "received")
        } else {
            t("нет явных подтверждений", "no explicit acknowledgements")
        };
        let source = self
            .chat
            .feed
            .posts
            .iter()
            .rev()
            .map(|p| b.mark(&self.chat, p))
            .find(|m| *m != Mark::Sent)
            .map_or(t("пока нет", "none yet"), |m| match m {
                Mark::Peer(e) => e.source(!en),
                Mark::Readers(_) => t("плагин упоминаний", "mention plugin"),
                _ => dm,
            });
        let mentions = t("Упоминания", "Mentions");
        let suffix = |g: &Gate, empty| {
            if matches!(g.support, Support::Yes) && empty {
                t(" · отметок пока нет", " · no markers yet")
            } else {
                ""
            }
        };
        let stat = if b.no_dm {
            t(
                "нужен диалог один на один",
                "requires a direct conversation",
            )
        } else {
            b.dm.text(en)
        };
        let event = b
            .last_event
            .as_ref()
            .map(|(is_mention, time)| {
                format!("{} · {time}", if *is_mention { mentions } else { dm })
            })
            .unwrap_or_else(|| t("пока нет", "none yet").to_string());
        format!(
            "API · {native}\nACK · {ack}\n{} · {source}\n{dm} · {stat}{}\n{mentions} · {}{}\n{} · {event}",
            t("Галочки", "Checks"),
            suffix(&b.dm, b.dm_empty && !b.no_dm),
            b.mentions.text(en),
            suffix(&b.mentions, b.list_empty),
            t("Последнее событие", "Last event")
        )
    }
    pub fn set_receipt_sharing(&mut self, on: bool) {
        if self.receipts.share != on {
            self.cancel_reports();
            self.receipts.share = on;
            if on {
                self.chat.reading.last = None;
                self.receipts.viewed = None
            }
        }
    }
    // A temporary disconnect must not roll back a later authenticated boundary.
    pub(super) fn refresh_connection(&mut self) {
        let mut progress = std::mem::take(&mut self.receipts.progress);
        progress.leave();
        let edges = std::mem::take(&mut self.receipts.edges);
        let counts = std::mem::take(&mut self.receipts.counts);
        let seen = std::mem::take(&mut self.chat.extra.seen);
        let thread_notices = std::mem::take(&mut self.chat.extra.thread_notices);
        let held = std::mem::take(&mut self.chat.extra.snippets);
        let crt = self.chat.extra.crt;
        self.invalidate();
        self.chat.extra.crt = crt;
        self.chat.extra.seen = seen;
        self.chat.extra.thread_notices = thread_notices;
        self.chat.preview.held = held;
        self.receipts.progress = progress;
        self.receipts.edges = edges;
        self.receipts.counts = counts;
    }
    pub(super) fn reset_receipts(&mut self) {
        for key in [
            "receipt-peer",
            "receipt-sidebar",
            "receipt-dm",
            "receipt-read",
            "receipt-seen",
            "receipt-mark",
        ] {
            self.cancel(key)
        }
        self.receipts = Book {
            share: self.receipts.share,
            ..Default::default()
        };
    }
    pub(super) fn cancel_reports(&mut self) {
        self.cancel("receipt-seen");
        self.cancel("receipt-mark");
        for map in &mut self.receipts.visibility {
            map.clear()
        }
    }
    pub(super) fn received_receipts(&mut self, r: Response) {
        let b = &mut self.receipts;
        match r {
            Response::Sidebar(data) => self.apply_sidebar(*data),
            Response::Standard(epoch, ch, r) => {
                if epoch != self.serial_session || self.chat.current != ch {
                    return;
                }
                let Some(d) = b.progress.cache.get_mut(&ch) else {
                    return;
                };
                if !peer(&self.chat, &ch).is_some_and(|p| d.tracker.same_peer(p)) {
                    b.progress.cache.remove(&ch);
                    return;
                }
                if matches!(
                    r,
                    Err(Error::Forbidden | Error::Unauthorized | Error::Expired | Error::Missing)
                ) {
                    d.tracker.clear();
                    b.progress.journal.remove(&ch);
                    if self.saved_ok && !self.isolated {
                        self.history_writer.schedule(
                            self.slot,
                            &self.chat.dm_scope,
                            &b.progress.journal,
                        );
                    }
                }
                match d.gate.update(r) {
                    Some(Some(v)) => {
                        d.unavailable = !v.fields_available;
                        d.tracker.apply(v);
                        if !d.unavailable {
                            let me = &self.chat.me.id;
                            let roots = self
                                .chat
                                .feed
                                .posts
                                .iter()
                                .filter(|p| {
                                    p.user_id == *me
                                        && p.channel_id == ch
                                        && p.root_id.is_empty()
                                        && regular(p)
                                })
                                .map(|p| (p.id.clone(), p.create_at));
                            let dirty = b.progress.journal.refresh(&mut d.tracker, roots);
                            if dirty && self.saved_ok && !self.isolated {
                                self.history_writer.schedule(
                                    self.slot,
                                    &self.chat.dm_scope,
                                    &b.progress.journal,
                                );
                            }
                        }
                    }
                    Some(None) => {
                        d.tracker.leave();
                        d.unavailable = true
                    }
                    None => d.tracker.leave(),
                }
            }
            Response::Dm(ch, r) => match b.dm.update(r) {
                Some(Some((id, at))) if peer(&self.chat, &ch) == Some(id.as_str()) => {
                    b.boundary(&self.chat, &ch, &id, at);
                    b.dm_empty = at == 0
                        || self
                            .chat
                            .feed
                            .posts
                            .iter()
                            .rev()
                            .find(|p| {
                                p.channel_id == ch
                                    && p.user_id == self.chat.me.id
                                    && p.root_id.is_empty()
                                    && regular(p)
                            })
                            .is_some_and(|p| p.create_at > at);
                }
                Some(Some(_)) => {
                    b.dm.update::<()>(Err(Error::Protocol));
                    b.opened.clear();
                }
                Some(None) => {
                    b.dm_empty = true;
                }
                None => {
                    b.opened.clear();
                }
            },
            Response::Sent(ch, at, r) => {
                if b.dm.update(r).is_some() {
                    b.reported = Some((ch, at))
                }
            }
            Response::Lists(r) => {
                if r.is_err() {
                    b.fetched.clear();
                }
                if let Some(list) = b.mentions.update(r) {
                    b.list_empty = !list
                        .iter()
                        .any(|(_, v)| v.iter().any(|id| *id != self.chat.me.id));
                    for (id, readers) in list {
                        let others: std::collections::HashSet<_> = readers
                            .into_iter()
                            .filter(|v| valid(v) && *v != self.chat.me.id)
                            .collect();
                        let n = others.len();
                        if n > 0 {
                            if b.counts.len() >= 4096 {
                                b.counts.clear()
                            }
                            let count = b.counts.entry(id).or_default();
                            if n > count.0 {
                                *count = (
                                    n,
                                    if n == 1 {
                                        others.into_iter().next()
                                    } else {
                                        None
                                    },
                                );
                            }
                        }
                    }
                }
            }
            Response::Marked(ids, r) => {
                if b.mentions.update(r).is_some() {
                    if b.sent.len() >= 4096 {
                        b.sent.clear()
                    }
                    b.sent.extend(ids)
                }
            }
        }
    }
    /// Invoked only for rows intersecting the actual native viewport.
    pub fn visible_posts(&mut self, thread: bool, indices: &[usize], focused: bool, bottom: bool, rendered_tail:Option<usize>) {
        let Some(api) = self.api.clone() else { return };
        let now = Instant::now();
        let c = &self.chat;
        let posts = if thread { &c.results } else { &c.feed.posts };
        let Some(first) = indices.first().and_then(|i| posts.get(*i)) else {
            self.receipts.visibility[thread as usize].clear();
            if !thread
                && focused
                && bottom
                && (posts.is_empty() || (rendered_tail.is_none()&&posts.iter().all(Post::system_notice)))
                && c.extra.viewer.is_none()
                && !c.lookup.active
                && matches!(c.panel, Panel::Closed | Panel::Thread(_))
                && c.desk.page == Shelf::Chat
                && c.active().is_some_and(|ch| c.unread_summary(ch).0 > 0)
            {
                self.mark_read(true);
            }
            return;
        };
        let ch = first.channel_id.clone();
        // The main channel can be parked or showing search context while the
        // independently focused replies viewport is at its real tail.
        let current = ch == c.current && (thread || !c.parked_chat && !c.extra.context && !c.guard_read);
        let active = focused
            && c.ws_error.is_none()
            && self.foreground
            && current
            && !self.paused
            && (thread || !c.loading)
            && c.extra.viewer.is_none()
            && !c.lookup.active
            && matches!(c.panel, Panel::Closed | Panel::Thread(_))
            && (c.desk.page == Shelf::Chat || thread && c.desk.page==Shelf::Discussion);
        let dm_idle = !self.running("receipt-dm");
        let lists_idle = !self.running("receipt-read");
        let panel_ready = !self.running("panel") && (!thread || !self.running("tracked"));
        let mark_idle = !self.running("receipt-mark");
        let seen_idle = !self.running("receipt-seen");
        let b = &mut self.receipts;
        let dm = peer(c, &ch).is_some();
        // A sender may receive no socket event if the peer used a different client.
        // Query on reactivation and once after a new outgoing post, never per frame.
        if !thread {
            if dm && active && !b.front {
                b.opened.clear();
            }
            b.front = active;
            if dm
                && let Some(last) = posts
                    .iter()
                    .rev()
                    .find(|p| p.user_id == c.me.id && p.root_id.is_empty() && regular(p))
            {
                if let Some((id, tail)) = &b.last_tail
                    && *id == ch
                    && *tail < last.create_at
                {
                    b.refresh = Some(now + Duration::from_secs(3));
                }
                if b.last_tail
                    .as_ref()
                    .is_none_or(|(id, t)| *id != ch || *t < last.create_at)
                {
                    b.last_tail = Some((ch.clone(), last.create_at));
                }
            }
        }
        if dm
            && active
            && let Some(t) = b.refresh
        {
            if t <= now {
                b.opened.clear();
                b.refresh = None;
            } else {
                self.ctx.request_repaint_after(t - now);
            }
        }
        let get_dm = dm && dm_idle && b.dm.ready() && b.opened != ch;
        let mut read = Vec::new();
        let mut mark = Vec::new();
        let mut ready = false;
        let visibility = &mut b.visibility[thread as usize];
        visibility.retain(|id, _| {
            active
                && indices
                    .iter()
                    .any(|i| posts.get(*i).is_some_and(|p| p.id == *id))
        });
        for p in indices
            .iter()
            .filter_map(|i| posts.get(*i))
            .filter(|p| p.channel_id == ch)
        {
            if regular(p)
                && p.user_id == c.me.id
                && lists_idle
                && b.mentions.ready()
                && read.len() < 50
                && !b.fetched.contains(&p.id)
                && mentioned(p, None)
            {
                read.push(p.id.clone());
                b.fetched.insert(p.id.clone());
            }
            if !active {
                continue;
            }
            let start = visibility.entry(p.id.clone()).or_insert(now);
            if start.elapsed() < Duration::from_millis(380) {
                self.ctx.request_repaint_after(
                    Duration::from_millis(400) - start.elapsed().min(Duration::from_millis(400)),
                );
                continue;
            }
            // The last raw post may be a filtered join/leave notice. A visible
            // bubble still needs the normal dwell time and a real bottom.
            if bottom && rendered_tail.and_then(|i|posts.get(i)).is_some_and(|last|last.id==p.id) {
                ready = true
            }
            if b.share
                && mark_idle
                && mark.len() < 50
                && b.mentions.ready()
                && regular(p)
                && p.user_id != c.me.id
                && !b.sent.contains(&p.id)
                && mentioned(p, Some(&c.me))
            {
                mark.push(p.id.clone());
            }
        }
        let tail = posts.last().map_or(0, |p| p.create_at);
        let send = ready
            && dm
            && !thread
            && seen_idle
            && b.share
            && b.dm.ready()
            && b.viewed
                .as_ref()
                .is_some_and(|(key, t)| *key == ch && *t >= tail)
            && !b
                .reported
                .as_ref()
                .is_some_and(|(key, t)| *key == ch && *t >= tail);
        // Opening a conversation does not show messages below its viewport.
        let view = active && !thread && ready;
        let read_thread = if thread
            && !c.thread_ui.after && !c.thread_ui.opening && panel_ready && c.navigator.pending.is_none()
            && ready
            && c.extra.crt
            && let Panel::Thread(id) = &c.panel
            && !c.thread_ui.fetching_tail && !c.thread_ui.failed && !c.thread_ui.check.blocked()
            && posts.last().is_some_and(|p| p.root_id == *id && p.channel_id == ch)
            && c.extra.read_backoff.get(id).is_none_or(|t| *t <= now)
            && c.extra.topic(id).map_or_else(
                || posts.iter().any(|p| p.id==*id && p.is_following==Some(true)),
                |t| t.last_viewed_at <= tail && (t.unread_replies>0 || t.unread_mentions>0 || t.last_reply_at<tail)
            )
            && b.thread
                .as_ref()
                .is_none_or(|(last, at)| last != id || *at < tail)
        {
            b.thread = Some((id.clone(), tail));
            Some(id.clone())
        } else {
            None
        };
        if get_dm {
            b.opened.clone_from(&ch);
        }
        if !thread {
            self.progress_tick(active, false);
        }
        if get_dm {
            let a = api.clone();
            let channel = ch.clone();
            self.run("receipt-dm", async move {
                let r = a.dm_receipt(&channel, false).await;
                Ok(Reply::Receipts(Response::Dm(channel, r)))
            });
        }
        if !read.is_empty() {
            let a = api.clone();
            self.run("receipt-read", async move {
                Ok(Reply::Receipts(Response::Lists(
                    a.mention_receipts(&read, false).await,
                )))
            });
        }
        if view {
            self.mark_read(ready)
        }
        if let Some(id) = read_thread {
            self.read_discussion(id, tail, false);
        }
        if send {
            let a = api.clone();
            self.run("receipt-seen", async move {
                let r = a.dm_receipt(&ch, true).await;
                Ok(Reply::Receipts(Response::Sent(ch, tail, r)))
            });
        }
        if !mark.is_empty() {
            self.run("receipt-mark", async move {
                let r = api.mention_receipts(&mark, true).await;
                Ok(Reply::Receipts(Response::Marked(mark, r)))
            });
        }
    }
}

#[cfg(test)]
mod contract {
    use super::*;

    fn ident(n: char) -> String {
        n.to_string().repeat(26)
    }
    fn setup() -> Controller {
        let mut s = Controller::new(Default::default(), false);
        s.chat.me.id = ident('a');
        let mut ch = Channel {
            id: ident('c'),
            kind: "D".into(),
            ..Default::default()
        };
        ch.name = format!("{}__{}", s.chat.me.id, ident('b'));
        s.chat.current = ch.id.clone();
        s.chat.channels.push(ch);
        s
    }
    fn post(id: char, at: i64) -> Post {
        Post {
            id: ident(id),
            channel_id: ident('c'),
            user_id: ident('a'),
            create_at: at,
            ..Default::default()
        }
    }
    #[test]
    fn beta25_visible_read_queue_and_mention_boundary() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut s = setup();
        s.isolated = true;
        s.foreground = true;
        s.chat.team = ident('t');
        s.chat.extra.crt = true;
        s.chat.extra.context = true;
        s.chat.desk.page = Shelf::Discussion;
        s.api = Some(Api::new(&format!("http://{}", listener.local_addr().unwrap())).unwrap());
        for (root, reply, at) in [('r', 'p', 100), ('s', 'q', 200)] {
            let mut p = post(reply, at);
            p.root_id = ident(root);
            p.user_id = ident('b');
            p.message = "@test".into();
            s.chat.results = vec![post(root, 1), p];
            s.chat.panel = Panel::Thread(ident(root));
            s.receipts.visibility[1].insert(ident(reply), Instant::now() - Duration::from_secs(2));
            if root == 'r' {
                s.visible_posts(true, &[1], true, true, Some(1));
                assert!(
                    !s.running("readthread"),
                    "mere preview is not a subscription"
                );
            }
            s.chat.extra.older_unread.push(
                serde_json::from_value(serde_json::json!({
                    "id":ident(root),"last_reply_at":at,"unread_replies":0,"unread_mentions":1
                }))
                .unwrap(),
            );
            s.chat.extra.unread_threads += 1;
            s.visible_posts(true, &[1], true, false, Some(1));
            if root == 'r' {
                assert!(!s.running("readthread"));
            }
            s.visible_posts(true, &[1], true, true, Some(1));
            assert!(s.running("readthread"));
        }
        let start = Instant::now();
        let mut paths = Vec::new();
        while s.running("readthread") {
            assert!(start.elapsed() < Duration::from_secs(5));
            if let Ok((mut stream, _)) = listener.accept() {
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(2)))
                    .unwrap();
                let mut buf = [0; 4096];
                let len = stream.read(&mut buf).unwrap();
                let req = String::from_utf8_lossy(&buf[..len]);
                let first = req.lines().next().unwrap();
                assert!(!first.contains("following"));
                if first.starts_with("PUT ") {
                    paths.push(first.split_whitespace().nth(1).unwrap().to_string());
                }
                write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}").unwrap();
            }
            if let Ok((key, _, reply)) = s.rx.try_recv() {
                if key == "readthread" {
                    s.jobs.remove(key);
                    s.apply(reply.unwrap());
                }
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        assert_eq!(
            paths,
            [
                format!(
                    "/api/v4/users/me/teams/{}/threads/{}/read/101",
                    ident('t'),
                    ident('r')
                ),
                format!(
                    "/api/v4/users/me/teams/{}/threads/{}/read/201",
                    ident('t'),
                    ident('s')
                )
            ]
        );
        assert_eq!(s.chat.extra.unread_threads, 0);
        assert_eq!(s.chat.extra.unread_topics().count(), 0);
    }
    #[test]
    fn beta25_unconfirmed_sidebar_only_after_ten_seconds() {
        let mut s = setup();
        s.isolated = true;
        s.foreground = true;
        s.chat.online = true;
        s.api = Some(Api::new("http://127.0.0.1:1").unwrap());
        let ch = s.chat.current.clone();
        s.chat.members.insert(
            ch.clone(),
            Membership {
                channel_id: ch.clone(),
                ..Default::default()
            },
        );
        let p = post('p', 100);
        s.remember_preview(&p);
        s.chat.current = ident('x');
        for elapsed in [9, 11] {
            s.receipts.sidebar.next = None;
            s.receipts.sidebar.checked.insert(
                ch.clone(),
                (p.id.clone(), Instant::now() - Duration::from_secs(elapsed)),
            );
            s.sidebar_receipts(&[]);
            assert!(!s.running("receipt-sidebar"));
            s.sidebar_receipts(&[0]);
            assert_eq!(s.running("receipt-sidebar"), elapsed >= 10);
        }
    }
    #[test]
    fn live23_incoming_while_view_pending(){
        use std::{io::{Read,Write},net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let mut s=setup();
        s.isolated=true;
        s.foreground=true;
        let id=s.chat.current.clone();
        s.chat.members.insert(id.clone(),Membership{channel_id:id.clone(),..Default::default()});
        s.chat.reading.loaded=true;
        let incoming=|n,t|{
            let mut p=post(n,t);
            p.user_id=ident('b');p.message="hi".into();
            Event::Post(Box::new(p),true)
        };
        s.live_event(incoming('p',100));
        s.api=Some(Api::new(&format!("http://{}",listener.local_addr().unwrap())).unwrap());
        for left in [1,0] {
            s.mark_read(true);
            assert!(s.running("view"));
            // Inject the second event only once the first request reaches the mock server.
            let start=Instant::now();
            let mut calls=0;
            loop {
                assert!(start.elapsed()<Duration::from_secs(5));
                if let Ok((mut stream,_))=listener.accept(){
                    stream.set_nonblocking(false).unwrap();
                    stream
                        .set_read_timeout(Some(Duration::from_secs(2)))
                        .unwrap();
                    let mut buf = [0; 4096];
                    let len = stream.read(&mut buf).unwrap();
                    let req = String::from_utf8_lossy(&buf[..len]);
                    assert!(
                        req.starts_with("POST /api/v4/channels/members/me/view "),
                        "{req}"
                    );
                    let mut raw = buf[..len].to_vec();
                    let view = loop {
                        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n")
                            && let Ok(v) =
                                serde_json::from_slice::<serde_json::Value>(&raw[pos + 4..])
                        {
                            break v;
                        }
                        let n = stream.read(&mut buf).unwrap();
                        assert!(n > 0 && raw.len() < 16384);
                        raw.extend_from_slice(&buf[..n]);
                    };
                    assert_eq!(view["collapsed_threads_supported"], true);
                    assert_eq!(view["channel_id"], id);
                    if left == 1 {
                        // Isolate ancillary profile and receipt lookups from the /view fixture.
                        let api=s.api.take();
                        s.live_event(incoming('q',200));
                        s.api=api;
                    }
                    let body=serde_json::json!({"status":"OK","last_viewed_at_times":{(id.clone()):300}}).to_string();
                    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                    calls+=1;
                }
                if let Ok((key,_,reply))=s.rx.try_recv(){
                    assert_eq!(key,"view");
                    s.jobs.remove(key);s.apply(reply.unwrap());break;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            assert_eq!(calls,1);
            assert_eq!(s.chat.unread_count(&s.chat.channels[0]),left);
        }
        s.mark_read(true);assert!(!s.running("view"));
    }
    #[test]
    fn live23_filtered_tail_and_focus(){
 let mut s=setup();
 s.api=Some(Api::new("http://127.0.0.1:1").unwrap());
 let id=s.chat.current.clone();
 s.chat.members.insert(id.clone(),Membership{channel_id:id.clone(),..Default::default()});
 s.chat.channels[0].total_msg_count=2;s.chat.channels[0].last_post_at=200;
 s.chat.reading.loaded=true;
 let mut p=post('p',100);p.user_id=ident('b');p.message="hi".into();
 let mut sys=post('s',200);sys.kind="system_join_channel".into();
 s.chat.feed.page(vec![p.clone(),sys]);
 s.foreground=true;
 s.visible_posts(false,&[0],true,true,Some(0));assert!(!s.running("view"));
 s.receipts.visibility[0].insert(p.id.clone(),Instant::now()-Duration::from_secs(1));
 s.visible_posts(false,&[0],true,false,Some(0));assert!(!s.running("view"));
 s.visible_posts(false,&[0],true,true,Some(1));assert!(!s.running("view"));
 s.visible_posts(false,&[0],true,true,Some(0));assert!(s.running("view"));
 }
 #[test]
 fn events22_visible_preview_refresh_is_read_only(){
        use std::{net::TcpListener,io::{Read,Write}};
        for plugin in [false,true] {
            let listener=TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let mut s=setup();
            s.chat.online=true;
            s.api=Some(Api::new(&format!("http://{}",listener.local_addr().unwrap())).unwrap());
            let ch=s.chat.channels[0].clone();
            s.chat.members.insert(ch.id.clone(),Membership{channel_id:ch.id.clone(),..Default::default()});
            let p=post('p',100);
            s.remember_preview(&p);
            s.chat.current=ident('x');
            s.foreground=false;s.sidebar_receipts(&[0]);
            assert!(!s.running("receipt-sidebar"));
            s.foreground=true;s.sidebar_receipts(&[]);
            assert!(!s.running("receipt-sidebar"));
            s.sidebar_receipts(&[0,0]);s.sidebar_receipts(&[0]);
            assert!(s.running("receipt-sidebar"));
            let start=Instant::now();
            let mut calls=0;
            loop{
                assert!(start.elapsed()<Duration::from_secs(5));
                if let Ok((mut stream,_))=listener.accept(){
                    stream.set_nonblocking(false).unwrap();
                    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                    let mut buf=[0;4096];let len=stream.read(&mut buf).unwrap();
                    let req=String::from_utf8_lossy(&buf[..len]);
                    assert!(req.starts_with("GET "));
                    let path=req.split_whitespace().nth(1).unwrap();
                    let (status,json)=if path.ends_with(&format!("/seen/{}",ch.id)){
                        if plugin{("200 OK",serde_json::json!({"reader_id":ident('b'),"last_viewed_at":100}))}
                        else{("404 Not Found",serde_json::json!({}))}
                    }else if path.ends_with(&format!("/channels/{}",ch.id)){
                        ("200 OK",serde_json::json!({"type":"D","id":ch.id,"name":ch.name,"last_post_at":100}))
                    }else{
                        assert!(path.ends_with(&format!("/channels/{}/members/{}",ch.id,ident('b'))));
                        ("200 OK",serde_json::json!({"user_id":ident('b'),"channel_id":ch.id,"last_viewed_at":100}))
                    };
                    let body=json.to_string();
                    write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                    calls+=1;
                }
                if let Ok((key,_,reply))=s.rx.try_recv(){
                    assert_eq!(key,"receipt-sidebar");
                    s.jobs.remove(key);s.apply(reply.unwrap());break;
                }
                std::thread::sleep(Duration::from_millis(4));
            }
            assert_eq!(calls,if plugin{1}else{3});
            assert_eq!(s.chat.current,ident('x'));
            assert_eq!(s.receipts.preview_mark(&s.chat,&ch,&p),Some(if plugin{Mark::Read}else{Mark::Peer(Evidence::ChatViewed)}));
            s.receipts.sidebar.next=None;
            s.sidebar_receipts(&[0]);assert!(!s.running("receipt-sidebar"));
            let next=post('q',200);
            s.remember_preview(&next);
            s.apply_sidebar(SidebarResult{epoch:s.serial_session,channel:ch.id.clone(),post:p.id,plugin:Some(Ok(Some((ident('b'),201)))),standard:None});
            s.apply_sidebar(SidebarResult{epoch:s.serial_session+1,channel:ch.id.clone(),post:next.id.clone(),plugin:Some(Ok(Some((ident('b'),201)))),standard:None});
            assert_eq!(s.receipts.preview_mark(&s.chat,&ch,&next),Some(Mark::Sent));
            s.api=None;
        }
    }
    #[test]
    fn sidebar22_receipts_follow_the_actual_preview(){
        let mut s=setup();
        let ch=s.chat.channels[0].clone();
        let p=post('p',100);
        let last=|s:&Controller|s.chat.preview_post(&ch).and_then(|p|s.receipts.preview_mark(&s.chat,&ch,p));
        s.remember_preview(&p);
        assert_eq!(last(&s),Some(Mark::Sent));
        s.chat.current=ident('x');
        let mut cache=Timeline::default();
        cache.upsert(p.clone());
        s.chat.extra.cache.insert(ch.id.clone(),cache);
        let ack=Ack{user_id:ident('b'),channel_id:ch.id.clone(),post_id:p.id.clone(),acknowledged_at:101};
        s.live_event(Event::Acknowledgement(ack.clone(),true));
        assert_eq!(last(&s),Some(Mark::Peer(Evidence::Acknowledged)));
        s.chat.extra.cache.clear();
        assert_eq!(last(&s),Some(Mark::Peer(Evidence::Acknowledged)));
        s.live_event(Event::Acknowledgement(ack,false));
        assert_eq!(last(&s),Some(Mark::Sent));
        s.live_event(Event::Boundary(ch.id.clone(),ident('b'),100));
        assert_eq!(last(&s),Some(Mark::Read));
        *s.chat.drafts.text(&ch.id)="draft".into();
        assert_eq!(last(&s),None);
        s.chat.drafts.clear(&ch.id);
        s.remember_preview(&post('q',200));
        assert_eq!(last(&s),Some(Mark::Sent));
        let mut incoming=post('r',300);
        incoming.user_id=ident('b');
        s.remember_preview(&incoming);
        assert_eq!(last(&s),None);
        let mut deleted=post('s',400);deleted.delete_at=500;
        assert_eq!(s.receipts.preview_mark(&s.chat,&ch,&deleted),None);
        let mut reply=post('t',90);reply.root_id=ident('p');
        assert_eq!(s.receipts.preview_mark(&s.chat,&ch,&reply),Some(Mark::Sent));
        for kind in ["G","O","P"] {
            let mut channel=ch.clone();channel.kind=kind.into();
            assert_eq!(s.receipts.preview_mark(&s.chat,&channel,&p),Some(Mark::Sent));
            assert_eq!(s.receipts.preview_mark(&s.chat,&channel,&reply),None);
        }
    }
    #[test]
    fn receipt_live_ack_is_scoped_and_can_be_withdrawn() {
        let mut s = setup();
        let mut p = post('p', 100);
        p.root_id = ident('r');
        let a = Ack {
            user_id: ident('b'),
            post_id: p.id.clone(),
            channel_id: p.channel_id.clone(),
            acknowledged_at: 101,
        };
        s.chat.feed.upsert(p);
        let check = |v: &Controller| v.receipts.mark(&v.chat, &v.chat.feed.posts[0]);
        s.live_event(Event::Acknowledgement(
            Ack {
                user_id: ident('x'),
                ..a.clone()
            },
            true,
        ));
        assert_eq!(check(&s), Mark::Sent);
        s.live_event(Event::Acknowledgement(a.clone(), true));
        assert_eq!(check(&s), Mark::Peer(Evidence::Acknowledged));
        s.live_event(Event::Acknowledgement(a, false));
        assert_eq!(check(&s), Mark::Sent);
    }
    #[test]
    fn peer_boundary_is_scoped_monotone_and_never_used_for_replies() {
        let mut s = setup();
        let other = setup();
        let mut a = post('p', 100);
        let b = post('q', 200);
        let boundary = |s: &mut Controller, who: char, at| {
            s.live_event(Event::Boundary(ident('c'), ident(who), at))
        };
        boundary(&mut s, 'x', 500);
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Sent);
        boundary(&mut s, 'b', 100);
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Read);
        assert_eq!(s.receipts.mark(&s.chat, &b), Mark::Sent);
        boundary(&mut s, 'b', 240);
        boundary(&mut s, 'b', 30);
        assert_eq!(s.receipts.mark(&s.chat, &b), Mark::Read);
        assert_eq!(other.receipts.mark(&other.chat, &b), Mark::Sent);
        a.root_id = ident('r');
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Sent);
        s.chat.channels[0].kind = "G".into();
        assert_eq!(s.receipts.mark(&s.chat, &b), Mark::Sent);
        s.stop();
        assert!(s.receipts.edges.is_empty());
    }
    #[test]
    fn receipt_reconnect_monotone_then_revoke() {
        let mut s = setup();
        let ch = ident('c');
        let who = ident('b');
        let p = post('p', 100);
        s.live_event(Event::Boundary(ch.clone(), who.clone(), 150));
        s.live_event(Event::Offline(Error::Network, 1));
        s.live_event(Event::Online);
        let mut dm = Channel {
            id: ch.clone(),
            kind: "D".into(),
            ..Default::default()
        };
        dm.name = format!("{}__{}", s.chat.me.id, who);
        s.chat.channels.push(dm);
        s.live_event(Event::Boundary(ch, who, 30));
        assert_eq!(s.receipts.mark(&s.chat, &p), Mark::Read);
        s.live_event(Event::Revoked);
        assert!(s.receipts.edges.is_empty());
    }
    #[test]
    fn receipt_hidden_thread_and_permission_backoff() {
        let mut s = setup();
        s.api = Some(Api::new("https://chat.example.org").unwrap());
        s.receipts.share = true;
        s.receipts.opened = s.chat.current.clone();
        let mut p = post('p', 100);
        p.user_id = ident('b');
        p.message = "@here".into();
        p.root_id = ident('r');
        s.chat.results.push(p);
        s.chat.panel = Panel::Thread(ident('r'));
        s.receipts.visibility[1].insert(ident('p'), Instant::now() - Duration::from_secs(5));
        s.visible_posts(true, &[0], false, true,Some(0));
        assert!(!s.running("receipt-mark") && s.receipts.visibility[1].is_empty());
        for e in [
            Error::Forbidden,
            Error::Missing,
            Error::Network,
            Error::Server(501),
            Error::Rate(200),
        ] {
            let mut gate = Gate::default();
            assert_eq!(gate.update::<()>(Err(e)), None);
            assert!(!gate.ready());
        }
        s.api = None;
    }
    #[test]
    fn direct_mention_requires_the_actual_peer() {
        let mut s = setup();
        let mut a = post('p', 10);
        a.message = "@test".into();
        s.received_receipts(Response::Lists(Ok(vec![(a.id.clone(), vec![ident('z')])])));
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Sent);
    }
    #[test]
    fn exact_list_counts_confirmed_other_users_only() {
        let mut s = setup();
        let mut a = post('p', 10);
        a.message = "@here test".into();
        a.root_id = ident('r');
        s.received_receipts(Response::Lists(Ok(vec![(
            a.id.clone(),
            vec![ident('b'), ident('a')],
        )])));
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Readers(1));
        assert_eq!(s.receipts.mark(&s.chat, &post('q', 5)), Mark::Sent);
        s.received_receipts(Response::Lists(Ok(vec![])));
        assert_eq!(s.receipts.mark(&s.chat, &a), Mark::Readers(1));
        for err in [
            Error::Missing,
            Error::Forbidden,
            Error::Network,
            Error::Rate(2),
        ] {
            s.received_receipts(Response::Dm(ident('c'), Err(err)));
            assert!(!s.receipts.dm.ready());
        }
    }
}
