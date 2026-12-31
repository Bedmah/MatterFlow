//! Only the linked, authenticated Mattermost session owns a board.
use super::*;
use matterflow::jira::{
    self as api, Board, ClientV2, Config, Detail, Fault, Field, Person, Secret,
};
use services::{Page, Services};
use std::{
    sync::{Arc, mpsc},
    time::Instant,
};
use zeroize::Zeroizing;

type Owner = (u8, String, u64, String);
pub(super) fn accounts(d: &Services, s: &Controller) -> Vec<Owner> {
    let main_slot = s.slot;
    let mut out: Vec<_> = std::iter::once(s)
        .chain(d.natives.values().map(|n| &n.state))
        .filter_map(|s| {
            let api = s.api.as_ref()?;
            (available(d, main_slot, s.slot)
                && !s.chat.dm_scope.is_empty()
                && !s.chat.me.id.is_empty())
            .then(|| {
                (
                    s.slot,
                    s.chat.dm_scope.clone(),
                    s.serial_session,
                    format!("@{}  ·  {}", s.chat.me.username, api.base),
                )
            })
        })
        .collect();
    let selected = d.controller(s,d.mm_settings).map(|a| a.slot);
    out.sort_by_key(|x| (Some(x.0)!=selected,x.0));
    out
}
pub(super) fn owner(s: &Controller, c: &Config) -> Page {
    if c.slot == s.slot {
        Page::Mattermost
    } else {
        Page::Native(c.slot)
    }
}
fn available(d: &Services, main: u8, slot: u8) -> bool {
    if slot == main {
        d.cfg.mm
    } else {
        d.cfg.native.get(&slot).is_some_and(|n| n.enabled)
    }
}
fn matches(s: &Controller, c: &Config) -> bool {
    s.slot == c.slot
        && s.api.is_some()
        && !s.chat.me.id.is_empty()
        && !c.scope.is_empty()
        && s.chat.dm_scope == c.scope
}
#[derive(Default)]
struct Draft {
    owner_session:Option<u64>,
    cfg: Config,
    pat: Zeroizing<String>,
    fields: Vec<Field>,
    tested: Option<String>,
    report: Option<[usize; 9]>,
    field_query: String,
    custom: String,
    project: String,
    left: String,
    right: String,
    confirm: bool,
    error: Option<Fault>,
}
enum Action {
    Check,
    Save,
    Sync,
    Open(String, usize),
    Preview(String, api::Attachment),
}
enum Answer {
    Test(Person, Vec<Field>, [usize; 9]),
    Picture(image::RgbaImage),
    Connected(Secret),
    List(Arc<Board>, usize, usize),
    Read(Detail),
}
struct Job {
    task: tokio::task::JoinHandle<()>,
    rx: mpsc::Receiver<Result<Answer, Fault>>,
    cfg: Config,
    serial: u64,
    op: Action,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort()
    }
}
#[derive(Default)]
pub(super) struct Manager {
    no_badges:bool,no_cards:bool,
    pub(super) gallery:Option<super::viewer::Viewer>,
    pub(super) suggest_folder: bool,
    pub(super) preferred: Option<u8>,
    draft: Option<Draft>,
    job: Option<Job>,
    board: Arc<Board>,
    identity: Option<(Config, u64)>,
    revision: u64,
    sync_at: Option<Instant>,
    last: String,
    error: Option<Fault>,
    limited: Option<Instant>,
    fail: u32,
    pub(super) notice: Option<(u64, usize, usize)>,
    view: View,
    goto: std::cell::RefCell<Option<String>>,
}
// Never persist free text, issue keys, field labels or downloaded content.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub(super) struct Resume {
    scope: u64,
    selected: u64,
    #[serde(skip_serializing)]
    facets: [u64; 3], // previous single-select settings
    statuses: Vec<u64>,
    filter: usize,
    order: usize,
    list: f32,
    detail: f32,
}
fn mark(x: impl std::hash::Hash) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}
#[derive(Default)]
struct View {
    note_page: usize,
    focus_notes: bool,
    restored: bool,
    restore_list: bool,
    restore_detail: bool,
    list_offset: f32,
    detail_offset: f32,
    query: String,
    people_key: (String, usize, Option<usize>),
    people: Arc<std::collections::HashMap<String, String>>,
    status_scope:u64,
    statuses:std::collections::BTreeSet<u64>,
    options:Vec<String>,
    active: usize,
    focus: bool,
    compact_detail: bool,
    preview:std::collections::HashMap<String,Option<TextureHandle>>,
    picture_failed: bool,
    filter: usize,
    order: usize,
    rows: Vec<usize>,
    key: String,
    detail: Option<Detail>,
    error: Option<Fault>,
}
impl View {
    fn restore(&mut self, b: &Board, r: &Resume, scope: u64) {
        if self.restored || b.items.is_empty() {
            return;
        }
        self.restored = true;
        self.status_scope=scope;
        if r.scope==scope {
            self.statuses=r.statuses.iter().copied().collect();
            // Migrate only the old status. Invisible filters must never hide issues.
            if self.statuses.is_empty() && r.facets[1]!=0 && r.facets[1]!=mark((scope,"")){
                self.statuses.insert(r.facets[1]);
            }
        }
        if self.focus {
            let key=self.key.clone();
            self.rebuild(b);
            self.pick(key);
            return;
        }
        if r.scope == scope {
            self.filter = r.filter.min(2);
            self.order = r.order.min(3);
            self.rebuild(b);
            self.list_offset = r.list.max(0.);
            self.restore_list = true;
            if let Some(row) = self
                .rows
                .iter()
                .map(|&i| &b.items[i])
                .find(|row| mark((scope, &row.key)) == r.selected)
            {
                self.pick(row.key.clone());
                self.compact_detail = false;
                self.restore_detail = true;
                self.detail_offset = r.detail.max(0.);
            }
        } else if self.active == 0 {
            self.filter = 2;
            self.rebuild(b);
        }
    }
    fn save_view(&self, scope: u64) -> Resume {
        Resume {
            scope,
            selected: mark((scope, &self.key)),
            facets: Default::default(),
            statuses:self.statuses.iter().copied().collect(),
            filter: self.filter,
            order: self.order,
            list: self.list_offset,
            detail: self.detail_offset,
        }
    }
    fn rebuild(&mut self, b: &Board) {
        let q = self.query.to_lowercase();
        let words: Vec<_> = q.split_whitespace().collect();
        self.rows = b
            .items
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                (self.filter == 2 || r.done == (self.filter == 1))
                    && (self.statuses.is_empty() || self.statuses.contains(&mark((self.status_scope,&r.state))))
                    && words.iter().all(|w| r.search.contains(*w))
            })
            .map(|(i, _)| i)
            .collect();
        match self.order {
            1 => self
                .rows
                .sort_by_key(|&i| std::cmp::Reverse(b.items[i].born)),
            2 => self
                .rows
                .sort_by(|&i, &j| b.items[i].key.cmp(&b.items[j].key)),
            3 => self
                .rows
                .sort_by(|&i, &j| b.items[i].state.cmp(&b.items[j].state)),
            _ => (),
        }
        if !self.rows.iter().any(|&i| b.items[i].key == self.key) {
            self.key.clear();
            self.preview.clear();
            self.picture_failed = false;
            self.detail = None;
            self.error = None
        }
    }
}
pub(super) fn tick(ctx: &Context, d: &mut Services, s: &mut Controller, wizard:bool) {
    d.jira.no_badges=d.cfg.hide_jira_badges;d.jira.no_cards=d.cfg.hide_jira_cards;
    if let Some(active) = d.controller(s, d.page)
        && let Some((name, at)) = &active.chat.jira_people.issue
        && at.elapsed() < Duration::from_secs(4)
    {
        use crate::controller::jira_people::State::*;
        let label = match active.chat.jira_people.state(name) {
            Missing => "Пользователь не найден в Mattermost",
            Disabled => "Аккаунт деактивирован",
            Failed => "Не удалось проверить пользователя",
            _ => "",
        };
        if !label.is_empty() {
            Area::new(Id::new("jira-person-result"))
                .order(Order::Tooltip)
                .anchor(Align2::CENTER_TOP, [0., 62.])
                .show(ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(format!("@{name} · {label}"));
                    });
                });
            ctx.request_repaint_after(Duration::from_secs(4).saturating_sub(at.elapsed()));
        }
    }
    let c = &d.cfg.jira;
    let serial = d
        .controller(s, owner(s, c))
        .filter(|v| matches(v, c) && c.enabled && available(d, s.slot, c.slot))
        .map(|v| v.serial_session);
    let job_valid = d.jira.job.as_ref().is_none_or(|j| {
        available(d, s.slot, j.cfg.slot)
            && d.controller(s, owner(s, &j.cfg))
                .is_some_and(|v| matches(v, &j.cfg) && v.serial_session == j.serial)
    });
    let editing = wizard || d.page == Page::Settings;
    let stale = d.jira.draft.as_ref().is_some_and(|form|form.owner_session.is_some_and(|serial|{
        !available(d,s.slot,form.cfg.slot) || !d.controller(s,owner(s,&form.cfg))
            .is_some_and(|a|matches(a,&form.cfg)&&a.serial_session==serial)
    }));
    let m = &mut d.jira;
    if stale {m.draft=None;}
    if d.page!=Page::Jira || !c.enabled {m.gallery=None;}
    if !c.enabled && m.job.as_ref().is_some_and(|j|!matches!(j.op,Action::Check|Action::Save)){m.job=None}
    if !editing {
        m.draft = None;
        if m.job
            .as_ref()
            .is_some_and(|j| matches!(j.op, Action::Check))
        {
            m.job = None;
        }
    }
    if !job_valid {
        m.job = None;
        m.draft = None
    }
    if m.identity
        .as_ref()
        .is_some_and(|(active, id)| Some(*id) != serial || !active.same(c))
    {
        m.clear()
    }
    if let Some(job) = m.job.as_ref() {
        let result = match job.rx.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(Fault::Network)),
            _ => None,
        };
        if let Some(r) = result {
            let job = m.job.take().unwrap();
            m.finish(ctx, &mut d.cfg.jira, &job, r);
            ctx.request_repaint();
        }
    }
    if !m.visible() && d.page == Page::Jira {
        d.settings_section = 6;
        d.page = Page::Settings
    }
    if d.cfg.jira.base.is_empty() {
        d.cfg.jira_resume = Default::default()
    }
    if let Some(key) = m.goto.take()
        && m.visible()
        && let Some(issue) = m.board.items.iter().find(|r| r.key == key)
    {
        let key = issue.key.clone();
        m.view.filter = if issue.done { 1 } else { 0 };
        // An explicit jump may open an issue outside the saved status selection.
        m.view.query.clear();
        m.view.rebuild(&m.board);
        m.view.pick(key);
        m.view.focus = true;
        d.select(ctx, s, Page::Jira);
        return;
    }
    let c = &d.cfg.jira;
    if let Some(id) = serial.filter(|_| m.identity.as_ref().is_none_or(|(a, _)| a.same(c)))
        && c.enabled
        && m.job.is_none()
    {
        if m.identity.is_none() {
            m.identity = Some((c.clone(), id));
            m.sync_at = Some(Instant::now())
        }
        if let Some(at) = m.sync_at {
            let wait = at.saturating_duration_since(Instant::now()).max(m.delay());
            if wait.is_zero() {
                m.start(ctx, s, c.clone(), id, Action::Sync, None)
            } else {
                ctx.request_repaint_after(wait)
            }
        }
    }
}
impl Manager {
    pub(super) fn jump_issue(&self,key:&str){self.goto.replace(Some(key.to_owned()));}
    pub(super) fn summary(&self)->&'static str{if self.error.is_some(){"Проверьте подключение"}else if self.job.is_some(){"Синхронизация…"}else if self.visible(){"Подключено"}else{"Не подключено"}}
    pub(super) fn problem(&self)->bool{self.error.is_some()}
    pub(super) fn visible(&self) -> bool {
        !self.last.is_empty()
    }
    pub(super) fn valid(&self, id: u64) -> bool {
        self.visible() && self.revision == id
    }
    fn clear(&mut self) {
        let rev = self.revision.wrapping_add(1);
        *self = Self {
            revision: rev,
            limited: self.limited,
            ..Default::default()
        }
    }
    fn delay(&self) -> Duration {
        self.limited
            .map(|t| t.saturating_duration_since(Instant::now()))
            .unwrap_or_default()
    }
    fn start(
        &mut self,
        ctx: &Context,
        s: &Controller,
        cfg: Config,
        serial: u64,
        op: Action,
        input: Option<Secret>,
    ) {
        if !self.delay().is_zero() {return}
        if matches!(op,Action::Check|Action::Save) && self.job.as_ref().is_some_and(|j|!matches!(j.op,Action::Check|Action::Save)){
            self.job=None;
            self.sync_at=Some(Instant::now()+Duration::from_secs(60));
        }
        if self.job.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        let c = cfg.clone();
        let board = matches!(op, Action::Sync)
            .then(|| self.board.clone())
            .filter(|_| self.visible());
        let check = matches!(op, Action::Check);
        let save = matches!(op, Action::Save);
        let read = if let Action::Open(ref key, start) = op {
            Some((key.clone(), start))
        } else {
            None
        };
        let picture = if let Action::Preview(_, file) = &op {
            Some(file.clone())
        } else {
            None
        };
        let task = s.rt.spawn(async move {
            let run = async {
                let sec = match input {
                    Some(sec) => sec,
                    None => Secret::load(&c)?,
                };
                let client = ClientV2::new(&c, &sec)?;
                if let Some(file) = picture {
                    return client.preview(&file).await.map(Answer::Picture);
                }
                if save {
                    client.validate_connection(&c).await?;
                    return Ok(Answer::Connected(sec));
                }
                if check {
                    let (who, fields, denied) = client.verify(&c).await?;
                    return Ok(Answer::Test(who, fields, denied));
                }
                if let Some((key, n)) = read {
                    return client.detail(&key, n).await.map(Answer::Read);
                }
                let (b, a, n) = client.sync(&c, board.map(|b| b.snapshot())).await?;
                Ok(Answer::List(
                    Arc::new(b),
                    a.len(),
                    n.len(),
                ))
            };
            let r = tokio::time::timeout(Duration::from_secs(180), run)
                .await
                .unwrap_or(Err(Fault::Network));
            if tx.send(r).is_ok() {
                wake.request_repaint()
            }
        });
        self.job = Some(Job {
            task,
            rx,
            cfg,
            serial,
            op,
        });
        ctx.request_repaint();
    }
    fn finish(&mut self, ctx: &Context, c: &mut Config, j: &Job, r: Result<Answer, Fault>) {
        let now = Instant::now();
        if let Err(Fault::Limit(n)) = r {
            self.limited = Some(now + Duration::from_secs(n))
        }
        match r {
            Ok(Answer::Test(w, f, denied)) => {
                if let Some(d) = &mut self.draft {
                    d.tested = Some(w.label());
                    d.fields = f;
                    d.report = Some(denied);
                }
            }
            Ok(Answer::Picture(pic)) => {
                if let Action::Preview(ref k, ref f) = j.op
                    && k == &self.view.key
                {
                    let image = ColorImage::from_rgba_unmultiplied(
                        [pic.width() as usize, pic.height() as usize],
                        pic.as_raw(),
                    );
                    self.view.preview.insert(f.id.clone(),Some(ctx.load_texture("jira-thumbnail",image,TextureOptions::LINEAR)));
                }
            }
            Err(e)
                if matches!(j.op, Action::Preview(..))
                    && !matches!(e, Fault::Token | Fault::Policy | Fault::Vault) =>
            {
                if let Action::Preview(key,file)=&j.op && key==&self.view.key{self.view.preview.insert(file.id.clone(),None);}
                self.view.picture_failed = true
            }
            // Commit only after verifying the selected account. Paging the entire
            // backlog is a separate, retryable job and never locks the form.
            Ok(Answer::Connected(sec)) => {
                if let Err(e) = sec.save() {
                    if let Some(d) = &mut self.draft { d.error = Some(e) } else {self.error=Some(e)}
                    return;
                }
                let new_link = c.base.is_empty() || !c.same(&j.cfg);
                self.clear();
                self.suggest_folder = new_link;
                *c = j.cfg.clone();
                self.identity = Some((c.clone(), j.serial));
                self.sync_at=Some(now);
            }
            Ok(Answer::List(b, a, n)) => {
                if !b.complete_after(&self.board){
                    self.error=Some(Fault::Format);
                    self.sync_at=Some(now+Duration::from_secs(60*c.minutes.clamp(1,1440) as u64));
                    return
                }
                if a + n > 0 {
                    self.notice = Some((self.revision, a, n))
                }
                let changed = |b: &Board| {
                    b.items
                        .iter()
                        .find(|i| i.key == self.view.key)
                        .map(|i| i.when)
                };
                if !self.view.key.is_empty() && changed(&b) != changed(&self.board) {
                    self.view.detail = None;
                    self.view.preview.clear();
                    self.view.error = None;
                }
                self.view.people_key = Default::default();
                self.board = b;
                self.view.options(&self.board);
                self.view.rebuild(&self.board);
                self.last = jiff::Zoned::now().strftime("%H:%M").to_string();
                self.error = None;
                self.fail = 0;
                self.sync_at =
                    Some(now + Duration::from_secs(60 * c.minutes.clamp(1, 1440) as u64));
            }
            Ok(Answer::Read(mut p)) => {
                if let Action::Open(ref k, start) = j.op
                    && k == &self.view.key
                {
                    if start > 0
                        && let Some(d) = &mut self.view.detail
                    {
                        if d.notes.len() + p.notes.len() > 2000
                            || d.notes
                                .iter()
                                .chain(&p.notes)
                                .map(|n| n.body.len())
                                .sum::<usize>()
                                > 12 * 1024 * 1024
                        {
                            self.view.error = Some(Fault::Size);
                            return;
                        }
                        if p.notes
                            .iter()
                            .any(|n| !n.id.is_empty() && d.notes.iter().any(|old| old.id == n.id))
                        {
                            d.partial = true;
                            d.more = false;
                            return;
                        }
                        if !p.notes.is_empty() {
                            self.view.note_page = d.notes.len() / 25;
                            self.view.focus_notes = true;
                        }
                        d.partial |= p.partial;
                        d.notes.append(&mut p.notes);
                        d.more = p.more;
                        d.denied = p.denied;
                    } else {
                        self.view.detail = Some(p)
                    }
                }
            }
            Err(e) if matches!(j.op, Action::Check | Action::Save) => {
                if let Some(d) = &mut self.draft {
                    d.error = Some(e)
                } else {self.error=Some(e)}
            }
            Err(e)
                if matches!(j.op, Action::Open(..))
                    && !matches!(e, Fault::Token | Fault::Policy | Fault::Vault) =>
            {
                if matches!(e, Fault::Missing | Fault::Denied) {
                    self.view.detail = None;
                    self.sync_at = Some(now)
                }
                if let Action::Open(ref key, _) = j.op
                    && key == &self.view.key
                {
                    self.view.error = Some(e);
                }
            }
            Err(e) => {
                if matches!(
                    e,
                    Fault::Token
                        | Fault::Denied
                        | Fault::Vault
                        | Fault::Policy
                        | Fault::Redirect
                        | Fault::Address
                ) {
                    self.clear();
                    self.identity = Some((c.clone(), j.serial));
                } else {
                    self.fail = (self.fail + 1).min(6);
                    self.sync_at = Some(now + Duration::from_secs(15 << self.fail))
                }
                self.error = Some(e);
            }
        }
    }
    pub(super) fn linked(&self, s: &Controller, name: &str) -> &[usize] {
        if let Some((c, id)) = &self.identity
            && *id == s.serial_session
            && matches(s, c)
        {
            return self
                .board
                .index
                .get(&name.to_ascii_lowercase())
                .map(Vec::as_slice)
                .unwrap_or_default();
        }
        &[]
    }
}
fn error(e: Fault, l: Lang) -> &'static str {
    match e {
        Fault::Address => l.t("Укажите адрес Jira с HTTPS", "Enter an HTTPS Jira URL"),
        Fault::Policy => l.t("Сервер запрещён политикой", "Server blocked by policy"),
        Fault::Token => l.t(
            "Проверьте токен и срок его действия",
            "Check token and expiry",
        ),
        Fault::Vault => l.t(
            desktop_text!("Проверьте токен в Диспетчере учётных данных Windows или введите новый","Проверьте токен в Связке ключей macOS или введите новый"),
            desktop_text!("Check Windows Credential Manager or enter a new token","Check macOS Keychain or enter a new token"),
        ),
        Fault::Network => l.t(
            "Нет связи с Jira. Проверьте сеть, VPN и сертификат",
            "Check network, VPN and certificate",
        ),
        Fault::Denied => l.t("Недостаточно прав", "Insufficient permissions"),
        Fault::Limit(_) => l.t(
            "Сервер ограничил частоту запросов",
            "Server rate limit reached",
        ),
        Fault::Redirect => l.t(
            "Перенаправление заблокировано. Укажите конечный адрес Jira",
            "Redirect blocked. Enter the final URL",
        ),
        Fault::Size => l.t("Превышен лимит размера ответа", "Response too large"),
        Fault::Missing => l.t(
            "Ресурс недоступен. Проверьте адрес и права",
            "Resource unavailable. Check URL and permissions",
        ),
        Fault::Format => l.t(
            "Неожиданный ответ Jira REST v2",
            "Unexpected Jira REST v2 response",
        ),
    }
}
fn hint(ui: &mut Ui, e: Fault, l: Lang) {
    ui.colored_label(bad_color(), error(e, l));
}
fn browse(ui: &Ui, url: String) {
    ui.ctx().open_url(OpenUrl::new_tab(url))
}

