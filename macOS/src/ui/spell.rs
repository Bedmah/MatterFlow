use super::*;
#[path = "rank.rs"]
mod rank;
use egui::text::CCursor;
use std::{
    collections::{BTreeSet, HashMap},
    ffi::{CStr, CString, c_char, c_void},
    sync::{Arc, Mutex, mpsc},
    time::{Duration, Instant},
};

#[unsafe(no_mangle)]
unsafe extern "C" fn mf_dictionary(file: *const c_char) -> *const c_char {
    let key = unsafe { CStr::from_ptr(file) }.to_bytes();
    match key {
        b"ru.aff" => concat!(include_str!("../../assets/spell/ru_RU.aff"), "\0"),
        b"ru.dic" => concat!(include_str!("../../assets/spell/ru_RU.dic"), "\0"),
        b"en.aff" => concat!(include_str!("../../assets/spell/en_US.aff"), "\0"),
        b"en.dic" => concat!(include_str!("../../assets/spell/en_US.dic"), "\0"),
        _ => "\0",
    }
    .as_ptr()
    .cast()
}
unsafe extern "C" {
    fn Hunspell_create(aff: *const c_char, dic: *const c_char) -> *mut c_void;
    fn Hunspell_destroy(h: *mut c_void);
    fn Hunspell_spell(h: *mut c_void, w: *const c_char) -> i32;
    fn Hunspell_suggest(h: *mut c_void, list: *mut *mut *mut c_char, w: *const c_char) -> i32;
    fn Hunspell_free_list(h: *mut c_void, list: *mut *mut *mut c_char, n: i32);
}
// Dictionaries and all FFI calls stay on the worker thread.
struct Dict(*mut c_void);
impl Drop for Dict {
    fn drop(&mut self) {
        unsafe { Hunspell_destroy(self.0) }
    }
}
impl Dict {
    fn new(ru: bool) -> Self {
        Self(unsafe {
            if ru {
                Hunspell_create(c"ru.aff".as_ptr(), c"ru.dic".as_ptr())
            } else {
                Hunspell_create(c"en.aff".as_ptr(), c"en.dic".as_ptr())
            }
        })
    }
    fn ok(&self, w: &str) -> bool {
        self.0.is_null()
            || CString::new(w).map_or(true, |s| unsafe { Hunspell_spell(self.0, s.as_ptr()) != 0 })
    }
    fn variants(&self, w: &str) -> Vec<String> {
        let Ok(raw) = CString::new(w) else {
            return vec![];
        };
        if self.0.is_null() {
            return vec![];
        }
        unsafe {
            let mut list = std::ptr::null_mut();
            let n = Hunspell_suggest(self.0, &mut list, raw.as_ptr());
            if n <= 0 || list.is_null() {
                return rank::choices(w, Vec::new(), |s| self.ok(s));
            }
            let v = (0..n.min(32))
                .map(|i| {
                    CStr::from_ptr(*list.add(i as usize))
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            Hunspell_free_list(self.0, &mut list, n);
            rank::choices(w, v, |s| self.ok(s))
        }
    }
}
#[derive(Clone, Copy, serde::Serialize, serde::Deserialize, PartialEq, Eq, Hash)]
#[serde(default)]
pub(super) struct Options {
    pub enabled: bool,
    pub ru: bool,
    pub en: bool,
    pub tech: bool,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            enabled: true,
            ru: true,
            en: true,
            tech: false,
        }
    }
}
#[derive(Clone, Debug)]
struct Word {
    start: usize,
    end: usize,
    text: String,
    ru: bool,
}
fn words(body: &str, opt: Options) -> Vec<Word> {
    let mut list = vec![];
    let mut pos = 0;
    let mut fence = false;
    for line in body.split_inclusive('\n') {
        let s = line.trim_start();
        if s.starts_with("```") || s.starts_with("~~~") {
            fence = !fence;
            pos += line.chars().count();
            continue;
        }
        if fence
            || s.starts_with(['/', '$', '>'])
            || line.starts_with("    ")
            || s.starts_with("git ")
            || s.starts_with("cargo ")
        {
            pos += line.chars().count();
            continue;
        }
        let mut code = false;
        for chunk in line.split_inclusive(char::is_whitespace) {
            let base = pos;
            pos += chunk.chars().count();
            if chunk.contains('`') {
                code ^= chunk.matches('`').count() % 2 == 1;
                continue;
            }
            let raw = chunk
                .trim_matches(|c: char| c.is_whitespace() || "!?.,:;()[]{}<>«»“”\"*~_".contains(c));
            if code
                || raw.is_empty()
                || raw.contains(['@', '/', '\\', ':', '_', '#', '=', '&'])
                || raw.chars().any(|c| c.is_ascii_digit())
                || raw.contains('.')
            {
                continue;
            }
            let mut at = base + chunk[..chunk.find(raw).unwrap()].chars().count();
            let mut start = at;
            let mut buf = String::new();
            for c in raw.chars().chain([' ']) {
                if c.is_alphabetic() || c == '\'' && !buf.is_empty() {
                    buf.push(c)
                } else {
                    let text = std::mem::take(&mut buf);
                    let ru = text
                        .chars()
                        .all(|c| matches!(c,'а'..='я'|'А'..='Я'|'ё'|'Ё'));
                    let en = text.chars().all(|c| c.is_ascii_alphabetic() || c == '\'');
                    if (2..=48).contains(&(at - start))
                        && (ru && opt.ru || en && opt.en)
                        && !(opt.tech
                            && (text.chars().skip(1).any(char::is_uppercase)
                                && (at - start <= 4 || !text.chars().all(char::is_uppercase))
                                || matches!(
                                    text.to_lowercase().as_str(),
                                    "jira"
                                        | "matterflow"
                                        | "mattermost"
                                        | "egui"
                                        | "api"
                                        | "rest"
                                        | "sql"
                                        | "ldap"
                                        | "ad"
                                        | "vpn"
                                        | "git"
                                        | "tcp"
                                        | "udp"
                                        | "http"
                                        | "https"
                                        | "dns"
                                        | "devops"
                                        | "json"
                                        | "xml"
                                        | "ssh"
                                        | "html"
                                        | "css"
                                        | "ssl"
                                        | "tls"
                                        | "url"
                                        | "ip"
                                        | "windows"
                                        | "powershell"
                                        | "markdown"
                                        | "docker"
                                        | "linux"
                                        | "мм"
                                        | "ит"
                                        | "по"
                                        | "пк"
                                        | "бд"
                                )))
                    {
                        list.push(Word {
                            start,
                            end: at,
                            text,
                            ru,
                        });
                    }
                    start = at + 1;
                }
                at += 1
            }
        }
    }
    list
}
enum Work {
    Scan(Id, Id, String, Options),
    Suggest(Id, Word),
}
enum Answer {
    Scan(Id, Id, Arc<Vec<Word>>),
    Suggest(Id, Vec<String>),
}
#[derive(Default)]
struct Sheet {
    key: Option<Id>,
    due: Option<Instant>,
    bad: Arc<Vec<Word>>,
}
struct Session {
    send: mpsc::SyncSender<(Work, Context)>,
    recv: mpsc::Receiver<Answer>,
    views: HashMap<Id, Sheet>,
    menu: Option<(Id, Word, Option<Vec<String>>)>,
    ignore: BTreeSet<String>,
    add: Option<String>,
}
impl Session {
    fn new() -> Self {
        let (send, rx) = mpsc::sync_channel::<(Work, Context)>(4);
        let (tx, recv) = mpsc::channel();

        let _ = std::thread::Builder::new()
            .name("spell".into())
            .spawn(move || {
                let mut dicts: [Option<Dict>; 2] = [None, None];
                let mut cache = HashMap::<String, bool>::new();
                while let Ok((job, weak)) = rx.recv() {
                    let result = match job {
                        Work::Scan(id, key, s, opt) => {
                            let mut v = words(&s, opt);
                            if cache.len() > 4096 {
                                cache.clear()
                            }
                            v.retain(|w| {
                                !*cache.entry(w.text.clone()).or_insert_with(|| {
                                    dicts[w.ru as usize]
                                        .get_or_insert_with(|| Dict::new(w.ru))
                                        .ok(&w.text)
                                })
                            });
                            Answer::Scan(id, key, Arc::new(v))
                        }
                        Work::Suggest(k, w) => Answer::Suggest(
                            k,
                            dicts[w.ru as usize]
                                .get_or_insert_with(|| Dict::new(w.ru))
                                .variants(&w.text),
                        ),
                    };
                    if tx.send(result).is_err() {
                        break;
                    }
                    weak.request_repaint();
                }
            });
        Self {
            send,
            recv,
            views: Default::default(),
            menu: None,
            ignore: Default::default(),
            add: None,
        }
    }
}
type Shared = Arc<Mutex<Session>>;
#[derive(Clone)]
struct Setup {
    scope: Id,
    opt: Options,
    personal: Arc<BTreeSet<String>>,
}
pub(super) fn configure(
    ctx: &Context,
    scope: Id,
    opt: Options,
    personal: Arc<BTreeSet<String>>,
) -> Option<String> {
    ctx.data_mut(|d| {
        let k = Id::new("spell.setup");
        let worker = Id::new("spell.worker");
        let prev = d.get_temp::<Setup>(k);
        if !opt.enabled || prev.is_some_and(|s| s.scope != scope) {
            d.remove::<Shared>(worker);
        }
        d.insert_temp(
            k,
            Setup {
                scope,
                opt,
                personal,
            },
        );
        d.get_temp::<Shared>(worker)?.lock().ok()?.add.take()
    })
}
pub(super) struct Hit(Shared, Id, Option<Word>);
pub(super) fn paint(
    ui: &Ui,
    id: Id,
    body: &str,
    out: &egui::text_edit::TextEditOutput,
    caret: usize,
) -> Option<Hit> {
    let ctx = ui.ctx();
    let cfg = ctx.data(|d| d.get_temp::<Setup>(Id::new("spell.setup")))?;
    if !cfg.opt.enabled || body.is_empty() {
        return None;
    }
    let shared = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(Id::new("spell.worker"), || {
            Arc::new(Mutex::new(Session::new()))
        })
        .clone()
    });
    let mut state = shared.lock().ok()?;
    while let Ok(ans) = state.recv.try_recv() {
        match ans {
            Answer::Scan(v, k, bad) => {
                if let Some(view) = state.views.get_mut(&v)
                    && view.key == Some(k)
                {
                    view.bad = bad
                }
            }
            Answer::Suggest(k, items) => {
                if let Some((id, _, v)) = &mut state.menu
                    && *id == k
                {
                    *v = Some(items)
                }
            }
        }
    }
    let key = Id::new((id, body, cfg.opt));
    if state.views.len() > 16 {
        state.views.clear()
    }
    let sheet = state.views.entry(id).or_default();
    if sheet.key != Some(key) {
        sheet.key = Some(key);
        sheet.due = Some(Instant::now() + Duration::from_millis(160));
        sheet.bad = Default::default();
    }
    if let Some(at) = sheet.due {
        let delay = at.saturating_duration_since(Instant::now());
        if !delay.is_zero() {
            ctx.request_repaint_after(delay)
        } else if state
            .send
            .try_send((Work::Scan(id, key, body.to_owned(), cfg.opt), ctx.clone()))
            .is_ok()
        {
            state.views.get_mut(&id)?.due = None
        } else {
            ctx.request_repaint_after(Duration::from_millis(100))
        }
        return None;
    }
    let mut hit = None;
    let click = out
        .response
        .interact_pointer_pos()
        .map(|p| out.galley.cursor_from_pos(p - out.galley_pos).index)
        .unwrap_or(caret);
    let from = out
        .galley
        .cursor_from_pos(ui.clip_rect().left_top() - out.galley_pos - vec2(0., 32.))
        .index;
    let to = out
        .galley
        .cursor_from_pos(ui.clip_rect().right_bottom() - out.galley_pos + vec2(0., 32.))
        .index;
    let bad = sheet.bad.clone();
    for w in bad[bad.partition_point(|w| w.end < from)..]
        .iter()
        .take_while(|w| w.start <= to)
    {
        if out.response.has_focus()
            && w.start < caret
            && caret <= w.end
            && !out.response.secondary_clicked()
            && !out.response.clicked()
        {
            continue;
        }
        let lower = w.text.to_lowercase();
        if cfg.personal.contains(&lower) || state.ignore.contains(&lower) {
            continue;
        }
        if (w.start..=w.end).contains(&click) {
            hit = Some(w.clone())
        }
        let mut a = CCursor::new(w.start);
        a.prefer_next_row = true;
        let r = out.galley.pos_from_cursor(a);
        let end = out.galley.pos_from_cursor(CCursor::new(w.end));
        if !ui.is_rect_visible(r.union(end).translate(out.galley_pos.to_vec2())) {
            continue;
        }
        let draw = |x: f32, y: f32, right: f32| {
            let mut x = x;
            let mut up = false;
            while x < right {
                let dx = (right - x).min(2.);
                let p = out.galley_pos + vec2(x, y - 1.);
                ui.painter().line_segment(
                    [
                        p + vec2(0., if up { 1. } else { -1. }),
                        p + vec2(dx, if up { -1. } else { 1. }),
                    ],
                    Stroke::new(1.15_f32, Color32::from_rgb(239, 82, 91)),
                );
                x += dx;
                up = !up;
            }
        };
        if (r.top() - end.top()).abs() < 1. {
            draw(r.left(), r.bottom(), end.left())
        } else {
            for i in w.start..w.end {
                let mut p = CCursor::new(i);
                p.prefer_next_row = true;
                let a = out.galley.pos_from_cursor(p);
                let b = out.galley.pos_from_cursor(CCursor::new(i + 1));
                draw(a.left(), a.bottom(), b.left());
            }
        }
    }
    if out.response.secondary_clicked() {
        state.menu = None;
        if let Some(w) = hit {
            let tag = key.with(w.start);
            if state
                .send
                .try_send((Work::Suggest(tag, w.clone()), ctx.clone()))
                .is_ok()
            {
                state.menu = Some((tag, w, None));
            }
        }
    }
    let current = state
        .menu
        .as_ref()
        .filter(|(k, w, _)| *k == key.with(w.start))
        .map(|(_, w, _)| w.clone());
    drop(state);
    Some(Hit(shared, key, current))
}
impl Hit {
    pub fn anchor(&self, galley: &Galley, pos: Pos2) -> Option<Rect> {
        let w = self.2.as_ref()?;
        let mut start = CCursor::new(w.start);
        start.prefer_next_row = true;
        Some(
            galley
                .pos_from_cursor(start)
                .union(galley.pos_from_cursor(CCursor::new(w.end)))
                .translate(pos.to_vec2()),
        )
    }
    pub fn menu(&self, ui: &mut Ui, l: Lang) -> Option<(usize, usize, String)> {
        let w = self.2.as_ref()?;
        ui.set_width(218_f32.min((ui.ctx().content_rect().width() - 28.).max(152.)));
        let mut state = self.0.lock().ok()?;
        let (_, _, choices) = state
            .menu
            .as_ref()
            .filter(|(k, _, _)| *k == self.1.with(w.start))?;
        let t = |a, b| l.t(a, b);
        if let Some(list) = choices {
            for (i, s) in list.iter().enumerate() {
                let (r, b) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::click());
                let b = b.on_hover_cursor(CursorIcon::PointingHand);
                let k = motion::level(
                    ui.ctx(),
                    b.id.with("suggestion"),
                    b.hovered() || b.has_focus(),
                    true,
                );
                let top = i == 0;
                let strength = if top { 0.09 + 0.07 * k } else { 0.10 * k };
                if strength > 0. {
                    ui.painter()
                        .rect_filled(r, 7, acc_color().gamma_multiply(strength));
                }
                let ink = if top { acc_color() } else { txt_color() };
                let f = if top { semibold(14.) } else { font(14.) };
                truncated(
                    ui,
                    r.left_center() + vec2(10., 0.),
                    s,
                    f,
                    ink,
                    r.width() - if top { 40. } else { 20. },
                );
                if top {
                    mark(ui, r.right_center() - vec2(16., 0.), "check", 15., ink);
                }
                if b.clicked() {
                    ui.close();
                    return Some((w.start, w.end, s.clone()));
                }
                if s.chars().count() > 21 {
                    b.on_hover_text(s);
                }
            }
            if list.is_empty() {
                ui.label(small(t("Нет вариантов", "No suggestions")));
            }
        } else {
            ui.label(small(t("Подбор вариантов…", "Looking up suggestions…")));
        }
        ui.separator();
        if kit::command(ui, "x", t("Пропустить", "Ignore"), false, false).clicked() {
            state.ignore.insert(w.text.to_lowercase());
            ui.close();
        }
        if kit::command(
            ui,
            "plus",
            t("Добавить в словарь", "Add to dictionary"),
            false,
            false,
        )
        .clicked()
        {
            state.add = Some(w.text.to_lowercase());
            ui.ctx().request_repaint();
            ui.close();
        }
        None
    }
}
#[test]
fn bilingual_spelling() {
    let ru = Dict::new(true);
    let en = Dict::new(false);
    assert!(ru.ok("проверка") && en.ok("message"));
    assert!(!ru.ok("превет") && !en.ok("mesage"));
    assert!(ru.variants("превет").iter().any(|s| s == "привет"));
    assert!(en.variants("mesage").iter().any(|s| s == "message"));
    let v = words(
        "🙂 **превет** mesage @name https://site.test ip 10.1.0.2 DEV-42 a@b.test `code` \\\\server\\dir\n/test foo\n```txt\nfoo\n```\nLDAP API",
        Options {tech:true,..Default::default()},
    );
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].start, 4);
    let unfiltered=words("LDAP API https://site.test @name DEV-42",Options::default());
    assert_eq!(unfiltered.iter().map(|w|w.text.as_str()).collect::<Vec<_>>(),["LDAP","API"]);
}
#[test]
fn spelling_comparison() {
    let (ru, en) = (Dict::new(true), Dict::new(false));
    let samples = [
        ("превет", "привет"),
        ("Превет", "Привет"),
        ("привте", "привет"),
        ("спосибо", "спасибо"),
        ("пожалуста", "пожалуйста"),
        ("севодня", "сегодня"),
        ("сообшение", "сообщение"),
        ("документт", "документ"),
        ("хорошл", "хорошо"),
        ("завтро", "завтра"),
        ("проврека", "проверка"),
        ("сделоть", "сделать"),
        ("програмировать", "программировать"),
        ("опичатка", "опечатка"),
        ("работп", "работа"),
        ("mesage", "message"),
        ("recieve", "receive"),
        ("hellp", "hello"),
        ("helo", "hello"),
        ("tommorow", "tomorrow"),
        ("langauge", "language"),
        ("wrold", "world"),
        ("quik", "quick"),
        ("teh", "the"),
        ("adres", "address"),
        ("seperate", "separate"),
        ("mornign", "morning"),
        ("pleaee", "please"),
        ("thnaks", "thanks"),
        ("speling", "spelling"),
    ];
    let mut first = 0;
    let mut any = 0;
    for (w, expected) in samples {
        let d = if w.is_ascii() { &en } else { &ru };
        let now = Instant::now();
        let list = d.variants(w);
        first += usize::from(list.first().is_some_and(|s| s == expected));
        any += usize::from(list.iter().any(|s| s == expected));
        println!(
            "SAMPLE|{w}|{expected}|{}|{}|{}",
            list.join(", "),
            now.elapsed().as_micros(),
            d.ok(w)
        );
    }
    println!("SCORES|{first}|{any}");
}
pub(super) fn spelling(ui: &mut Ui, c: &mut Controller, opt: &mut spell::Options, l: Lang) {
    let t = |a, b| l.t(a, b);
    kit::setting(
        ui,
        "check",
        t("Проверять орфографию", "Check spelling"),
        t(
            "На этом компьютере, без автозамены",
            "Offline, without autocorrect",
        ),
        &mut opt.enabled,
    );
    if !opt.enabled {
        return;
    }
    ui.separator();
    kit::setting(ui, "file-text", t("Русский", "Russian"), "", &mut opt.ru);
    kit::setting(ui, "file-text", t("Английский", "English"), "", &mut opt.en);
    if !opt.ru && !opt.en {
        ui.label(small(t(
            "Выберите хотя бы один язык",
            "Choose at least one language",
        )));
    }
    kit::setting(
        ui,
        "code",
        t(
            "Пропускать технические обозначения",
            "Ignore technical terms",
        ),
        "API, VPN, Jira, PowerShell",
        &mut opt.tech,
    );
    ui.separator();
    kit::section(ui, t("Личный словарь", "Personal dictionary"));
    let key = Id::new(("dict-entry", &c.chat.dm_scope));
    let mut value = ui
        .ctx()
        .data(|d| d.get_temp::<String>(key))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add(
            TextEdit::singleline(&mut value)
                .desired_width((ui.available_width() - 112.).max(60.))
                .hint_text(t("Новое слово", "New word"))
                .char_limit(48),
        );
        if ui
            .add_enabled(
                !value.is_empty()
                    && value.chars().all(char::is_alphabetic)
                    && c.chat.dictionary.len() < 4096,
                button(t("Добавить", "Add")),
            )
            .clicked()
        {
            std::sync::Arc::make_mut(&mut c.chat.dictionary).insert(value.to_lowercase());
            value.clear();
            c.chat.dict_dirty = true;
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(key, value));
    if c.chat.dictionary.is_empty() {
        ui.label(small(t(
            "Здесь появятся слова, добавленные через правую кнопку мыши.",
            "Right-click a word to add it here.",
        )));
    }
    let mut remove = None;
    for w in c.chat.dictionary.iter() {
        ui.separator();
        if kit::command(ui, "x", w, false, false)
            .on_hover_text(t("Убрать из словаря", "Remove word"))
            .clicked()
        {
            remove = Some(w.clone());
        }
    }
    if let Some(w) = remove {
        std::sync::Arc::make_mut(&mut c.chat.dictionary).remove(&w);
        c.chat.dict_dirty = true;
    }
}

