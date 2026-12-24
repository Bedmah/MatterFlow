//! Queue of visible, already-known Mattermost identities. No directory enumeration.
use super::*;
use std::cell::{Cell, RefCell};
#[derive(Default)]
pub struct View {
    enabled: Cell<bool>,
    items: RefCell<Vec<(u8, String)>>,
    prev: RefCell<Vec<(u8, String)>>,
}
impl View {
    pub fn seen(&self, ctx: &Context, id: &str, rank: u8) {
        if !self.enabled.get() || id.is_empty() {
            return;
        }
        let mut items = self.items.borrow_mut();
        if let Some((r, _)) = items.iter_mut().find(|(_, key)| key == id) {
            *r = (*r).min(rank);
            return;
        }
        if items.len() >= 96 {
            return;
        }
        if !self.prev.borrow().iter().any(|(_, key)| key == id) {
            ctx.request_repaint_after(Duration::from_millis(45))
        }
        items.push((rank, id.into()))
    }
    fn take(&self) -> Vec<(u8, String)> {
        let mut items = self.items.take();
        items.sort_by_key(|e| e.0);
        self.prev.replace(items.clone());
        items
    }
    pub fn enable(&self, on: bool) {
        if !on && self.enabled.get() {
            self.items.take();
            self.prev.take();
        }
        self.enabled.set(on)
    }
}
#[derive(Default)]
pub struct Work {
    visible: Vec<(u8, String)>,
    stable: Option<Instant>,
    pub term: String,
    due: Option<Instant>,
    done: bool,
    pub matches: Option<Matches>,
    pub(super) running: Option<(String, Vec<(String, String)>, mpsc::Receiver<Matches>)>,
    pub paused: bool,
    pub hidden_search: bool,
    left: bool,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    cache: VecDeque<(String, Instant, Candidates)>,
    schema: Option<(Instant, bool)>,
    retry: Option<Instant>,
    slow_until: Option<Instant>,
    pub capped: bool,
    pub partial: bool,
    pub verifying: bool,
    verify: Option<(
        tokio::task::JoinHandle<()>,
        mpsc::Receiver<Option<Vec<User>>>,
    )>,
    checked: HashMap<String, (Instant, Option<User>)>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.stop();
    }
}
impl Work {
    fn stop(&mut self) {
        if let Some((task, _)) = self.verify.take() {
            task.abort()
        }
        self.verifying = false;
        self.partial = false;
        if let Some(cancel) = &self.cancel {
            cancel.store(true, std::sync::atomic::Ordering::Release)
        }
    }
    fn cached(&mut self, now: Instant) -> Option<Candidates> {
        self.cache.retain(|(_, expiry, _)| *expiry > now);
        if let Some((_, _, p)) = self.cache.iter().find(|(k, _, _)| *k == self.term) {
            return Some(p.clone());
        }
        // Only a longer single-word prefix with the same set of LDAP fields
        // is a subset. Never extrapolate from a capped or invalid response.
        let query = Select::User(self.term.clone());
        let (_, _, p) = self.cache.iter().rev().find(|(k, _, p)| {
            !p.limited
                && !self.term.contains([' ', '@'])
                && self.term.starts_with(k)
                && description_query(k) == description_query(&self.term)
                && latin(k).is_some() == latin(&self.term).is_some()
        })?;
        let mut narrowed = p.clone();
        narrowed.people.retain(|p| query.accept(p));
        Some(narrowed)
    }
    fn update(&mut self, visible: Vec<(u8, String)>, query: String, now: Instant) {
        if self.visible != visible {
            self.visible = visible;
            self.stable = Some(now + Duration::from_millis(240));
        }
        if self.term != query {
            self.stop();
            self.capped = false;
            self.term = query;
            self.matches = None;
            self.done = false;
            self.due = (!self.term.is_empty()).then_some(now + Duration::from_millis(850));
        }
    }
    pub fn result(&self, q: &str) -> Option<&Matches> {
        if search_key(q, true).as_deref() != Some(self.term.as_str()) {
            return None;
        }
        self.matches.as_ref()
    }
}
fn employee<'a>(c: &'a Chat, id: &str) -> Option<&'a User> {
    c.users
        .get(id)
        .or_else(|| c.lookup.people.iter().chain(&c.found).find(|u| u.id == id))
}
pub fn merge(list: &mut Vec<User>, more: Vec<User>) {
    for u in more {
        if let Some(item) = list.iter_mut().find(|v| {
            if !v.id.is_empty() && !u.id.is_empty() {
                v.id == u.id
            } else {
                !u.username.is_empty() && v.username.eq_ignore_ascii_case(&u.username)
            }
        }) {
            *item = u
        } else if list.len() < 150 {
            list.push(u)
        }
    }
}
impl Directory {
    pub fn close_search(&mut self) {
        self.work.stop();
        self.work.term.clear();
        self.work.matches = None;
        self.work.due = None;
    }
    pub fn searching(&self) -> bool {
        self.active() && self.cfg.search && !self.work.paused
    }
    pub fn search_key(&self, q: &str) -> Option<String> {
        search_key(q, self.cfg.by_mail)
    }
    pub fn cooling(&self) -> bool {
        self.fail > 0 && self.next.is_some_and(|n| n > Instant::now())
    }
    pub fn decorate_hits(&mut self, users: &mut [User], q: &str) {
        if let Some(Ok(found)) = self.work.result(q).cloned() {
            for u in users
                .iter()
                .filter(|u| !u.is_bot && u.delete_at == 0 && !u.id.is_empty())
            {
                if found.acquired!=0 && self.rows.get(&u.id).is_some_and(|e|e.mm==u.username && e.at>=found.acquired){continue}
                if let Some(mut p) = found
                    .people
                    .iter()
                    .find(|p| {
                        p.login.eq_ignore_ascii_case(&u.username)
                            && self.name(&u.id, &u.username).eq_ignore_ascii_case(&p.login)
                    })
                    .cloned()
                {
                    p.fields.clear();
                    self.finish(
                        u.id.clone(),
                        u.username.clone(),
                        Ok((self.domain.clone(), Some(p))),
                        if found.acquired > 0 {
                            found.acquired
                        } else {
                            now()
                        },
                    );
                }
            }
        }
        self.decorate(users)
    }
    pub(super) fn verify_users(
        &mut self,
        c: &mut Chat,
        api: &matterflow::api::Api,
        rt: &tokio::runtime::Runtime,
        ctx: &Context,
    ) {
        if !self.work.verifying {
            return;
        }
        let Some(Ok(hits)) = self.work.matches.as_ref() else {
            self.work.verifying = false;
            return;
        };
        let at = Instant::now();
        let logins: Vec<_> = hits
            .people
            .iter()
            .map(|p| p.login.to_ascii_lowercase())
            .filter(|k| valid_login(k))
            .take(10)
            .collect();
        if let Some((_, rx)) = &self.work.verify {
            match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => return,
                Ok(Some(users)) => {
                    if self.work.checked.len() + logins.len() > 256 {
                        self.work.checked.clear()
                    }
                    for name in &logins {
                        let mut candidates = users
                            .iter()
                            .filter(|u| u.username.eq_ignore_ascii_case(name));
                        let user = candidates
                            .next()
                            .filter(|u| {
                                candidates.next().is_none() && u.contactable() && u.id != c.me.id
                            })
                            .cloned();
                        self.work.checked.insert(name.clone(), (at, user));
                    }
                }
                _ => {
                    self.work.partial = true;
                    self.work.verifying = false;
                    self.work.verify = None;
                    return;
                }
            }
            self.work.verify = None;
        }
        let known = |n: &str| {
            c.users
                .values()
                .chain(&c.lookup.people)
                .chain(&c.found)
                .any(|u| u.username.eq_ignore_ascii_case(n))
        };
        self.work
            .checked
            .retain(|_, (when, _)| when.elapsed() < Duration::from_secs(300));
        let needed: Vec<_> = logins
            .iter()
            .filter(|k| !known(k) && !self.work.checked.contains_key(*k))
            .cloned()
            .collect();
        if !needed.is_empty() {
            let api = api.clone();
            let ctx = ctx.clone();
            let (tx, rx) = mpsc::channel();
            let task = rt.spawn(async move {
                let result = api.usernames(&needed).await.ok();
                let _ = tx.send(result);
                ctx.request_repaint()
            });
            self.work.verify = Some((task, rx));
            return;
        }
        let mut users = logins
            .iter()
            .filter(|name| !known(name))
            .filter_map(|k| self.work.checked.get(k)?.1.clone())
            .collect::<Vec<_>>();
        self.decorate_hits(&mut users, &self.work.term.clone());
        merge(
            if c.lookup.active {
                &mut c.lookup.people
            } else {
                &mut c.found
            },
            users,
        );
        self.work.verifying = false;
    }
    fn visible_batch(&self, c: &Chat, t: u64) -> Vec<(String, String)> {
        self.work
            .visible
            .iter()
            .filter_map(|(rank, id)| {
                if *rank > 1 && !self.queue.is_empty() {
                    return None;
                }
                let u = employee(c, id)?;
                if id == &c.me.id
                    || u.is_bot
                    || u.delete_at != 0
                    || !human_login(&u.username)
                    || self.queue.contains(id)
                {
                    return None;
                }
                let e = self.rows.get(id).filter(|v| v.mm == u.username);
                if e.is_some_and(|v| {
                    !v.stale && fresh(v.at, t, if v.person.is_none() { 900 } else { 14400 })
                }) {
                    return None;
                }
                Some((id.clone(), u.username.clone()))
            })
            .take(6)
            .collect()
    }
    fn name(&self, id: &str, login: &str) -> String {
        self.rows
            .get(id)
            .filter(|v| v.mm == login && !v.binding.is_empty())
            .map_or_else(|| login.into(), |v| v.binding.clone())
    }
    fn consume(
        &mut self,
        c: &mut Chat,
        term: &str,
        ids: Vec<(String, String)>,
        result: Matches,
        t: u64,
    ) {
        if !term.is_empty() {
            if term != self.work.term || !self.cfg.search {
                return;
            }
            if let Ok(ref matches) = result {
                self.work.retry = None;
                self.work.verifying = !matches.people.is_empty();
                self.work.partial |= description_query(term) && !matches.indexed && !matches.slow && matches.acquired != 0;
                let mut known = vec![];
                for p in &matches.people {
                    if let Some(u) = c
                        .users
                        .values()
                        .chain(&c.lookup.people)
                        .chain(&c.found)
                        .find(|u| {
                            u.contactable()
                                && u.id != c.me.id
                                && u.username.eq_ignore_ascii_case(&p.login)
                        })
                        && self.name(&u.id, &u.username).eq_ignore_ascii_case(&p.login)
                    {
                        let mut u = u.clone();
                        let mut p = p.clone();
                        p.fields.clear();
                        if matches.acquired==0 || !self.rows.get(&u.id).is_some_and(|e|e.mm==u.username&&e.at>=matches.acquired){
                        self.finish(
                            u.id.clone(),
                            u.username.clone(),
                            Ok((self.domain.clone(), Some(p))),
                            if matches.acquired > 0 {
                                matches.acquired
                            } else {
                                t
                            },
                        );
                        }
                        self.attach(&mut u);
                        known.push(u);
                    }
                }
                if c.lookup.active {
                    merge(&mut c.lookup.people, known)
                } else {
                    merge(&mut c.found, known)
                }
            }
            if result.is_err() {
                self.work.retry = Some(Instant::now() + Duration::from_secs(30));
            }
            self.work.matches = Some(result);
            self.work.done = true;
            return;
        }
        let Ok(matches) = result else {
            self.fail = self.fail.saturating_add(1);
            self.next = Some(
                Instant::now()
                    + Duration::from_secs(match self.fail {
                        1 => 60,
                        2 => 300,
                        _ => 900,
                    }),
            );
            return;
        };
        for (id, mm) in ids {
            if !self.work.visible.iter().any(|(_, v)| v == &id)
                || !employee(c, &id)
                    .is_some_and(|u| u.username == mm && u.delete_at == 0 && !u.is_bot)
            {
                continue;
            }
            let login = self.name(&id, &mm);
            let person = matches
                .people
                .iter()
                .find(|p| p.login.eq_ignore_ascii_case(&login))
                .cloned();
            if person.is_none()
                && self.cfg.by_mail
                && c.users.get(&id).is_some_and(|u| !u.email.is_empty())
            {
                self.want(&id);
                continue;
            }
            self.finish(id, mm, Ok((self.domain.clone(), person)), t)
        }
    }
    pub(super) fn poll(&mut self, c: &mut Chat, _ctx: &Context, t: u64) {
        let term = if !self.cfg.search || self.work.paused || self.work.hidden_search {
            ""
        } else if c.lookup.active {
            if c.lookup.scope.is_none() && matches!(c.lookup.kind, 0 | 2) {
                c.filter.trim()
            } else {
                ""
            }
        } else if matches!(c.panel, Panel::People | Panel::Search) {
            c.query.trim()
        } else {
            ""
        };
        let candidate = self.search_key(term).unwrap_or_default();
        let at = Instant::now();
        let changed = self.work.term != candidate || self.work.left != c.lookup.active;
        self.work.left = c.lookup.active;
        self.work.update(c.view.take(), candidate, at);
        if changed
            && !self.work.term.is_empty()
            && let Some(data) = self.work.cached(at)
        {
            self.consume(c, &self.work.term.clone(), vec![], Ok(data), t);
        }
        if self.work.matches.as_ref().is_some_and(Result::is_err)
            && self.work.retry.is_some_and(|r| r <= at)
        {
            self.work.done = false;
            self.work.matches = None;
        }
        if let Some((_, _, rx)) = &self.work.running {
            let result = match rx.try_recv() {
                Ok(r) => Some(r),
                Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
                _ => None,
            };
            if let Some(mut r) = result {
                let (term, ids, _) = self.work.running.take().unwrap();
                if !term.is_empty() {
                    let aborted = self
                        .work
                        .cancel
                        .take()
                        .is_some_and(|token| token.load(std::sync::atomic::Ordering::Acquire));
                    if aborted || term != self.work.term {
                        return;
                    }
                    if let Ok(ref mut hits) = r {
                        hits.acquired = t;
                        if let Some(index) = hits.schema && self.work.schema.is_none_or(|(stamp,_)|stamp.elapsed().as_secs()>=21600) {
                            self.work.schema = Some((at, index))
                        }
                        if hits.indexed {
                            self.work.slow_until = None;
                        }
                        if hits.slow {
                            self.work.slow_until = Some(at + Duration::from_secs(12))
                        }
                        self.work.cache.retain(|(k, _, _)| *k != term);
                        if self.work.cache.len() >= 24 {
                            self.work.cache.pop_front();
                        }
                        let ttl = if hits.people.is_empty() { 60 } else { 300 };
                        self.work.cache.push_back((
                            term.clone(),
                            at + Duration::from_secs(ttl),
                            hits.clone(),
                        ));
                    } else if search_wait(false)
                        .is_some()
                    {
                        self.work.capped = true;
                        return;
                    }
                }
                self.consume(c, &term, ids, r, t)
            }
        }
    }
    pub(super) fn schedule(
        &mut self,
        c: &Chat,
        ctx: &Context,
        t: u64,
        rt: &tokio::runtime::Runtime,
        isolated: bool,
    ) -> bool {
        if self.work.running.is_some() {
            return true;
        }
        if self.job.is_some() || self.check {
            return false;
        }
        if self.work.paused {
            return true;
        }
        let at = Instant::now();
        let mut pending = self.work.due.filter(|_| !self.work.done);
        if !self.work.term.is_empty()
            && let Some(next) = self.work.retry.filter(|r| *r > at)
        {
            ctx.request_repaint_after(next.saturating_duration_since(at));
            if pending.is_some() {
                self.work.matches = Some(Err(()));
                self.work.done = true;
            }
            pending = None;
        }
        // A local match does not establish that the directory has no other matches.
        if pending.is_some() {
            let wait = search_wait(false);
            self.work.capped = wait.is_some();
            let slow = self
                .work
                .slow_until
                .filter(|n| *n > at && description_query(&self.work.term));
            if let Some(wait) = wait.or_else(|| slow.map(|n| n - at)) {
                ctx.request_repaint_after(wait);
                pending = None;
            }
        }
        let target = pending.filter(|v| *v <= at).is_some();
        if let Some(deadline) = pending.filter(|v| *v > at) {
            ctx.request_repaint_after(deadline - at);
        }
        if !target
            && (self.work.visible.is_empty()
                || (!self.profile.is_empty() && self.queue.contains(&self.profile)))
        {
            return false;
        }
        if !target && let Some(wait) = self.work.stable.filter(|d| *d > at) {
            ctx.request_repaint_after(wait - at);
            return self.queue.is_empty();
        }
        let ids = if target || self.cfg.hide_names {
            Vec::new()
        } else {
            self.visible_batch(c, t)
        };
        if !target && ids.is_empty() {
            return false;
        }
        if let Some(next) = self.next.filter(|v| *v > at) {
            ctx.request_repaint_after(next.saturating_duration_since(at));
            return true;
        }
        if self.domain.is_empty() {
            self.check = true;
            return false;
        }
        let mut q = Query {
            realm: self.cfg.realm.clone(),
            domain: self.domain.clone(),
            alternate: self.cfg.source == 2,
            ..Default::default()
        };
        let term = if target {
            self.work.term.clone()
        } else {
            String::new()
        };
        let sel = if target {
            if GATE.try_lock().is_err() {
                ctx.request_repaint_after(Duration::from_millis(180));
                return true;
            }
            q.options.mail = self.cfg.by_mail;
            q.slow = self.cfg.slow;
            q.schema = self
                .work
                .schema
                .filter(|(when, _)| when.elapsed().as_secs() < 21600)
                .map(|(_, v)| v);
            if q.slow && q.schema != Some(true) && description_query(&term) {
                self.work.slow_until = Some(at + Duration::from_secs(12));
            }
            self.work.cancel = Some(Arc::new(std::sync::atomic::AtomicBool::new(false)));
            q.cancel = self.work.cancel.clone();
            Select::User(term.clone())
        } else {
            Select::Visible(ids.iter().map(|(i, m)| self.name(i, m)).collect())
        };
        let (tx, rx) = mpsc::channel();
        self.work.running = Some((term, ids, rx));
        self.next = Some(at + Duration::from_secs(3));
        let ctx = ctx.clone();
        rt.spawn_blocking(move || {
            let result = if let Ok(_lock) = GATE.try_lock() {
                if isolated || cfg!(test) {
                    Err(())
                } else {
                    query_directory(q, sel)
                }
            } else {
                Err(())
            };
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sample() -> Directory {
        Directory {
            cfg: Settings {
                enabled: true,
                search: true,
                scope: "isolated".into(),
                ..Default::default()
            },
            domain: "example.invalid".into(),
            ..Default::default()
        }
    }
    #[test]
    fn independent_directory_options(){
        for n in 0..16 {
            let mut d=sample();
            d.cfg.enabled=n&1!=0;d.cfg.hide_names=n&2==0;d.cfg.search=n&4!=0;d.cfg.slow=n&8!=0;
            let stored:Settings=serde_json::from_slice(&serde_json::to_vec(&d.cfg).unwrap()).unwrap();
            assert!(stored==d.cfg);
            assert_eq!(d.searching(),n&5==5);
            let mut chat=Chat::default();
            chat.lookup.active=true;chat.filter="орлов".into();
            if d.active(){d.poll(&mut chat,&Context::default(),1);}
            assert_eq!(d.work.due.is_some(),n&5==5);
        }
    }
    #[test]
    fn fast_edit_close_duplicate_accounts_and_recovery() {
        let mut d = sample();
        let mut c = Chat::default();
        let ctx = Context::default();
        c.lookup.active = true;
        let start = Instant::now();
        for (i, key) in ["", "о", "ор", "орл", "орло", "орлов", "ор", "орлов"]
            .iter()
            .enumerate()
        {
            let at = start + Duration::from_millis(i as u64 * 100);
            let name = d.search_key(key).unwrap_or_default();
            d.work.update(vec![], name, at);
            assert!(
                d.work
                    .due
                    .is_none_or(|t| t >= at + Duration::from_millis(850))
            );
        }
        let (tx, rx) = mpsc::channel();
        let token = Arc::new(std::sync::atomic::AtomicBool::new(false));
        d.work.cancel = Some(token.clone());
        d.work.running = Some(("орлов".into(), vec![], rx));
        c.lookup.active = false;
        d.poll(&mut c, &ctx, 1);
        assert!(token.load(std::sync::atomic::Ordering::Acquire));
        assert!(d.work.due.is_none());
        c.lookup.active = true;
        c.filter = "ОРЛОВ".into();
        tx.send(Ok(Candidates::default())).unwrap();
        d.poll(&mut c, &ctx, 2);
        assert!(d.work.matches.is_none());
        d.consume(&mut c, "орлов", vec![], Err(()), 3);
        assert!(d.work.result("Орлов").unwrap().is_err());
        d.work.retry = Some(Instant::now());
        d.poll(&mut c, &ctx, 4);
        assert!(!d.work.done);
        let (tx, rx) = mpsc::channel();
        d.work.running = Some(("орлов".into(), vec![], rx));
        let people = ["account1", "account2"]
            .map(|login| Person {
                login: login.into(),
                russian: "Орлов Алексей Сергеевич".into(),
                ..Default::default()
            })
            .to_vec();
        tx.send(Ok(Candidates {
            people,
            limited: true,
            ..Default::default()
        }))
        .unwrap();
        d.poll(&mut c, &ctx, 5);
        assert_eq!(
            d.work
                .result("орлов")
                .unwrap()
                .as_ref()
                .unwrap()
                .people
                .len(),
            2
        );
        assert!(c.lookup.people.is_empty());
        let mut late = ["account1", "account2", "unknown"].map(|login| User {
            id: login.into(),
            username: login.into(),
            ..Default::default()
        });
        d.decorate_hits(&mut late, "Орлов");
        assert!(late[0].local.is_some() && late[1].local.is_some() && late[2].local.is_none());
        assert_eq!(d.count(), 2);
        c.lookup.active = false;
        d.poll(&mut c, &ctx, 6);
        c.panel = Panel::People;
        c.query = " ОрЛов  ".into();
        d.poll(&mut c, &ctx, 7);
        assert!(d.work.done && d.work.running.is_none());
        assert!(d.work.result("орлов").unwrap().as_ref().unwrap().limited);
        assert!(sample().work.result("орлов").is_none());
        c.users.insert("account1".into(), late[0].clone());
        assert_eq!(private_hits(&c, "О").len(), 1);
        assert_eq!(private_hits(&c, "алексей орл").len(), 1);
    }
    #[test]
    fn rapid_prefix24_single_dispatch_then_cache() {
        let mut d=sample();
        let start=Instant::now();
        let mut requests=0;
        for (i,word) in ["о","ор","орл","орло","орлов","орлов","орлов"].iter().enumerate() {
            let now=start+Duration::from_millis([0,100,200,300,400,1249,1250][i]);
            d.work.update(vec![],d.search_key(word).unwrap_or_default(),now);
            if d.work.due.is_some_and(|t|t<=now) && d.work.cached(now).is_none() {
                requests+=1;
                assert_eq!(i,6);
                d.work.cache.push_back((d.work.term.clone(),now+Duration::from_secs(30),Candidates::default()));
            }
        }
        assert_eq!(requests,1);
        d.work.update(vec![],"".into(),start+Duration::from_secs(2));
        d.work.update(vec![],d.search_key(" ОРЛОВ ").unwrap(),start+Duration::from_secs(3));
        assert!(d.work.cached(start+Duration::from_secs(4)).is_some());
        assert!(d.work.cached(start+Duration::from_secs(40)).is_none());
    }
    #[test]
    fn local_hit_keeps_directory_search_debounced() {
        let ctx = Context::default();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        for lookup in [false, true] {
            let mut d = sample();
            let mut c = Chat::default();
            let user = User { id:"a".repeat(26), username:"sample".into(), ..Default::default() };
            assert!(user.contactable() && user.matches_local("sample"));
            c.lookup.active = lookup;
            if lookup { c.lookup.people.push(user); } else { c.found.push(user); }
            let start = Instant::now();
            d.work.update(vec![], "sample".into(), start);
            d.schedule(&c, &ctx, 1, &rt, true);
            assert!(!d.work.done && d.work.running.is_none() && d.work.matches.is_none());
            assert_eq!(d.work.due, Some(start + Duration::from_millis(850)));
            d.close_search();
            assert!(d.work.due.is_none());
        }
    }
    #[test]
    fn closing_or_switching_tabs_never_queues_a_search_in_background() {
        let mut d = sample();
        let mut c = Chat::default();
        let ctx = Context::default();
        c.panel = Panel::People;
        c.query = "employee".into();
        d.poll(&mut c, &ctx, 1);
        assert!(d.work.due.is_some());
        d.work.hidden_search = true;
        d.poll(&mut c, &ctx, 1);
        assert!(d.work.due.is_none());
        d.work.hidden_search = false;
        c.lookup.active = true;
        c.lookup.kind = 4;
        c.filter = "message".into();
        d.poll(&mut c, &ctx, 1);
        assert!(d.work.due.is_none());
        c.lookup.kind = 2;
        d.poll(&mut c, &ctx, 1);
        assert!(d.work.due.is_some());
        d.close_search();
        assert!(d.work.due.is_none());
    }
    #[test]
    fn capped_search_does_not_take_a_slot_for_normal_name_loading() {
        let mut d = sample();
        let ctx = Context::default();
        let mut c = Chat::default();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        c.lookup.active = true;
        c.filter = "abcd".into();
        d.poll(&mut c, &ctx, 1);
        d.work.due = Some(Instant::now());
        let q = Query::default();
        for _ in 0..10 {
            q.charge().unwrap()
        }
        assert!(q.charge().is_err());
        assert!(!d.schedule(&c, &ctx, 1, &rt, true));
        assert!(d.work.capped && d.work.running.is_none());
        c.users.insert(
            "known".into(),
            User {
                id: "known".into(),
                username: "account1".into(),
                ..Default::default()
            },
        );
        d.work.visible = vec![(0, "known".into())];
        assert!(d.schedule(&c, &ctx, 1, &rt, true));
        let (term, ids, _) = d.work.running.as_ref().unwrap();
        assert!(term.is_empty());
        assert_eq!(ids[0].1, "account1");
        assert_eq!(private_hits(&c, "a").len(), 1);
    }
    #[test]
    fn scrolling_600_only_final_view_needs_two_batches() {
        let ctx = Context::default();
        let mut c = Chat::default();
        let mut d = sample();
        c.view.enable(true);
        let start = Instant::now();
        for n in 0..600 {
            let key = format!("worker{n}");
            c.users.insert(
                key.clone(),
                User {
                    id: key.clone(),
                    username: key,
                    ..Default::default()
                },
            );
        }
        for n in 0..=588 {
            let time = start + Duration::from_millis(10 * n);
            for id in n..n + 12 {
                let uid = format!("worker{id}");
                c.view.seen(&ctx, &uid, 4);
                c.view.seen(&ctx, &uid, 0);
            }
            d.work.update(c.view.take(), String::new(), time);
            assert!(d.work.stable.unwrap() > time);
            assert_eq!(d.work.visible.len(), 12);
        }
        let mut lengths = vec![];
        for _ in 0..3 {
            let ids = d.visible_batch(&c, 500);
            lengths.push(ids.len());
            let people = ids
                .iter()
                .map(|(_, m)| Person {
                    login: m.clone(),
                    ..Default::default()
                })
                .collect();
            d.consume(
                &mut c,
                "",
                ids,
                Ok(Candidates {
                    people,
                    ..Default::default()
                }),
                500,
            )
        }
        assert_eq!(lengths, [6, 6, 0]);
        assert_eq!(d.count(), 12);
        assert!(!d.rows.contains_key("worker587"));
        assert_eq!(d.visible_batch(&c, 14899).len(), 0);
        assert_eq!(d.visible_batch(&c, 14900).len(), 6);
        let ids = d.visible_batch(&c, 14900);
        d.work.visible.clear();
        d.consume(&mut c, "", ids, Ok(Candidates::default()), 14900);
        assert_eq!(d.count(), 12);
    }
    #[test]
    fn server_local_and_directory_merge_without_sending_names() {
        let mut d = sample();
        let mut c = Chat::default();
        c.lookup.active = true;
        let start = Instant::now();
        let user = User {
            id: "a".into(),
            username: "worker1".into(),
            ..Default::default()
        };
        c.users.insert(user.id.clone(), user.clone());
        d.work.update(vec![], "old".into(), start);
        d.work
            .update(vec![], "нов".into(), start + Duration::from_millis(400));
        assert_eq!(d.work.due, Some(start + Duration::from_millis(1250)));
        d.consume(&mut c, "old", vec![], Err(()), 60);
        assert!(d.work.matches.is_none());
        let people = ["worker1", "unknown"]
            .map(|login| Person {
                login: login.into(),
                russian: "Новиков Иван".into(),
                ..Default::default()
            })
            .to_vec();
        d.consume(
            &mut c,
            "нов",
            vec![],
            Ok(Candidates {
                people,
                ..Default::default()
            }),
            60,
        );
        assert_eq!(c.lookup.people.len(), 1);
        assert_eq!(
            d.work
                .result("нов")
                .unwrap()
                .as_ref()
                .ok()
                .unwrap()
                .people
                .len(),
            2
        );
        merge(&mut c.lookup.people, vec![user]);
        assert_eq!(c.lookup.people.len(), 1);
        assert!(d.work.result("другая").is_none());
        assert_eq!(d.count(), 1);
    }
    #[test]
    fn offline_protected_cache_separate_manual_reset() {
        if std::env::var("FLOW_DISPOSABLE_AD_FIXTURE").as_deref() != Ok("yes") {
            return;
        }
        let mut d = sample();
        d.cfg.disk = true;
        d.cfg.slot = 246;
        d.cfg.realm = realm(&d.domain);
        d.token = Some("test-sid".into());
        let clean = || Directory {
            cfg: d.cfg.clone(),
            token: d.token.clone(),
            ..Default::default()
        };
        let mut offline = clean();
        let mut other = clean();
        let mut sid = clean();
        let mut wrong = clean();
        let mut after = clean();
        let mut reset = clean();
        let path = path(d.cfg.slot).unwrap();
        let manual = manual_path(&d.cfg, &d.cfg.realm).unwrap();
        for p in [&path, &manual] {
            assert!(!p.exists() && !p.with_extension("tmp").exists());
        }
        let u = User {
            id: "a".into(),
            username: "worker1".into(),
            ..Default::default()
        };
        d.edit(&u, "Локальное имя".into(), String::new());
        d.finish(
            "a".into(),
            u.username.clone(),
            Ok((
                d.domain.clone(),
                Some(Person {
                    login: "worker1".into(),
                    russian: "Новиков Иван".into(),
                    ..Default::default()
                }),
            )),
            now() - 86400 * 13,
        );
        d.save();
        assert!(!d.storage_error);
        offline.offline();
        assert_eq!(offline.count(), 1);
        assert_eq!(offline.rows["a"].alias, "Локальное имя");
        other.cfg.scope = "unrelated".into();
        other.offline();
        assert!(other.rows.is_empty());
        sid.token = Some("another".into());
        sid.offline();
        assert!(sid.rows.is_empty());
        wrong.cfg.realm = realm("other.invalid");
        wrong.offline();
        assert!(wrong.rows.is_empty());
        after.cfg.days = 7;
        after.offline();
        assert_eq!(after.count(), 0);
        assert_eq!(after.rows["a"].alias, "Локальное имя");
        offline.erase();
        assert!(!path.exists());
        assert!(manual.exists());
        reset.offline();
        assert_eq!(reset.rows["a"].alias, "Локальное имя");
        assert_eq!(reset.count(), 0);
        reset.edit(&u, String::new(), String::new());
        reset.save();
        assert!(reset.manual.is_empty());
        assert!(forget(&reset.cfg));
        assert!(!manual.exists());
    }
}