impl Manager {
    pub(super) fn settings(
        &mut self,
        ui: &mut Ui,
        s: &Controller,
        c: &mut Config,
        mut opts: Vec<Owner>,
        l: Lang,
    ) {
        let t = |a, b| l.t(a, b);
        let connecting=self.job.as_ref().is_some_and(|j|matches!(j.op,Action::Check|Action::Save));
        let locked = connecting || !self.delay().is_zero();
        if let Some(slot) = self.preferred.take() {
            opts.sort_by_key(|x| x.0 != slot);
            self.draft = None;
        }
        ui.set_width(ui.available_width());
        let active = opts.iter().any(|o| o.0 == c.slot && o.1 == c.scope);
        ui.horizontal_wrapped(|ui| {
            badge(ui, ui.cursor().min + vec2(12., 13.), 20.);
            ui.add_space(28.);
            ui.label(title("Jira", 20.));
            ui.add_space(5.);
            ui.label(small(t("Только чтение · Data Center / Server","Read only · Data Center / Server")));
        });
        if opts.is_empty(){ui.label(small(t("Сначала войдите в Mattermost. Здесь можно будет подключить Jira к выбранному аккаунту.","Sign in to Mattermost first, then link Jira here.")));if c.base.is_empty(){return}}
        if !c.base.is_empty() {
            ui.horizontal_wrapped(|ui| {
                let state = if !c.enabled {
                    t("Отключено", "Disabled")
                } else if !active {
                    t("Ожидание входа в Mattermost", "Waiting for Mattermost")
                } else if self.visible() {
                    t("Подключено", "Connected")
                } else {
                    if self.job.is_some(){t("Получаем заявки…","Loading issues…")}else{t("Нет данных", "No data")}
                };
                ui.colored_label(
                    if self.visible() {
                        ok_color()
                    } else {
                        dim_color()
                    },
                    state,
                );
                if self.visible() {
                    ui.label(format!("{}   ·   {}", self.board.who.label(), self.last));
                }
                if c.enabled
                    && active
                    && self.error.is_some()
                    && ui
                        .add_enabled(!locked, button(t("Повторить", "Retry")))
                        .clicked()
                {
                    self.sync_at = Some(Instant::now());
                    ui.ctx().request_repaint();
                }
            });
        }
        if let Some(e) = self.error {
            hint(ui, e, l)
        }
        if connecting {
            ui.horizontal_wrapped(|ui| {
                ui.label(small(t("Подключение к Jira…", "Connecting to Jira…")));
                if ui.button(t("Отмена", "Cancel")).clicked() {
                    self.job = None;
                    self.sync_at = Some(Instant::now() + Duration::from_secs(60));
                }
            });
        }
        if !self.delay().is_zero() {
            ui.label(small(t(
                "Запросы временно приостановлены",
                "Requests temporarily paused",
            )));
            ui.ctx().request_repaint_after(self.delay())
        }
        ui.add_space(6.);
        let d = self.draft.get_or_insert_with(|| Draft {
            cfg: c.clone(),
            fields: self.board.fields.clone(),
            ..Default::default()
        });
        if d.fields.is_empty() && d.cfg.same(c) && !self.board.fields.is_empty() {
            d.fields = self.board.fields.clone()
        }
        if d.cfg.scope.is_empty()
            && let Some(o) = opts.first()
        {
            d.cfg.slot = o.0;
            d.cfg.scope = o.1.clone();
        }
        let (mut apply, mut check, mut clear, mut disable) = (false, false, false, false);
        ui.add_enabled_ui(!connecting, |ui| {
            ui.label(small(t(
                "Связанный аккаунт Mattermost",
                "Linked Mattermost account",
            )));
            let name = opts
                .iter()
                .find(|o| o.0 == d.cfg.slot && o.1 == d.cfg.scope)
                .map(|o| o.3.as_str())
                .unwrap_or(t("Войдите в Mattermost", "Sign in to Mattermost"));
            let mut reset = false;
            ComboBox::from_id_salt("mm-jira")
                .width(ui.available_width().min(540.))
                .truncate()
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (slot, scope, _, label) in &opts {
                        let selected = *slot == d.cfg.slot && *scope == d.cfg.scope;
                        if ui.selectable_label(selected, label).clicked() && !selected {
                            d.cfg.slot = *slot;
                            d.cfg.scope = scope.clone();
                            reset = true;
                        }
                    }
                });
            ui.add_space(5.);ui.label(small(t("Адрес Jira", "Jira address")));
            let url_field = ui
                .add(
                    TextEdit::singleline(&mut d.cfg.base)
                        .id_salt(("jira-host", d.cfg.slot, &d.cfg.scope))
                        .margin(Margin::symmetric(10,8))
                        .desired_width(ui.available_width().min(520.))
                        .hint_text(RichText::new("https://jira.example.org").color(dim_color())),
                );
            qa_rect(ui,s,"qa_jira_host",url_field.rect);
            reset |= url_field.changed();
            if reset {
                d.pat = Default::default();
                d.cfg.map.clear();
                d.fields.clear();
                d.cfg.projects.clear();
                d.custom.clear();
                d.report = None;
                d.project.clear();
                d.cfg.field.clear();
                d.tested = None;
                d.report = None;
                d.error = None;
                d.left.clear();
                d.right.clear();
            }
            ui.add_space(5.);ui.label(small(t(
                "Персональный токен доступа (PAT)",
                "Personal access token (PAT)",
            )));
            let saved = d.cfg.same(c) && !c.base.is_empty();
            let token = ui.add(
                TextEdit::singleline(&mut *d.pat)
                    .id_salt(("jira-secret", d.cfg.slot, &d.cfg.scope))
                    .margin(Margin::symmetric(10,8))
                    .password(true)
                    .desired_width(ui.available_width().min(520.))
                    .hint_text(RichText::new(if saved {
                        t(
                            desktop_text!("Сохранён в Windows • введите для замены","Сохранён в macOS • введите для замены"),
                            desktop_text!("Saved in Windows • enter to replace","Saved in macOS • enter to replace"),
                        )
                    } else {
                        t("Токен из профиля Jira", "Token from your Jira profile")
                    }).color(dim_color())),
            );
            qa_rect(ui,s,"qa_jira_pat",token.rect);
            if token.changed() {
                d.tested = None;
                d.report = None;
                d.error = None
            }
            let mut state =
                egui::text_edit::TextEditState::load(ui.ctx(), token.id).unwrap_or_default();
            state.clear_undoer();
            state.store(ui.ctx(), token.id);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .link(t("Создать токен в Jira", "Create token in Jira"))
                    .clicked()
                {
                    match api::token_url(&d.cfg.base) {
                        Ok(url) => browse(ui, url),
                        Err(e) => d.error = Some(e),
                    }
                }
            });
            let serial = opts
                .iter()
                .find(|o| o.0 == d.cfg.slot && o.1 == d.cfg.scope)
                .map(|o| o.2);
            d.owner_session=serial;
            ui.add_space(5.);let can = serial.is_some() && !locked && !d.cfg.base.trim().is_empty() && (saved || !d.pat.trim().is_empty());
            if !c.base.is_empty() && !d.cfg.same(c) {
                ui.label(small(t(
                    "Подключение заменит прежнюю связь и токен.",
                    "Connecting replaces the previous link and token.",
                )));
            }
            ui.horizontal_wrapped(|ui| {
                let connect = ui
                    .add_enabled(
                        can,
                        primary(if c.enabled {
                            t("Сохранить", "Save")
                        } else {
                            t("Подключить Jira", "Connect Jira")
                        }),
                    );
                qa_rect(ui,s,"qa_jira_connect",connect.rect);
                #[cfg(test)] if s.isolated{ui.ctx().data_mut(|x|x.insert_temp(Id::new("jira_can_connect"),connect.enabled()));}
                apply=connect.clicked();
                check = ui
                    .add_enabled(can, button(t("Проверить подключение", "Test connection")))
                    .clicked();
                if c.enabled {disable=ui.add(button(t("Отключить","Disable"))).clicked();}
                if let Some(w) = &d.tested {
                    ui.colored_label(ok_color(), format!("✓  {w}"));
                }
            });
            if let Some(e) = d.error {
                hint(ui, e, l)
            } else if !can && !locked && serial.is_some(){
                let hint = if d.cfg.base.trim().is_empty() {
                    t("Укажите адрес Jira", "Enter the Jira URL")
                } else {
                    t("Вставьте токен доступа", "Paste the access token")
                };
                ui.label(small(hint));
            }
            ui.add_space(8.);
            ui.separator();
            egui::CollapsingHeader::new(t("Синхронизация и сопоставление пользователей","Sync and user mapping")).id_salt("jira-more").show(ui,|ui|{
            ui.horizontal_wrapped(|ui| {
                ui.label(t("Обновлять каждые", "Refresh every"));
                ui.add(
                    DragValue::new(&mut d.cfg.minutes)
                        .range(1..=1440)
                        .suffix(t(" мин", " min")),
                );
            });
            kit::setting(
                ui,
                "bell",
                t("Новые назначения", "New assignments"),
                t(
                    "Одно уведомление за обновление",
                    "One notification per sync",
                ),
                &mut d.cfg.assigned,
            );
            kit::setting(
                ui,
                "message-circle",
                t("Новые комментарии", "New comments"),
                t(
                    "Только чужие, до 20 изменённых заявок за обновление",
                    "Others only, up to 20 updated issues per sync",
                ),
                &mut d.cfg.comments,
            );
            ui.separator();
            kit::section(
                ui,
                t("Связывать заявки с сотрудниками", "Link issues to people"),
            );
            fields_ui(ui, d, l);
        if d.cfg.links != c.links || d.cfg.field != c.field || d.cfg.projects != c.projects
            || d.cfg.custom_users != c.custom_users || d.cfg.custom_reporter != c.custom_reporter || d.cfg.map != c.map {
            ui.label(small(t("Нажмите «Сохранить» выше. После синхронизации кнопка Jira появится в чатах совпавших пользователей.",
                "Select Save above. After sync the Jira button appears in chats with matching users.")));
        }
            ui.collapsing(
                format!(
                    "{}  ·  {}",
                    t("Сопоставление логинов", "Login mapping"),
                    d.cfg.map.len()
                ),
                |ui| {
                    ui.label(small(t(
                        "Совпадающие логины связаны автоматически. Введите исключения без @.",
                        "Matching logins link automatically. Add exceptions without @.",
                    )));
                    let n = d.cfg.map.len();
                    d.cfg.map.retain(|a, b| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!("{a}   →   {b}"));
                            !tool(ui, "x", t("Убрать", "Remove"), 26.).clicked()
                        })
                        .inner
                    });
                    ui.horizontal_wrapped(|ui| {
                        if n != d.cfg.map.len() {
                            d.report = None;
                        }
                        let w = ((ui.available_width() - 90.) * 0.5).max(85.);
                        ui.add(
                            TextEdit::singleline(&mut d.left)
                                .hint_text("Jira")
                                .desired_width(w),
                        );
                        ui.label("→");
                        ui.add(
                            TextEdit::singleline(&mut d.right)
                                .hint_text("Mattermost")
                                .desired_width(w),
                        );
                        let mm = d.right.trim().trim_start_matches('@').to_ascii_lowercase();
                        if ui
                            .add_enabled(
                                api::login_ok(d.left.trim())
                                    && api::login_ok(&mm)
                                    && !mm.contains(['@', '+']),
                                button("+"),
                            )
                            .clicked()
                        {
                            d.report = None;
                            d.cfg.map.insert(d.left.trim().to_ascii_lowercase(), mm);
                            d.left.clear();
                            d.right.clear();
                        }
                    });
                },
            );
            ui.add_space(8.);
            });
            if !c.base.is_empty(){ui.horizontal_wrapped(|ui|{
                if ui.add(button(t("Удалить данные", "Delete data"))).clicked()
                {
                    d.confirm = true
                }
            });
            }
            if d.confirm {
                ui.horizontal_wrapped(|ui| {
                    ui.label(t(
                        desktop_text!("Удалить PAT из Windows и настройки Jira?","Удалить PAT из macOS и настройки Jira?"),
                        desktop_text!("Delete Windows PAT and Jira settings?","Delete macOS PAT and Jira settings?"),
                    ));
                    clear = ui.button(t("Удалить", "Delete")).clicked();
                    if ui.button(t("Отмена", "Cancel")).clicked() {
                        d.confirm = false
                    }
                });
            }
        });
        if clear {
            if let Err(e) = Secret::erase() {
                d.error = Some(e)
            } else {
                self.clear();
                *c = Config::default()
            }
        } else if disable {
            self.clear();
            c.enabled = false;
        } else if check || apply {
            let mut cfg = d.cfg.clone();
            cfg.enabled = true;
            cfg.base = match api::base(&cfg.base) {
                Ok(b) => b,
                Err(e) => {
                    d.error = Some(e);
                    return;
                }
            };
            let Some(id) = opts
                .iter()
                .find(|o| o.0 == cfg.slot && o.1 == cfg.scope)
                .map(|o| o.2)
            else {
                return;
            };
            let sec = if d.pat.is_empty() && cfg.same(c) {
                None
            } else {
                match Secret::new(&cfg, d.pat.trim().to_owned()) {
                    Ok(v) => Some(v),
                    Err(e) => {
                        d.error = Some(e);
                        return;
                    }
                }
            };
            d.error = None;
            d.report = None;
            d.tested = None;
            self.start(
                ui.ctx(),
                s,
                cfg,
                id,
                if check { Action::Check } else { Action::Save },
                sec,
            );
        }
    }
}
pub(super) fn badge(ui: &Ui, at: Pos2, size: f32) {
    let a = size * 0.5;
    for (scale, col) in [(1., acc_color()), (0.39, surface_color())] {
        ui.painter().add(Shape::convex_polygon(
            [vec2(0., -a), vec2(a, 0.), vec2(0., a), vec2(-a, 0.)]
                .map(|p| at + p * scale)
                .to_vec(),
            col,
            Stroke::NONE,
        ));
    }
}
pub(super) fn tab(ui: &mut Ui, on: bool) -> Response {
    let (r, b) = ui.allocate_exact_size(vec2(70., 32.), Sense::click());
    let k = motion::level(ui.ctx(), b.id, on || b.hovered(), false);
    if k > 0. {
        ui.painter()
            .rect_filled(r, 9, selected_color().gamma_multiply(k));
    }
    badge(ui, r.left_center() + vec2(16., 0.), 16.);
    text(
        ui,
        r.left_center() + vec2(30., 0.),
        "Jira",
        semibold(14.),
        txt_color(),
    );
    b.on_hover_cursor(CursorIcon::PointingHand)
}