#[test]
fn spelling_mixed_case_and_technical_terms() {
    let ru = Dict::new(true);
    let en = Dict::new(false);
    for (d, from, to) in [
        (&ru, "превет", "привет"),
        (&ru, "Превет", "Привет"),
        (&ru, "ПРЕВЕТ", "ПРИВЕТ"),
        (&en, "Mesage", "Message"),
        (&en, "RECIEVE", "RECEIVE"),
    ] {
        assert_eq!(
            d.variants(from).first().map(String::as_str),
            Some(to),
            "{from}"
        );
    }
    let body = "Превет! **mesage** ПРЕВЕТ \u{1f642} @zz 192.168.10.1 REST GitLab Jira SQL PowerShell EX-145 [link](https://example.test/) user@example.test \u{60}wrld\u{60} \\server\\dir\n";
    let v = words(body, Options{tech:true,..Default::default()});
    assert_eq!(
        v.iter().map(|w| w.text.as_str()).collect::<Vec<_>>(),
        ["Превет", "mesage", "ПРЕВЕТ"]
    );
    let start = Instant::now();
    let long = body.repeat(400);
    let list = words(&long, Options{tech:true,..Default::default()});
    assert_eq!(list.len(), 1200);
    println!(
        "LONG|{}|{}|{}",
        long.chars().count(),
        list.len(),
        start.elapsed().as_micros()
    );
}
