//! Session-owned AD state. No iteration over the directory and no work driven by painting rows.
use super::{Chat, Panel};
use eframe::egui::Context;
use matterflow::{directory::*, model::User};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, mpsc},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[path = "ad_queue.rs"]
pub mod queue;
static GATE: std::sync::Mutex<()> = std::sync::Mutex::new(());
const TTL: u64 = 86400;
fn part(id: &str) -> usize {
    id.bytes()
        .fold(0usize, |v, b| v.wrapping_mul(131).wrapping_add(b as usize))
        % PARTS
}
#[derive(Default, Serialize, Deserialize)]
struct Stored {
    domain: String,
    last: u64,
    rows: HashMap<String, Entry>,
}
#[derive(Default, Serialize, Deserialize, Clone)]
struct Manual {
    mm: String,
    alias: String,
    binding: String,
}
fn persist<T: Serialize>(
    path: &std::path::Path,
    cfg: &Settings,
    key: &str,
    value: &T,
) -> Option<()> {
    let data = sealed(
        cfg.slot,
        &cfg.scope,
        key,
        &serde_json::to_vec(value).ok()?,
        true,
    )?;
    let tmp = path.with_extension("tmp");
    std::fs::create_dir_all(path.parent()?).ok()?;
    if data.len() as u64 > PART_BYTES {
        return None;
    }
    if std::fs::write(&tmp, data)
        .and_then(|_| std::fs::rename(&tmp, path))
        .is_err()
    {
        let _ = std::fs::remove_file(tmp);
        return None;
    }
    Some(())
}
fn read<T: serde::de::DeserializeOwned>(
    p: &std::path::Path,
    cfg: &Settings,
    key: &str,
) -> Option<T> {
    use std::io::Read;
    let f = std::fs::File::open(p).ok()?;
    if f.metadata().ok()?.len() > PART_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    f.take(PART_BYTES + 1).read_to_end(&mut bytes).ok()?;
    let raw = sealed(cfg.slot, &cfg.scope, key, &bytes, false)?;
    serde_json::from_slice(&raw).ok()
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn fresh(at: u64, t: u64, age: u64) -> bool {
    at > 0 && t >= at && t - at < age
}
fn permitted(c: &Chat) -> bool {
    let v = &c.extra.cfg;
    !v.is_null()
        && v["LockTeammateNameDisplay"] != true
        && v["LockTeammateNameDisplay"] != "true"
        && v["ShowFullName"] != false
        && v["ShowFullName"] != "false"
}
pub fn private_hits(c: &Chat, q: &str) -> Vec<User> {
    if q.trim().is_empty() {
        return Vec::new();
    }
    let lower = q.to_lowercase();
    let mut hits = c
        .users
        .values()
        .filter(|u| u.contactable() && u.id != c.me.id && u.matches_local(&lower))
        .take(100)
        .cloned()
        .collect::<Vec<_>>();
    hits.sort_by_cached_key(|u| u.title());
    hits
}
#[derive(Default, Serialize, Deserialize, Clone)]
pub struct Entry {
    pub at: u64,
    pub mm: String,
    pub person: Option<Person>,
    pub alias: String,
    pub binding: String,
    #[serde(skip)]
    pub detail: bool,
    #[serde(skip)]
    pub stale: bool,
}
#[derive(Default)]
pub struct Directory {
    cfg: Settings,
    serial: u64,
    pub domain: String,
    pub own: Option<Person>,
    pub last: u64,
    pub rows: HashMap<String, Entry>,
    pub draft: (String, String, String),
    pub fail: u8,
    pub storage_error: bool,
    changed: u64,
    sizes: [u64; 32],
    sizes_hi: [u64; 32],
    legacy: bool,
    pub blocked: bool,
    queue: VecDeque<String>,
    next: Option<Instant>,
    refresh: Option<Instant>,
    job: Option<(String, String, bool, mpsc::Receiver<Answer>)>,
    pub check: bool,
    dirty: bool,
    profile: String,
    thread: String,
    users: usize,
    pub notice: bool,
    token: Option<String>,
    loaded: bool,
    loading:Option<mpsc::Receiver<Box<Directory>>>,
    manual_dirty: bool,
    manual_error: bool,
    manual: HashMap<String, Manual>,
    pub work: queue::Work,
}
impl Directory {
    pub fn active(&self) -> bool {
        self.cfg.enabled && !self.blocked
    }
    fn bytes(&mut self,n:usize,b:u64){if n<32{self.sizes[n]=b}else{self.sizes_hi[n-32]=b}}
    pub fn space(&self) -> u64 {
        self.sizes.iter().chain(&self.sizes_hi).sum()
    }
    pub fn busy(&self) -> bool {
        self.job.is_some() || self.check
    }
    pub fn want(&mut self, uid: &str) {
        if self.cfg.hide_names && self.profile != uid {return}
        if !self.active()
            || uid.is_empty()
            || self.queue.len() >= 12
            || self.queue.iter().any(|id| id == uid)
            || self.job.as_ref().is_some_and(|j| j.0 == uid)
        {
            return;
        }
        self.notice = false;
        self.queue.push_back(uid.to_owned())
    }
    pub fn edit(&mut self, u: &User, alias: String, binding: String) {
        if !self.active() || u.is_bot || (!binding.is_empty() && !human_login(&binding)) {
            return;
        }
        let e = self.rows.entry(u.id.clone()).or_default();
        if e.binding != binding || e.mm != u.username {
            *e = Entry {
                binding,
                mm: u.username.clone(),
                ..Default::default()
            };
            self.job = None;
            self.work = Default::default();
        }
        e.alias = alias
            .chars()
            .filter(|c| {
                !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
            })
            .take(80)
            .collect();
        if e.alias.is_empty() && e.binding.is_empty() {
            self.manual.remove(&u.id);
        } else {
            self.manual.insert(
                u.id.clone(),
                Manual {
                    alias: e.alias.clone(),
                    binding: e.binding.clone(),
                    mm: u.username.clone(),
                },
            );
        }
        self.changed |= 1 << part(&u.id);
        self.manual_dirty = true;
        self.dirty = true;
        self.want(&u.id);
    }
    pub(super) fn attach(&self, u: &mut User) {
        u.local = None;
        if !self.active() || u.is_bot || u.delete_at != 0 {
            return;
        }
        if let Some(e) = self.rows.get(&u.id).filter(|e| e.mm == u.username) {
            if e.person.is_some() || !e.alias.is_empty() || self.cfg.source == 3 {
                let fallback = Person {
                    login: u.username.clone(),
                    ..Default::default()
                };
                u.local = Some(Arc::new(
                    e.person
                        .as_ref()
                        .unwrap_or(&fallback)
                        .identity(&self.cfg, u, &e.alias),
                ))
            }
        }
    }
    pub fn decorate(&self, list: &mut [User]) {
        if self.active() {
            for u in list {
                self.attach(u)
            }
        }
    }
    fn apply(&mut self, c: &mut Chat) {
        for u in c
            .users
            .values_mut()
            .chain([&mut c.me])
            .chain(&mut c.found)
            .chain(&mut c.lookup.people)
        {
            self.attach(u)
        }
        self.users = c.users.len()
    }
    #[cfg(test)]
    fn snapshot(&self, t: u64) -> HashMap<String, Entry> {
        let mut disk = self.rows.clone();
        disk.retain(|_, v| fresh(v.at, t, self.cfg.age()));
        for e in disk.values_mut() {
            e.alias.clear();
            e.binding.clear();
            if let Some(p) = e.person.as_mut() {
                p.fields.clear();
                p.supervisor.clear()
            }
        }
        disk
    }
    fn keys(&self) -> Option<(String, String)> {
        if self.domain.is_empty() {
            return None;
        }
        let domain = realm(&self.domain);
        if !self.cfg.realm.is_empty() && domain != self.cfg.realm {
            return None;
        }
        let sid = self.token.as_ref()?;
        Some((
            format!("cache-v2/{domain}/{sid}"),
            format!("manual-v1/{domain}/{sid}"),
        ))
    }
    pub fn count(&self) -> usize {
        self.rows.values().filter(|v| v.person.is_some()).count()
    }
    fn save(&mut self) {
        let Some((cache, manual)) = self.keys() else {
            if self.manual_dirty || self.cfg.disk && !self.domain.is_empty() {
                self.storage_error = true
            }
            return;
        };
        if self.manual_dirty {
            self.manual_error = manual_path(&self.cfg, &realm(&self.domain))
                .and_then(|p| persist(&p, &self.cfg, &manual, &(&self.domain, &self.manual)))
                .is_none();
            self.manual_dirty = self.manual_error;
        }
        if self.changed!=0 || self.manual_error{self.storage_error=self.manual_error;}
        if !self.cfg.disk || self.manual_error {
            return;
        }
        let t = now();
        let mask = self.changed;
        if mask == 0 {
            return;
        }
        let mut buckets: Vec<_> = (0..PARTS).map(|_| HashMap::new()).collect();
        for (id, e) in &self.rows {
            let n = part(id);
            if mask & (1 << n) == 0 || e.person.is_none() || !fresh(e.at, t, self.cfg.age()) {
                continue;
            }
            let mut item = e.clone();
            item.alias.clear();
            item.binding.clear();
            if let Some(p) = &mut item.person {
                p.fields.clear();
                p.supervisor.clear()
            }
            buckets[n].insert(id.clone(), item);
        }
        for (n, rows) in buckets.into_iter().enumerate() {
            if mask & (1 << n) == 0 {
                continue;
            }
            let Some(p) = part_path(self.cfg.slot, n) else {
                self.storage_error = true;
                continue;
            };
            let ok = if rows.is_empty() {
                std::fs::remove_file(&p).is_ok() || matches!(p.try_exists(), Ok(false))
            } else {
                persist(
                    &p,
                    &self.cfg,
                    &format!("{cache}/part/{n}"),
                    &Stored {
                        domain: self.domain.clone(),
                        last: self.last,
                        rows,
                    },
                )
                .is_some()
            };
            if ok {
                self.bytes(n, p.metadata().map_or(0, |m| m.len()));
                self.changed &= !(1 << n);
            } else {
                self.storage_error = true
            }
        }
        if self.legacy
            && self.changed == 0
            && let Some(file) = path(self.cfg.slot)
        {
            self.legacy = std::fs::remove_file(file).is_err();
            self.storage_error |= self.legacy;
        }
    }
    fn sync_manual(&mut self) {
        for (uid, m) in &self.manual {
            let e = self.rows.entry(uid.clone()).or_insert_with(|| Entry {
                mm: m.mm.clone(),
                ..Default::default()
            });
            if e.mm == m.mm {
                e.alias = m.alias.clone();
                e.binding = m.binding.clone()
            }
        }
    }
    fn offline(&mut self) {
        if self.cfg.realm.is_empty() {
            return;
        }
        let Some(sid) = self.token.clone() else {
            return;
        };
        if self.cfg.disk
            && let Some(data) = path(self.cfg.slot).and_then(|path| {
                read::<Stored>(
                    &path,
                    &self.cfg,
                    &format!("cache-v2/{}/{sid}", self.cfg.realm),
                )
            })
            && realm(&data.domain) == self.cfg.realm
        {
            self.legacy = true;
            self.changed = u64::MAX;
            self.domain = data.domain;
            self.rows = data.rows;
            self.last = data.last;
            self.rows.retain(|_, e| fresh(e.at, now(), self.cfg.age()));
        }
        if self.cfg.disk {
            let key = format!("cache-v2/{}/{sid}", self.cfg.realm);
            let mut bytes = 0;
            let t = now();
            for n in 0..PARTS {
                let Some(p) = part_path(self.cfg.slot, n) else {
                    continue;
                };
                let Ok(meta) = p.metadata() else { continue };
                let len = meta.len();
                if len > PART_BYTES || bytes + len > 128 * 1024 * 1024 {
                    self.storage_error = true;
                    continue;
                }
                bytes += len;
                let Some(data) = read::<Stored>(&p, &self.cfg, &format!("{key}/part/{n}")) else {
                    self.storage_error = true;
                    continue;
                };
                if realm(&data.domain) != self.cfg.realm {
                    continue;
                }
                self.bytes(n, len);
                self.domain = data.domain;
                self.last = self.last.max(data.last);
                for (id, e) in data.rows {
                    if part(&id) == n && fresh(e.at, t, self.cfg.age()) {
                        self.rows.insert(id, e);
                    } else {
                        self.changed |= 1 << n;
                    }
                }
            }
        }
        if let Some((domain, manual)) = manual_path(&self.cfg, &self.cfg.realm).and_then(|p| {
            read::<(String, HashMap<String, Manual>)>(
                &p,
                &self.cfg,
                &format!("manual-v1/{}/{sid}", self.cfg.realm),
            )
        }) && realm(&domain) == self.cfg.realm
        {
            self.manual = manual;
            self.domain = domain;
            self.sync_manual();
        }
    }
    fn restore(&mut self) {
        // Migrate the first beta only after online domain confirmation.
        if self.cfg.disk
            && let Some(rows) = path(self.cfg.slot)
                .and_then(|p| read::<HashMap<String, Entry>>(&p, &self.cfg, &self.domain))
        {
            for (id, v) in rows {
                if !v.alias.is_empty() || !v.binding.is_empty() {
                    self.manual.entry(id.clone()).or_insert_with(|| Manual {
                        mm: v.mm.clone(),
                        alias: v.alias.clone(),
                        binding: v.binding.clone(),
                    });
                    self.manual_dirty = true
                }
                if fresh(v.at, now(), TTL) {
                    self.rows.entry(id).or_insert(v);
                }
            }
            self.sync_manual()
        }
    }
    pub fn erase(&mut self) {
        self.loading=None;self.loaded=true;
        self.job = None;
        self.check = false;
        self.queue.clear();
        self.rows.clear();
        self.sync_manual();
        self.work = Default::default();
        self.draft = Default::default();
        self.own = None;
        self.last = 0;
        self.fail = 0;
        self.dirty = true;
        self.notice = true;
        self.changed = 0;
        self.legacy = false;
        self.sizes = [0; 32];
        self.sizes_hi = [0; 32];
        self.storage_error = !clear(self.cfg.slot);
    }
    pub fn refresh(&mut self, c: &Chat) {
        self.job = None;
        self.work = Default::default();
        self.check = true;
        for e in self.rows.values_mut() {
            e.detail = false;
            e.stale = true;
        }
        if let Some(id) = c.active().and_then(|ch| ch.peer(&c.me.id)) {
            self.want(id)
        }
        if let Panel::Profile(id) = &c.panel {
            self.want(id)
        }
    }
    fn finish(&mut self, id: String, mm: String, r: Answer, t: u64) {
        match r {
            Ok((domain, person))
                if !domain.is_empty() && (self.domain.is_empty() || domain == self.domain) =>
            {
                if self.domain.is_empty() {
                    self.domain = domain;
                    self.restore()
                }
                self.notice = false;
                self.fail = 0;
                self.last = self.last.max(t);
                if id.is_empty() {
                    self.own = person;
                    self.check = false
                } else {
                    if self.rows.get(&id).is_some_and(|e| e.mm == mm && e.at > t) {
                        return;
                    }
                    self.changed |= 1 << part(&id);
                    let e = self.rows.entry(id).or_default();
                    if e.mm != mm {
                        *e = Entry {
                            mm,
                            ..Default::default()
                        }
                    }
                    e.detail = person.is_none()
                        || self.cfg.preferences == Options::default()
                        || person.as_ref().is_some_and(|p| !p.fields.is_empty());
                    e.person = person;
                    e.stale = false;
                    e.at = t;
                }
                self.dirty = true
            }
            _ => {
                self.fail = self.fail.saturating_add(1);
                self.next = Some(
                    Instant::now()
                        + Duration::from_secs(match self.fail {
                            1 => 60,
                            2 => 300,
                            _ => 900,
                        }),
                );
                if id.is_empty() {
                    self.check = true
                } else {
                    if self.queue.len() >= 12 {
                        self.queue.pop_back();
                    }
                    self.queue.push_front(id)
                }
            }
        }
    }
    fn request(&mut self, c: &Chat, t: u64) -> Option<(String, String, Query)> {
        let mut q = Query {
            realm: self.cfg.realm.clone(),
            domain: self.domain.clone(),
            alternate: self.cfg.source == 2,
            ..Default::default()
        };
        self.queue.retain(|id| {
            c.users
                .get(id)
                .is_some_and(|u| !u.is_bot && u.delete_at == 0 && human_login(&u.username))
        });
        if self.check || self.domain.is_empty() && !self.queue.is_empty() {
            q.own = true;
            return Some((String::new(), String::new(), q));
        }
        while let Some(id) = self.queue.pop_front() {
            let Some(u) = c.users.get(&id) else { continue };
            if u.is_bot || u.delete_at != 0 || !human_login(&u.username) {
                continue;
            }
            let e = self.rows.get(&id).filter(|e| e.mm == u.username);
            if e.is_some_and(|r| {
                !r.stale
                    && fresh(r.at, t, if r.person.is_none() { 900 } else { 14400 })
                    && (r.detail || !matches!(&c.panel,Panel::Profile(k) if k==&id))
            }) {
                continue;
            }
            if matches!(&c.panel,Panel::Profile(k) if k==&id) {
                q.options = self.cfg.preferences.clone()
            }
            if let Some(r) = e.filter(|e| !e.binding.is_empty()) {
                q.login = r.binding.clone()
            } else {
                q.login = u.username.clone();
                if self.cfg.by_mail {
                    q.mail = u.email.clone()
                }
            }
            return Some((id, u.username.clone(), q));
        }
        None
    }
}
pub fn tick(s: &mut super::Controller, cfg: &Settings, ctx: &Context, enabled: bool) {
    let d = &mut s.ad;
    let c = &mut s.chat;
    let linked = enabled
        && cfg.enabled
        && s.api.is_some()
        && cfg.slot == s.slot
        && !cfg.scope.is_empty()
        && cfg.scope == c.dm_scope
        && !s.paused;
    c.view
        .enable(linked && !cfg.hide_names && permitted(c) && !d.work.paused);
    if !linked || d.serial != s.serial_session || cfg.scope != d.cfg.scope {
        if d.cfg.enabled {
            *d = Directory::default();
            d.apply(c)
        }
        if !linked {
            return;
        }
    }
    let blocked = !permitted(c);
    if d.cfg != *cfg || d.blocked != blocked {
        let invalidate = d.cfg.preferences != cfg.preferences
            || d.cfg.by_mail != cfg.by_mail
            || d.cfg.source != cfg.source && cfg.source == 2;
        if d.cfg.disk && (!cfg.disk || d.cfg.by_mail != cfg.by_mail) {
            d.storage_error = !clear(s.slot)
        }
        if invalidate || d.cfg.search != cfg.search || d.cfg.slow != cfg.slow {
            d.work = Default::default()
        }
        if invalidate {
            for e in d.rows.values_mut() {
                e.detail = false;
                if let Some(person) = e.person.as_mut() {
                    for (field, allowed) in FIELDS.into_iter().zip(cfg.preferences.flags()) {
                        if !allowed {
                            person.fields.remove(field);
                        }
                    }
                    if !cfg.preferences.manager {
                        person.supervisor.clear()
                    }
                }
                e.stale = true;
                if d.cfg.by_mail != cfg.by_mail {
                    e.person = None;
                    e.at = 0
                }
            }
            d.own = None;
            d.job = None
        }
        d.loading=None;
        if d.loaded&&(d.cfg.disk != cfg.disk || cfg.age() < d.cfg.age() || d.cfg.by_mail != cfg.by_mail) {
            d.changed = u64::MAX;
            if !cfg.disk {
                d.sizes = [0; 32];
                d.sizes_hi = [0; 32];
            }
        }
        if cfg.age() < d.cfg.age() {
            d.rows.retain(|_, e| fresh(e.at, now(), cfg.age()));
            d.sync_manual()
        }
        d.cfg = cfg.clone();
        d.serial = s.serial_session;
        d.blocked = blocked;
        d.dirty = true;
        if blocked {
            d.work = Default::default();
            d.loaded = false;
            d.manual.clear();
            d.domain.clear();
            d.job = None;
            d.queue.clear();
            d.own = None;
            d.rows.clear();
            d.apply(c);
            return;
        }
        if invalidate && !d.domain.is_empty() {
            d.refresh(c)
        }
    }
    if blocked {
        return;
    }
    if !d.loaded {
        if !s.isolated && !cfg!(test) {
            if let Some(rx)=&d.loading{
                match rx.try_recv(){
                    Ok(old)=>{
                        let old=*old;
                        d.domain=old.domain;d.token=old.token;d.last=old.last;
                        d.changed|=old.changed;d.legacy=old.legacy;
                        d.sizes=old.sizes;d.sizes_hi=old.sizes_hi;
                        d.storage_error|=old.storage_error;
                        d.rows=old.rows;
                        for(k,v)in old.manual{d.manual.entry(k).or_insert(v);}
                        d.sync_manual();
                    }
                    Err(mpsc::TryRecvError::Disconnected)=>d.storage_error=true,
                    Err(mpsc::TryRecvError::Empty)=>return,
                }
                d.loading=None;
            }else{
                let (tx,rx)=mpsc::channel();
                d.loading=Some(rx);
                let cfg=cfg.clone();let ctx=ctx.clone();
                s.rt.spawn_blocking(move||{
                    let mut restore=Box::new(Directory{cfg,token:token_key(),..Default::default()});
                    restore.offline();
                    let _=tx.send(restore);
                    ctx.request_repaint();
                });
                return
            }
        }
        d.loaded = true;
        d.dirty = true;
    }
    let t = now();
    if let Panel::Profile(id) = &c.panel {
        if d.profile != *id && c.users.contains_key(id) {
            d.profile = id.clone();
            d.want(id)
        }
    } else {
        d.profile.clear()
    }
    if let Panel::Thread(id) = &c.panel {
        if d.thread != *id
            && let Some(p) = c.feed.posts.iter().find(|p| &p.id == id)
        {
            d.thread = id.clone();
            d.want(&p.user_id)
        }
    } else {
        d.thread.clear()
    }
    if let Some((_, _, _, rx)) = &d.job {
        let r = match rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
            _ => None,
        };
        if let Some(r) = r {
            let (id, mm, detail, _) = d.job.take().unwrap();
            if id.is_empty() || c.users.get(&id).is_some_and(|u| u.username == mm) {
                let is_contact = !id.is_empty() && r.is_ok();
                d.finish(id.clone(), mm, r, t);
                if is_contact {
                    if detail && let Some(e) = d.rows.get_mut(&id) {
                        e.detail = true
                    } else if !detail && id == d.profile {
                        d.want(&id)
                    }
                }
            }
        }
    }
    if d.refresh
        .is_none_or(|a| a.elapsed() >= Duration::from_secs(60))
    {
        d.refresh = Some(Instant::now());
        let n = d.rows.len();
        d.rows.retain(|id,e|{
            let keep=fresh(e.at,t,cfg.age())||e.at==0;
            if !keep{d.changed|=1<<part(id);}
            keep
        });
        if n != d.rows.len() {
            d.dirty = true;
            d.sync_manual()
        }
        if d.rows.len() != n {
            d.dirty = true
        }
        if !d.notice
            && !d.profile.is_empty()
            && d.rows
                .get(&d.profile)
                .is_some_and(|e| !fresh(e.at, t, 14400))
        {
            let p = d.profile.clone();
            d.want(&p)
        }
    }
    d.poll(c, ctx, t);
    if let Some(api) = s.api.as_ref() {
        d.verify_users(c, api, &s.rt, ctx);
    }
    if d.dirty || d.users != c.users.len() {
        d.apply(c);
        if d.dirty {
            if !d.notice {
                d.save();
            }
            d.dirty = false
        }
    }
    if d.schedule(c, ctx, t, &s.rt, s.isolated) {
        return;
    }
    if d.job.is_some() || (!d.check && d.queue.is_empty()) {
        return;
    }
    if let Some(next) = d.next.filter(|n| *n > Instant::now()) {
        ctx.request_repaint_after(next.saturating_duration_since(Instant::now()));
        return;
    }
    if let Some((id, mm, q)) = d.request(c, t) {
        let (tx, rx) = mpsc::channel();
        let detail = matches!(&c.panel,Panel::Profile(k) if k==&id);
        d.job = Some((id, mm, detail, rx));
        d.next = Some(Instant::now() + Duration::from_secs(3));
        let ctx = ctx.clone();
        let isolated = s.isolated;
        s.rt.spawn_blocking(move || {
            let r = if let Ok(_lock) = GATE.try_lock() {
                if isolated || cfg!(test) {
                    Err(())
                } else {
                    resolve(q)
                }
            } else {
                Err(())
            };
            let _ = tx.send(r);
            ctx.request_repaint();
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn setup() -> (Directory, Chat) {
        let d = Directory {
            cfg: Settings {
                enabled: true,
                scope: "sample".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        let mut c = Chat::default();
        let u = User {
            id: "one".into(),
            username: "one".into(),
            first_name: "Ivan".into(),
            email: "one@example.invalid".into(),
            ..Default::default()
        };
        c.users.insert("one".into(), u);
        (d, c)
    }
    #[test]
    fn demand_cache_reconnect() {
        let (mut d, mut c) = setup();
        assert!(d.request(&c, 1).is_none());
        for _ in 0..50 {
            d.want("one")
        }
        assert_eq!(d.queue.len(), 1);
        assert!(d.request(&c, 1).unwrap().2.own);
        d.finish(
            String::new(),
            String::new(),
            Ok(("example.invalid".into(), None)),
            1,
        );
        let (id, login, q) = d.request(&c, 1).unwrap();
        assert_eq!(q.login, "one");
        assert!(q.mail.is_empty());
        d.finish(
            id,
            login,
            Ok((
                "example.invalid".into(),
                Some(Person {
                    russian: "Иванов Иван Олегович".into(),
                    ..Default::default()
                }),
            )),
            1,
        );
        d.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Иванов Иван");
        assert_eq!(private_hits(&c, "олег ива").len(), 1);
        d.want("one");
        assert!(d.request(&c, 500).is_none());
        d.want("one");
        let (id, mm, _) = d.request(&c, 15000).unwrap();
        d.finish(id, mm, Err(()), 15000);
        assert!(d.next.unwrap() > Instant::now());
        assert_eq!(d.fail, 1);
        d.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Иванов Иван");
        let (id, mm, _) = d.request(&c, 15100).unwrap();
        d.finish(id, mm, Ok(("example.invalid".into(), None)), 15100);
        assert_eq!(d.fail, 0);
        d.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Ivan");
        assert!(!fresh(1, 86401, TTL));
        assert!(!fresh(999, 100, TTL));
    }
    #[test]
    fn local_alias_binding_and_scopes() {
        let (mut d, mut c) = setup();
        d.domain = "example.invalid".into();
        d.cfg.by_mail = true;
        d.want("one");
        assert_eq!(d.request(&c, 1).unwrap().2.mail, "one@example.invalid");
        d.edit(&c.users["one"], "Контакт".into(), "another".into());
        d.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Контакт");
        assert_eq!(c.users["one"].username, "one");
        let q = d.request(&c, 1).unwrap().2;
        assert_eq!(q.login, "another");
        assert!(q.mail.is_empty());
        let mut other = Directory::default();
        other.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Ivan");
        d.edit(&c.users["one"], String::new(), String::new());
        d.apply(&mut c);
        assert_eq!(c.users["one"].title(), "Ivan");
        d.want("one");
        c.users.get_mut("one").unwrap().is_bot = true;
        assert!(d.request(&c, 1).is_none());
        c.extra.cfg = serde_json::json!({"ShowFullName":false});
        assert!(!permitted(&c));
    }
    #[test]
    fn selected_fields_only_in_profile_and_snapshot_expires() {
        let (mut d, mut c) = setup();
        d.domain = "example.invalid".into();
        d.cfg.preferences.phone = true;
        d.want("one");
        assert!(
            !d.request(&c, 1)
                .unwrap()
                .2
                .attrs()
                .contains(&"telephoneNumber")
        );
        c.panel = Panel::Profile("one".into());
        d.want("one");
        assert!(
            d.request(&c, 1)
                .unwrap()
                .2
                .attrs()
                .contains(&"telephoneNumber")
        );
        let mut p = Person {
            supervisor: "supervisor-private".into(),
            ..Default::default()
        };
        p.fields
            .insert("telephoneNumber".into(), "phone-private".into());
        d.finish(
            "one".into(),
            "one".into(),
            Ok(("example.invalid".into(), Some(p))),
            5,
        );
        let stored = serde_json::to_string(&d.snapshot(6)).unwrap();
        assert!(!stored.contains("private"));
        assert!(d.snapshot(5 + TTL).is_empty());
        assert!(
            d.rows["one"]
                .person
                .as_ref()
                .unwrap()
                .fields
                .contains_key("telephoneNumber")
        );
    }
    #[test]
    fn no_discovery_on_initialization() {
        let (mut d, c) = setup();
        for i in 0..5000 {
            assert!(d.request(&c, i).is_none())
        }
        for i in 0..30 {
            d.want(&format!("unknown{i}"))
        }
        assert_eq!(d.queue.len(), 12);
        d.domain = "example.invalid".into();
        assert!(d.request(&c, 50).is_none());
    }
}

#[cfg(test)]
mod scale_checks{
 use super::*;
 #[test]
 fn protected_cache_growth_expiry_and_legacy(){
    if std::env::var("FLOW_DISPOSABLE_AD_FIXTURE").as_deref()!=Ok("yes"){return}
    let slot=245;
    assert!(!path(slot).unwrap().exists()&&(0..PARTS).all(|n|!part_path(slot,n).unwrap().exists()));
    let cfg=Settings{enabled:true,slot,disk:true,days:0,realm:realm("lab.invalid"),scope:"scale-test".into(),..Default::default()};
    let make=||Directory{cfg:cfg.clone(),domain:"lab.invalid".into(),token:Some("sample".into()),..Default::default()};
    let mut d=make();
    let t=now();
    for (i,days) in [31,20,5].iter().enumerate(){
        let login=format!("worker{i}");
        d.finish(login.clone(),login.clone(),Ok((d.domain.clone(),Some(Person{login,display:"Alex Worker".into(),russian:"Орлов Алексей Сергеевич".into(),..Default::default()}))),t-days*TTL);
    }
    let old=path(slot).unwrap();
    persist(&old,&cfg,&d.keys().unwrap().0,&Stored{domain:d.domain.clone(),last:t,rows:d.rows.clone()}).unwrap();
    d=make();d.offline();assert_eq!(d.count(),2);assert!(!d.rows.contains_key("worker0"));assert_eq!(d.rows["worker1"].at,t-20*TTL);
    d.save();assert!(!old.exists());assert!(!d.storage_error);
    let mut last=2;
    for total in [5000,10000,20000]{
        for i in last+1..=total{
            let login=format!("worker{i}");
            d.finish(login.clone(),login.clone(),Ok((d.domain.clone(),Some(Person{login,display:"Alex Worker".into(),russian:"Орлов Алексей Сергеевич".into(),..Default::default()}))),t);
        }
        let start=Instant::now();
        d.save();assert!(!d.storage_error);
        let write=start.elapsed();
        let restart=Instant::now();
        d=make();d.offline();
        println!("cache {total} bytes={} write={write:?} reopen={:?}",d.space(),restart.elapsed());
        assert_eq!(d.count(),total);
        assert!(d.space()>0);
        let mut u=User{id:"worker1".into(),username:"worker1".into(),..Default::default()};
        d.attach(&mut u);assert!(u.local.is_some());
        assert_eq!(d.rows["worker1"].at,t-20*TTL);
        assert!(!fresh(d.rows["worker1"].at,t+10*TTL,cfg.age()));
        assert!(fresh(d.rows["worker2"].at,t+24*TTL,cfg.age()));
        assert!(!fresh(d.rows["worker2"].at,t+25*TTL,cfg.age()));
        last=total;
    }
    let file=part_path(slot,0).unwrap();
    let orig=std::fs::read(&file).unwrap();assert!(!String::from_utf8_lossy(&orig).contains("worker"));
    std::fs::write(&file,b"broken").unwrap();
    let mut partial=make();partial.offline();assert!(partial.storage_error && partial.count()>0 && partial.count()<20000);
    assert!(clear(slot));
 }
}