fn actions(ui: &mut Ui, c: &Config, key: &str, l: Lang) {
    if tool(ui, "copy", l.t("Скопировать номер", "Copy key"), 28.).clicked() {
        ui.ctx().copy_text(key.to_owned())
    }
    if tool(ui, "link", l.t("Скопировать ссылку", "Copy link"), 28.).clicked() {
        ui.ctx().copy_text(c.url(key))
    }
    if tool(
        ui,
        "external-link",
        l.t("Открыть в браузере", "Open in browser"),
        28.,
    )
    .clicked()
    {
        browse(ui, c.url(key))
    }
}
#[path = "jira_page.rs"]
pub(super) mod page;
#[path = "jira_wiki.rs"]
mod wiki;
use page::fields_ui;
#[cfg(test)]
mod tests {
    use super::*;
    use matterflow::{api::Api, jira::Issue};
    #[test]
    fn independent_jira_options(){
        let ctx=Context::default();
        let _app=App::new(&ctx,false);
        for n in 0..32 {
            let mut cfg=services::Prefs::default();
            cfg.jira.base="https://example.invalid".into();
            cfg.jira.enabled=n&1!=0; cfg.hide_jira_tab=n&2==0;
            cfg.hide_jira_badges=n&4==0;cfg.hide_jira_cards=n&8==0;cfg.mute_jira=n&16==0;
            let _=ctx.run(Default::default(),|ctx|{CentralPanel::default().show(ctx,|ui|preferences(ui,&mut cfg));});
            let p:services::Prefs=serde_json::from_slice(&serde_json::to_vec(&cfg).unwrap()).unwrap();
            assert_eq!((p.jira.enabled,p.hide_jira_tab,p.hide_jira_badges,p.hide_jira_cards,p.mute_jira),(n&1!=0,n&2==0,n&4==0,n&8==0,n&16==0));
            assert_eq!(p.jira.base,cfg.jira.base);
        }
    }
    #[test]
    fn legacy_and_isolation() {
        let ctx = Context::default();
        let mut a = App::new(&ctx, false);
        let legacy: services::Prefs =
            serde_json::from_str(r#"{"interface_zoom":125,"mm":true,"animations":false}"#).unwrap();
        assert!(
            !legacy.jira.enabled
                && legacy.jira.minutes == 5
                && !legacy.animations
                && legacy.interface_zoom == 125
        );
        let s = &mut a.state;
        s.api = Some(Api::new("http://127.0.0.1:1").unwrap());
        s.chat.me.id = "self".into();
        s.chat.dm_scope = "owner".into();
        s.slot = 2;
        let c = Config {
            slot: 2,
            scope: "owner".into(),
            enabled: true,
            base: "https://jira.example.org".into(),
            ..Default::default()
        };
        let d = &mut a.dock;
        d.cfg.jira = c.clone();
        d.jira.identity = Some((c.clone(), s.serial_session));
        let mut b = Board::default();
        b.index.insert("alice".into(), vec![0]);
        d.jira.board = Arc::new(b);
        d.jira.last = "10:00".into();
        d.jira.notice = Some((0, 1, 1));
        assert_eq!(owner(s, &c), Page::Mattermost);
        assert_eq!(d.jira.linked(s, "ALICE"), [0]);
        s.slot = 1;
        assert!(d.jira.linked(s, "alice").is_empty());
        s.slot = 2;
        s.chat.dm_scope = "other".into();
        assert!(d.jira.linked(s, "alice").is_empty());
        s.chat.dm_scope = "owner".into();
        s.serial_session += 1;
        assert!(d.jira.linked(s, "alice").is_empty());
        s.chat.dm_scope = "other".into();
        tick(&ctx, d, s, false);
        assert!(
            !d.jira.visible()
                && d.jira.notice.is_none()
                && d.jira.job.is_none()
                && d.jira.board.index.is_empty()
        );
    }
    #[test]
    fn jira_button_requires_owner_url_and_token(){
        let ctx=Context::default();let mut a=App::new(&ctx,false);
        a.state.api=Some(Api::new("http://127.0.0.1:1").unwrap());
        a.state.chat.dm_scope="fixture".into();
        a.state.chat.me.id="self".into();
        let d=&mut a.dock;
        d.cfg.mm=true;
        let s=&mut a.state;
        let opts=accounts(d,s);
        assert_eq!(opts.len(),1);
        for (addr,pat,enabled) in [("","",false),("https://jira.example.invalid","",false),("https://jira.example.invalid","sample-only",true)]{
            let draft=d.jira.draft.get_or_insert_with(Default::default);
            draft.cfg.base=addr.into();*draft.pat=pat.into();
            let _=ctx.run(RawInput::default(),|ctx|{
                CentralPanel::default().show(ctx,|ui|{
                    d.jira.settings(ui,s,&mut d.cfg.jira,opts.clone(),Lang(false));
                });
            });
            assert_eq!(ctx.data(|v|v.get_temp::<bool>(Id::new("jira_can_connect"))),Some(enabled));
        }
    }
    #[test]
    fn wizard_keeps_jira_input_until_closed(){
        let ctx=Context::default();let mut a=App::new(&ctx,false);let d=&mut a.dock;
        d.page=Page::Mattermost;d.jira.draft=Some(Default::default());
        d.jira.draft.as_mut().unwrap().cfg.base="https://example.invalid".into();
        tick(&ctx,d,&mut a.state,true);
        assert_eq!(d.jira.draft.as_ref().unwrap().cfg.base,"https://example.invalid");
        tick(&ctx,d,&mut a.state,false);assert!(d.jira.draft.is_none());
    }
    #[test]
    fn connections_owner_session_reset(){
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        let s=&mut a.state;
        s.api=Some(Api::new("http://127.0.0.1:1").unwrap());
        s.chat.dm_scope="fixture".into();
        s.chat.me.id="m".repeat(26);
        let d=&mut a.dock;
        d.cfg.mm=true;
        d.page=Page::Settings;
        let draft=d.jira.draft.get_or_insert_with(Default::default);
        draft.cfg.slot=s.slot;
        draft.cfg.scope=s.chat.dm_scope.clone();
        draft.owner_session=Some(s.serial_session);
        tick(&ctx,d,s,false);
        assert!(d.jira.draft.is_some());
        s.serial_session+=1;
        tick(&ctx,d,s,false);
        assert!(d.jira.draft.is_none());
    }
    #[test]
    fn connections_change_section_preserves_only_pending_form() {
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        let d=&mut a.dock;
        d.page=Page::Settings;
        d.jira.draft=Some(Default::default());
        *d.jira.draft.as_mut().unwrap().pat="synthetic".into();
        for section in [6,7,0,6] {
            d.settings_section=section;
            tick(&ctx,d,&mut a.state,false);
            assert_eq!(d.jira.draft.as_ref().unwrap().pat.as_str(),"synthetic");
        }
        d.page=Page::Mattermost;
        tick(&ctx,d,&mut a.state,false);
        assert!(d.jira.draft.is_none());
    }
    #[test]
    fn twenty_thousand_jira_rows() {
        let mut b = Board::default();
        for i in 0..20000 {
            let login = format!("worker{}", i % 501);
            b.items.push(Issue {
                key: format!("LAB-{i}"),
                author: Person {
                    login,
                    ..Default::default()
                },
                done: i % 2 == 0,
                search: format!("lab-{i} sample long name"),
                ..Default::default()
            });
        }
        let start = Instant::now();
        b.reindex(&Config::default());
        let index = start.elapsed();
        assert_eq!(b.index.values().map(Vec::len).sum::<usize>(), 10000);
        let mut v = View::default();
        v.options(&b);
        v.query = "sample long".into();
        let start = Instant::now();
        for _ in 0..10 {
            v.rebuild(&b);
            assert_eq!(v.rows.len(), 10000);
        }
        eprintln!(
            "Jira 20k index {:?}, mean filter {:?}",
            index,
            start.elapsed() / 10
        );
    }
    #[test]
    fn multiple_statuses_persist_across_restart_and_new_assignments(){
        let mut b=Board::default();
        for (i,s) in ["Открыто","В работе","Ожидает","Закрыто"].into_iter().enumerate(){
            b.items.push(Issue{key:format!("TEST-{i}"),state:s.into(),done:i==3,..Default::default()});
        }
        let scope=55u64;
        let mut v=View::default();
        v.options(&b);
        v.restore(&b,&Resume::default(),scope);
        for state in ["Открыто","Ожидает"] {v.statuses.insert(mark((scope,state)));}
        v.rebuild(&b);
        assert_eq!(v.rows,[0,2]);
        let text=serde_json::to_string(&v.save_view(scope)).unwrap();
        assert!(!text.contains("Открыто"));
        let saved=serde_json::from_str(&text).unwrap();
        let mut reboot=View::default();
        let absent=b.items.remove(2);
        reboot.options(&b);reboot.restore(&b,&saved,scope);
        assert_eq!(reboot.rows,[0]);
        b.items.insert(2,absent);reboot.options(&b);reboot.rebuild(&b);
        assert_eq!(reboot.rows,[0,2]);
        let mut old=View::default();
        old.options(&b);
        old.restore(&b,&Resume{scope,facets:[129,mark((scope,"В работе")),412],..Default::default()},scope);
        assert_eq!(old.rows,[1]);
        old.statuses.clear();old.rebuild(&b);assert_eq!(old.rows,[0,1,2]);
    }
    #[test]
    fn lists_and_filters() {
        let b = Board {
            items: vec![
                Issue {
                    key: "ONE-1".into(),
                    search: "one-1 alice".into(),
                    ..Default::default()
                },
                Issue {
                    key: "ONE-2".into(),
                    search: "one-2 bob".into(),
                    done: true,
                    ..Default::default()
                },
                Issue {
                    key: "ABC-1".into(),
                    state:"Review".into(),
                    search: "abc-1 bob".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let mut v = View::default();
        v.rebuild(&b);
        assert_eq!(v.rows, [0, 2]);
        v.order = 2;
        v.rebuild(&b);
        assert_eq!(v.rows, [2, 0]);
        v.key = "ONE-1".into();
        v.query = "BOB".into();
        v.rebuild(&b);
        assert_eq!(v.rows, [2]);
        assert!(v.key.is_empty());
        v.filter = 1;
        v.rebuild(&b);
        assert_eq!(v.rows, [1]);
        v.filter = 2;
        v.rebuild(&b);
        assert_eq!(v.rows, [2, 1]);
        v.status_scope=25;
        v.statuses.insert(mark((25u64,"Review")));
        v.key = "ABC-1".into();
        v.list_offset = 25.;
        v.detail_offset = 38.;
        let saved = serde_json::to_string(&v.save_view(25)).unwrap();
        assert!(!saved.contains("ABC") && !saved.contains("BOB"));
        let r: Resume = serde_json::from_str(&saved).unwrap();
        let mut other = View::default();
        other.options(&b);
        other.restore(&b, &r, 24);
        assert!(other.key.is_empty());
        let mut next = View::default();
        next.options(&b);
        next.restore(&b, &r, 25);
        assert_eq!(next.rows, [2]);
        assert_eq!(next.key, "ABC-1");
        assert_eq!((next.list_offset, next.detail_offset), (25., 38.));
    }
}

pub(super) fn preferences(ui: &mut Ui, cfg: &mut services::Prefs) {
    if cfg.jira.base.is_empty() {
        return;
    }
    kit::section(ui, "Отображение Jira");
    let mut tab = !cfg.hide_jira_tab;
    let mut badges = !cfg.hide_jira_badges;
    let mut cards = !cfg.hide_jira_cards;
    let mut alerts = !cfg.mute_jira;
    kit::setting(
        ui,
        "list",
        "Вкладка Jira",
        "В верхней панели. Заявки остаются доступны из профилей и папки.",
        &mut tab,
    );
    kit::setting(
        ui,
        "at-sign",
        "Значки Jira",
        "На аватарах сотрудников",
        &mut badges,
    );
    kit::setting(
        ui,
        "users-round",
        "Заявки в профилях",
        "Активные заявки сотрудника",
        &mut cards,
    );
    kit::setting(
        ui,
        "bell",
        "Уведомления Jira",
        "С учётом выбранных событий и режима тишины",
        &mut alerts,
    );
    cfg.hide_jira_tab = !tab;
    cfg.hide_jira_badges = !badges;
    cfg.hide_jira_cards = !cards;
    cfg.mute_jira = !alerts;
}
