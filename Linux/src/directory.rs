//! Optional local directory. Only Windows builds without the lab feature have a live transport.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub realm: String,
    pub configured: bool,
    pub enabled: bool,
    pub slot: u8,
    pub scope: String,
    pub preferences: Options,
    pub disk: bool,
    pub days: u8,
    pub search: bool,
    pub hide_names: bool,
    pub slow: bool,
    pub by_mail: bool,
    pub format: u8,
    pub source: u8,
}
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub job: bool,
    pub department: bool,
    pub company: bool,
    pub manager: bool,
    pub city: bool,
    pub office: bool,
    pub phone: bool,
    pub mail: bool,
}
pub const FIELDS: [&str; 8] = [
    "title",
    "department",
    "company",
    "manager",
    "l",
    "physicalDeliveryOfficeName",
    "telephoneNumber",
    "mail",
];
impl Options {
    pub fn flags(&self) -> [bool; 8] {
        [
            self.job,
            self.department,
            self.company,
            self.manager,
            self.city,
            self.office,
            self.phone,
            self.mail,
        ]
    }
}
pub fn valid_login(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        && !s.starts_with('.')
        && !s.ends_with('.')
        && !s.contains("..")
}
// A login is an identifier, not evidence that the account is a bot.
pub fn human_login(s: &str) -> bool {
    valid_login(s)
}
fn email(s: &str) -> bool {
    s.len() <= 254
        && s.split_once('@').is_some_and(|(a, b)| {
            valid_login(a) && b.contains('.') && b.split('.').all(valid_login)
        })
}
fn normalize(s: &str) -> String {
    s.to_lowercase().replace('ё', "е")
}
fn layout(s: &str) -> String {
    let a = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
    let b = "йцукенгшщзхъфывапролджэячсмитьбю";
    s.chars()
        .map(|c| {
            a.chars()
                .zip(b.chars())
                .find_map(|(x, y)| {
                    if x == c {
                        Some(y)
                    } else if y == c {
                        Some(x)
                    } else {
                        None
                    }
                })
                .unwrap_or(c)
        })
        .collect()
}
#[derive(Default, Clone, Hash)]
pub struct Identity {
    pub manual:bool,
    pub label: String,
    index: String,
    pub original: String,
}
impl Identity {
    pub fn matches(&self, q: &str) -> bool {
        let q = normalize(q.trim().trim_start_matches('@'));
        let all = |s: &str| s.split_whitespace().all(|w| self.index.contains(w));
        !q.is_empty() && (all(&q) || all(&layout(&q)) || latin(&q).is_some_and(|s| all(&s)))
    }
}
// Accept only surname-first Cyrillic names, never arbitrary whitespace-delimited prose.
fn validated_name<'de, D: serde::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Ok(personal(&String::deserialize(d)?).unwrap_or_default())
}
pub fn personal(s: &str) -> Option<String> {
    if s.len() > 256 || s.chars().any(char::is_control) {
        return None;
    }
    let w: Vec<_> = s.split_whitespace().collect();
    if !(2..=3).contains(&w.len()) {
        return None;
    }
    for part in &w {
        for x in part.split('-') {
            let mut cs = x.chars();
            if !(2..=40).contains(&x.chars().count())
                || !matches!(cs.next(), Some('А'..='Я' | 'Ё'))
                || !cs.all(|c| matches!(c, 'а'..='я' | 'ё'))
            {
                return None;
            }
            if matches!(
                x,
                "Служебная"
                    | "Служебный"
                    | "Служба"
                    | "Запись"
                    | "Поддержка"
                    | "Технический"
                    | "Техническая"
                    | "Система"
                    | "Учетная"
                    | "Учётная"
                    | "Тест"
                    | "Пользователь"
                    | "Сотрудник"
                    | "Уволен"
                    | "Отпуск"
                    | "Отдел"
                    | "Доступ"
                    | "Группа"
                    | "Секрет"
                    | "Телефон"
                    | "Описание"
                    | "Аккаунт"
                    | "Администратор"
                    | "Временно"
                    | "Данные"
            ) {
                return None;
            }
        }
    }
    // A description is free text. For an unfamiliar given name require a
    // specific patronymic, not just a generic Russian word ending in "-на".
    static GIVEN: std::sync::LazyLock<std::collections::HashSet<&'static str>> =
        std::sync::LazyLock::new(|| {
            include_str!("../assets/names/given.txt")
                .split_whitespace()
                .collect()
        });
    if !w[1].split('-').all(|name| GIVEN.contains(name))
        && (w.len() != 3
            || !["ович", "евич", "овна", "евна", "ична", "оглы", "кызы"]
                .iter()
                .any(|e| w[2].ends_with(e)))
    {
        return None;
    }
    if w.len() == 3
        && !["ич", "овна", "евна", "ична", "оглы", "кызы"]
            .iter()
            .any(|e| w[2].ends_with(e))
    {
        return None;
    }
    if w.len() == 2
        && ![
            "ов",
            "ев",
            "ёв",
            "ин",
            "ын",
            "ова",
            "ева",
            "ёва",
            "ина",
            "ына",
            "ский",
            "ская",
            "цкий",
            "цкая",
            "ко",
            "ук",
            "юк",
            "ич",
            "ян",
            "ых",
            "их",
            "дзе",
            "швили",
            "ец",
        ]
        .iter()
        .any(|e| w[0].ends_with(e))
    {
        return None;
    }
    Some(w.join(" "))
}
pub fn formatted(s: &str, mode: u8) -> String {
    let words: Vec<_> = s.split_whitespace().collect();
    let [last, first, tail @ ..] = words.as_slice() else {
        return s.into();
    };
    let short = |x: &str| format!("{}.", x.chars().next().unwrap_or_default());
    match mode {
        1 => words.join(" "),
        2 => format!("{first} {last}"),
        3 => format!(
            "{last} {} {}",
            short(first),
            tail.first().map_or_else(String::new, |v| short(v))
        )
        .trim()
        .to_owned(),
        4 => format!("{first} {}", short(last)),
        5 => words[1..].join(" "),
        _ => format!("{last} {first}"),
    }
}
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Person {
    pub login: String,
    #[serde(deserialize_with = "validated_name")]
    pub russian: String,
    pub display: String,
    pub alternate: String,
    pub fields: BTreeMap<String, String>,
    pub supervisor: String,
}
impl Person {
    pub fn name(&self, s: &Settings) -> String {
        match s.source {
            0 => formatted(&self.russian, s.format),
            1 => self.display.clone(),
            2 => self.alternate.clone(),
            3 => self.login.clone(),
            _ => String::new(),
        }
    }
    pub fn identity(&self, s: &Settings, u: &crate::model::User, alias: &str) -> Identity {
        let label = if !alias.is_empty() {
            alias.to_owned()
        } else if s.hide_names {
            String::new()
        } else {
            self.name(s)
        };
        let original = u.full_name();
        let index = normalize(
            &[
                original.as_str(),
                &u.username,
                &u.email,
                &u.nickname,
                alias,
                &self.russian,
                &self.display,
                &self.alternate,
                &self.login,
                self.fields.get("mail").map_or("", String::as_str),
            ]
            .join(" "),
        );
        Identity {
            manual: !alias.is_empty(),
            label,
            index,
            original,
        }
    }
}
#[derive(Default, Clone)]
pub struct Query {
    pub slow: bool,
    pub schema: Option<bool>,
    pub cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub realm: String,
    pub login: String,
    pub mail: String,
    pub own: bool,
    pub options: Options,
    pub domain: String,
    pub alternate: bool,
}
impl Query {
    pub fn attrs(&self) -> Vec<&'static str> {
        let mut a = vec!["sAMAccountName", "displayName", "description"];
        if self.alternate {
            a.push("cn")
        }
        for (key, on) in FIELDS.into_iter().zip(self.options.flags()) {
            if on || key == "mail" && email(&self.mail) {
                a.push(key)
            }
        }
        a
    }
    pub fn filters(&self) -> Vec<(String, String)> {
        let mut out = vec![];
        if !human_login(&self.login) {
            return out;
        }
        for (key, value) in [("sAMAccountName", &self.login), ("mail", &self.mail)] {
            if key == "mail" && !email(value) {
                continue;
            }
            let escaped = value
                .as_bytes()
                .iter()
                .map(|b| format!("\\{b:02x}"))
                .collect::<String>();
            out.push((key.into(),format!("(&(objectCategory=person)(objectClass=user)(!(userAccountControl:1.2.840.113556.1.4.803:=2))({key}={escaped}))")));
        }
        out
    }
    pub fn parse(&self, matched: &str, mut get: impl FnMut(&str) -> String) -> Option<Person> {
        let login = get("sAMAccountName");
        if !human_login(&login)
            || !match matched {
                "sAMAccountName" => login.eq_ignore_ascii_case(&self.login),
                "mail" => email(&self.mail) && get("mail").eq_ignore_ascii_case(&self.mail),
                _ => false,
            }
        {
            return None;
        }
        let mut p = Person {
            login,
            russian: personal(&get("description")).unwrap_or_default(),
            display: get("displayName"),
            ..Default::default()
        };
        if self.alternate {
            p.alternate = get("cn")
        }
        for (key, on) in FIELDS.into_iter().zip(self.options.flags()) {
            if on && key != "manager" {
                let v = get(key);
                if !v.is_empty() {
                    p.fields.insert(key.into(), v);
                }
            }
        }
        Some(p)
    }
}
pub fn realm(domain: &str) -> String {
    use sha2::{Digest, Sha256};
    format!("{:x}", Sha256::digest(format!("matterflow/ad/v1/{domain}")))
}
impl Settings {
    pub fn days(&self) -> u8 {
        match self.days {
            1 | 3 | 7 | 14 | 30 => self.days,
            _ => 30,
        }
    }
    pub fn age(&self) -> u64 {
        86400 * if self.disk { self.days() as u64 } else { 1 }
    }
}
pub type Answer = Result<(String, Option<Person>), ()>;
#[cfg(all(windows, not(test), not(feature = "lab")))]
mod native;
#[cfg(all(windows, not(test), not(feature = "lab")))]
pub use native::{query_directory, resolve, token_key};
#[cfg(any(not(windows), test, feature = "lab"))]
pub fn resolve(_: Query) -> Answer {
    Err(())
}

pub fn path(slot: u8) -> Option<std::path::PathBuf> {
    Some(
        crate::updates::local()
            .ok()?
            .join(format!("directory-{slot}.dat")),
    )
}
pub const PARTS: usize = 64;
pub const PART_BYTES: u64 = 16 * 1024 * 1024;
pub fn part_path(slot: u8, n: usize) -> Option<std::path::PathBuf> {
    Some(path(slot)?.with_extension(format!("part{n}.dat")))
}
pub fn clear(slot: u8) -> bool {
    let Some(base) = path(slot) else { return false };
    let mut ok = true;
    for file in std::iter::once(base).chain((0..PARTS).filter_map(|i| part_path(slot, i))) {
        for p in [file.with_extension("tmp"), file] {
            if std::fs::remove_file(&p).is_err() && !matches!(p.try_exists(), Ok(false)) {
                ok = false
            }
        }
    }
    ok
}
pub fn sealed(slot: u8, account: &str, domain: &str, data: &[u8], write: bool) -> Option<Vec<u8>> {
    if account.is_empty() || domain.is_empty() || data.len() as u64 > PART_BYTES {
        return None;
    }
    Some(
        crate::drafts::protect(
            data,
            format!("MatterFlow/directory/v1/{slot}/{account}/{domain}").as_bytes(),
            write,
        )?
        .to_vec(),
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_privacy() {
        let name = personal("  Орлов-Соколов   Пётр  Иванович  ").unwrap();
        for (i, expected) in [
            "Орлов-Соколов Пётр",
            "Орлов-Соколов Пётр Иванович",
            "Пётр Орлов-Соколов",
            "Орлов-Соколов П. И.",
            "Пётр О.",
            "Пётр Иванович",
        ]
        .iter()
        .enumerate()
        {
            assert_eq!(formatted(&name, i as u8), *expected)
        }
        assert_eq!(
            formatted(&personal("Иванова Анна").unwrap(), 3),
            "Иванова А."
        );
        for bad in [
            "Петров",
            "Техническая Учетная Запись",
            "Тест Сотрудник",
            "Служебная Информация",
            "Выдан Доступ",
            "Очень Секретный Пароль",
            "Сетевой Пароль",
            "Иванов Пётр, ключ 55",
            "Иванов\nПётр",
            "Анонимный Пользователь",
            "Просто Текст",
            "<tag>",
        ] {
            assert!(personal(bad).is_none(), "{bad}")
        }
    }
    #[test]
    fn reject_free_text_and_short_subqueries() {
        for s in [
            "Магазин Запчастей",
            "Резервная Копия Сохранена",
            "Плановая Проверка Выполнена",
            "Техническая Поддержка",
        ] {
            assert!(personal(s).is_none());
        }
        let filter = Select::User("a b sample".into())
            .filter(true, false)
            .unwrap();
        assert!(!filter.contains("(&(sn="));
    }
    #[test]
    fn filters_and_minimization() {
        let mut q = Query {
            login: "Actor.7".into(),
            ..Default::default()
        };
        assert_eq!(q.attrs(), ["sAMAccountName", "displayName", "description"]);
        assert_eq!(q.filters().len(), 1);
        assert!(!q.filters()[0].1.contains('*'));
        q.mail = "tester@example.invalid".into();
        assert_eq!(q.filters().len(), 2);
        let get = |k: &str| {
            match k {
                "sAMAccountName" => "actor.7",
                "mail" => "TESTER@example.invalid",
                "displayName" => "Display Name",
                "description" => "DO NOT RETAIN",
                "telephoneNumber" => "555",
                _ => "",
            }
            .to_owned()
        };
        let p = q.parse("mail", get).unwrap();
        let bytes = serde_json::to_string(&p).unwrap();
        for v in ["555", "RETAIN", "@example"] {
            assert!(!bytes.contains(v))
        }
        assert!(q.parse("sAMAccountName", get).is_some());
        for login in ["guest","svc_test","admin.name"]{
            assert!(human_login(login),"login alone does not establish a technical account");
        }
        q.mail = "other@example.invalid".into();
        assert!(q.parse("mail", get).is_none());
        for v in [
            "x*)(objectClass=*)",
            "foo\0",
            "$dc",
            "svc/test",
            "foo*bar",
            "user@other",
            "other\\user",
            "",
        ] {
            q.login = v.into();
            assert!(q.filters().is_empty())
        }
    }
    #[test]
    fn index_and_format() {
        let u = crate::model::User {
            first_name: "Ivan".into(),
            last_name: "Petrov".into(),
            username: "actor".into(),
            email: "staff@example.invalid".into(),
            ..Default::default()
        };
        let mut cfg = Settings::default();
        assert!(!cfg.enabled && !cfg.disk && !cfg.by_mail);
        let p = Person {
            login: "local".into(),
            russian: "Петров Пётр Семёнович".into(),
            display: "John Smith".into(),
            alternate: "Common".into(),
            ..Default::default()
        };
        for mode in 0..5 {
            cfg.source = mode;
            let i = p.identity(&cfg, &u, "Псевдоним");
            assert_eq!(i.label, "Псевдоним");
            for q in [
                "пётр",
                "Семенович ПЕТ",
                "gtnhjd",
                "@actor",
                "staff@",
                "ivan",
                "псевд",
                "smith",
            ] {
                assert!(i.matches(q), "{q}")
            }
        }
        let start = std::time::Instant::now();
        let i = p.identity(&cfg, &u, "");
        for _ in 0..20000 {
            assert!(std::hint::black_box(&i).matches("петр сем"))
        }
        println!("20k local matches {:?}", start.elapsed());
    }
    #[test]
    fn domain_isolation() {
        assert_ne!(realm("a.invalid"), realm("b.invalid"));
        let raw = b"fixture";
        let bytes = sealed(2, "alice", "a.invalid", raw, true).unwrap();
        assert_ne!(bytes, raw);
        assert_eq!(sealed(2, "alice", "a.invalid", &bytes, false).unwrap(), raw);
        for (s, a, d) in [
            (3, "alice", "a.invalid"),
            (2, "bob", "a.invalid"),
            (2, "alice", "b.invalid"),
        ] {
            assert!(sealed(s, a, d, &bytes, false).is_none())
        }
    }
}

#[derive(Clone, Default)]
pub struct Candidates {
    pub acquired: u64,
    pub schema: Option<bool>,
    pub slow: bool,
    pub people: Vec<Person>,
    pub limited: bool,
    pub indexed: bool,
}
pub enum Select {
    Visible(Vec<String>),
    User(String),
}
pub type Matches = Result<Candidates, ()>;
fn escape(s: &str) -> String {
    s.as_bytes().iter().map(|b| format!("\\{b:02x}")).collect()
}
pub fn latin(input: &str) -> Option<String> {
    if !input.chars().any(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')) {
        return None;
    }
    let mut out = String::new();
    for c in normalize(input).chars() {
        out.push_str(match c {
            'а' => "a",
            'б' => "b",
            'в' => "v",
            'г' => "g",
            'д' => "d",
            'е' => "e",
            'ж' => "zh",
            'з' => "z",
            'и' => "i",
            'й' => "y",
            'к' => "k",
            'л' => "l",
            'м' => "m",
            'н' => "n",
            'о' => "o",
            'п' => "p",
            'р' => "r",
            'с' => "s",
            'т' => "t",
            'у' => "u",
            'ф' => "f",
            'х' => "kh",
            'ц' => "ts",
            'ч' => "ch",
            'ш' => "sh",
            'щ' => "shch",
            'ы' => "y",
            'э' => "e",
            'ю' => "yu",
            'я' => "ya",
            'ъ' | 'ь' => "",
            other => {
                out.push(other);
                continue;
            }
        });
    }
    (!out.trim().is_empty()).then_some(out)
}
pub fn mm_terms(q: &str) -> Vec<String> {
    let s = q.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut out = vec![s.clone()];
    let mut add = |q: String| {
        if !q.is_empty() && !out.iter().any(|v| v.eq_ignore_ascii_case(&q)) && out.len() < 5 {
            out.push(q)
        }
    };
    if let Some(roman) = latin(&s) {
        add(roman.clone());
        let alt = roman
            .replace("ey", "ei")
            .replace("iy", "ii")
            .replace("ya", "ia")
            .replace("yu", "iu")
            .replace("kh", "h");
        add(alt);
        if s.to_lowercase().contains("ьи") {
            add(roman.replace("li", "lyi"))
        }
        if s.to_lowercase().contains("кс") {
            add(roman.replace("ks", "x"))
        }
        let w = roman.split_whitespace().collect::<Vec<_>>();
        if w.len() >= 2 {
            add(format!("{} {}", w[0], w[1]));
            add(format!("{} {}", w[1], w[0]))
        }
    } else {
        let w = s.split_whitespace().collect::<Vec<_>>();
        if w.len() == 2 {
            add(format!("{} {}", w[1], w[0]))
        }
    }
    out
}
pub fn strength(q: &str) -> usize {
    q.split_whitespace()
        .map(|w| w.chars().filter(|c| c.is_alphanumeric()).count())
        .max()
        .unwrap_or(0)
}
pub fn terms(input: &str) -> Option<Vec<&str>> {
    let raw = input.trim();
    let q = raw.strip_prefix('@').unwrap_or(raw);
    if raw.len() > 192
        || !q
            .chars()
            .all(|c| c.is_alphanumeric() || " .-_@".contains(c))
        || strength(q) < 3
    {
        return None;
    }
    let words: Vec<_> = q.split_whitespace().collect();
    if !(1..=3).contains(&words.len())
        || words.iter().any(|w| !w.starts_with(char::is_alphanumeric))
        || (q.contains('@')
            && (words.len() != 1
                || q.matches('@').count() != 1
                || q.ends_with('@')
                || strength(q.split('@').next()?) < 3))
    {
        return None;
    }
    Some(words)
}
pub fn search_key(q: &str, mail: bool) -> Option<String> {
    let s = terms(q)?.join(" ").to_lowercase();
    (mail || !s.contains('@')).then_some(s)
}
pub fn description_query(q: &str) -> bool {
    strength(q) >= 4 && q.chars().any(|c| matches!(c, 'А'..='я' | 'Ё' | 'ё')) && !q.contains('@')
}
impl Select {
    pub fn filter(&self, indexed: bool, mail: bool) -> Option<String> {
        let mut or = String::new();
        match self {
            Self::Visible(names) => {
                if names.is_empty() || names.len() > 6 || !names.iter().all(|s| human_login(s)) {
                    return None;
                }
                for name in names {
                    or += &format!("(sAMAccountName={})", escape(name))
                }
            }
            Self::User(q) => {
                let words = terms(q)?;
                let original = words.join(" ");
                let alt = latin(&original)
                    .filter(|a| terms(a).is_some() && a.split_whitespace().count() == words.len());
                for (i, s) in std::iter::once(original.as_str())
                    .chain(alt.as_deref())
                    .enumerate()
                {
                    let mut w = terms(s)?;
                    let desc = i == 0 && indexed && description_query(s);
                    if w.len() == 1 {
                        let p = escape(w[0]);
                        if w[0].contains('@') {
                            if !mail {
                                return None;
                            }
                            or += &format!("(mail={p}*)");
                        } else {
                            for k in ["sAMAccountName", "displayName", "sn", "givenName"] {
                                or += &format!("({k}={p}*)")
                            }
                            if desc {
                                or += &format!("(description={p}*)")
                            }
                        }
                    } else {
                        for _ in 0..2 {
                            let pair = escape(&w.join(" "));
                            if w.len() == 2 && strength(w[0]) + strength(w[1]) >= 3 {
                                or += &format!(
                                    "(&(sn={}*)(givenName={}*))",
                                    escape(w[0]),
                                    escape(w[1])
                                );
                            }
                            or += &format!("(displayName={pair}*)");
                            if desc {
                                or += &format!("(description={pair}*)")
                            }
                            w.swap(0, 1);
                        }
                    }
                }
            }
        }
        Some(format!(
            "(&(objectCategory=person)(objectClass=user)(!(userAccountControl:1.2.840.113556.1.4.803:=2))(|{or}))"
        ))
    }
    pub fn accept(&self, p: &Person) -> bool {
        match self {
            Self::Visible(names) => names.iter().any(|n| n.eq_ignore_ascii_case(&p.login)),
            Self::User(q) => p
                .identity(&Settings::default(), &crate::model::User::default(), "")
                .matches(q),
        }
    }
}
#[cfg(any(not(windows), test, feature = "lab"))]
pub fn query_directory(_: Query, _: Select) -> Matches {
    Err(())
}
#[cfg(any(not(windows), test, feature = "lab"))]
pub fn token_key() -> Option<String> {
    None
}

pub fn manual_path(cfg: &Settings, domain: &str) -> Option<std::path::PathBuf> {
    if domain.is_empty() || cfg.scope.is_empty() {
        return None;
    }
    let id = realm(&format!("{}:{domain}", cfg.scope));
    Some(path(cfg.slot)?.with_file_name(format!("directory-manual-{}-{id}.dat", cfg.slot)))
}
pub fn forget(cfg: &Settings) -> bool {
    if !clear(cfg.slot) {
        return false;
    }
    if let Some(p) = manual_path(cfg, &cfg.realm) {
        for file in [p.clone(), p.with_extension("tmp")] {
            if std::fs::remove_file(&file).is_err() && !matches!(file.try_exists(), Ok(false)) {
                return false;
            }
        }
    }
    true
}
#[test]
fn bounded_select_and_cache_policy() {
    let legacy: Settings = serde_json::from_str(r#"{"disk":true}"#).unwrap();
    assert!(!legacy.search);
    assert_eq!(legacy.age(), 30 * 86400);
    for days in 0..=255 {
        let cfg = Settings {
            days,
            ..legacy.clone()
        };
        assert_eq!(
            cfg.age(),
            86400
                * match days {
                    1 | 3 | 7 | 14 | 30 => days as u64,
                    _ => 30,
                }
        );
    }
    for q in [
        "x",
        "яя",
        "***",
        "user(*)",
        "a)(",
        "foo\\bar",
        "aaa bbb ccc ddd",
    ] {
        assert!(Select::User(q.into()).filter(true, true).is_none())
    }
    assert!(
        Select::Visible(vec!["user".into(); 7])
            .filter(false, false)
            .is_none()
    );
    let q = Select::User("user@example.invalid".into());
    assert!(q.filter(false, false).is_none());
    assert!(q.filter(false, true).unwrap().contains("(mail="));
    let person = Person {
        login: "worker1".into(),
        display: "Ivan Novikov".into(),
        russian: "Новиков Иван".into(),
        ..Default::default()
    };
    for text in [
        "Новиков Иван",
        "Иван Новиков",
        "Ivan Novikov",
        "Novikov Ivan",
        "@worker1",
    ] {
        let q = Select::User(text.into());
        assert!(q.accept(&person));
        let plain = q.filter(false, false).unwrap();
        assert!(!plain.contains("description"));
        assert!(!plain.contains("=*"));
        assert_eq!(
            q.filter(true, false).unwrap().contains("(description="),
            description_query(text)
        );
    }
}

// Shared across all windows, accounts and reconnects. Exact lookups of known
// employees are deliberately outside the interactive search budget.
#[derive(Default)]
struct Budget(std::collections::VecDeque<std::time::Instant>);
impl Budget {
    fn wait(&mut self, now: std::time::Instant, slots: usize) -> Option<std::time::Duration> {
        let minute = std::time::Duration::from_secs(60);
        self.0
            .retain(|t| now.saturating_duration_since(*t) < minute);
        let available = 10 - slots.clamp(1, 10);
        if self.0.len() <= available {
            None
        } else {
            Some(minute - now.saturating_duration_since(self.0[self.0.len() - available - 1]))
        }
    }
    fn take(&mut self, now: std::time::Instant) -> bool {
        if self.wait(now, 1).is_some() {
            return false;
        }
        self.0.push_back(now);
        true
    }
}
static BUDGET: std::sync::LazyLock<std::sync::Mutex<Budget>> =
    std::sync::LazyLock::new(Default::default);
pub fn search_wait(schema: bool) -> Option<std::time::Duration> {
    BUDGET
        .lock()
        .ok()?
        .wait(std::time::Instant::now(), if schema { 3 } else { 1 })
}
impl Query {
    pub fn cancelled(&self) -> bool {
        self.cancel
            .as_ref()
            .is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire))
    }
    pub fn charge(&self) -> Result<(), ()> {
        if self.cancelled()
            || !BUDGET
                .lock()
                .map_err(|_| ())?
                .take(std::time::Instant::now())
        {
            return Err(());
        }
        Ok(())
    }
}

#[cfg(test)]
mod search_checks {
    use super::*;
    #[test]
    fn minute_budget_shared_timestamps_no_burst_at_clock_boundary() {
        let mut budget = Budget::default();
        let t = std::time::Instant::now();
        for i in 0..10 {
            assert!(budget.take(t + std::time::Duration::from_secs(i)))
        }
        for i in 10..60 {
            assert!(!budget.take(t + std::time::Duration::from_secs(i)))
        }
        assert_eq!(
            budget.wait(t + std::time::Duration::from_secs(60), 3),
            Some(std::time::Duration::from_secs(2))
        );
        assert!(budget.take(t + std::time::Duration::from_secs(60)));
        assert!(!budget.take(t + std::time::Duration::from_secs(60)));
    }
    #[test]
    fn thresholds_ignore_punctuation_and_reject_injection() {
        for s in [
            "@@aa",
            "@a.a",
            " ab   ",
            "и в а",
            "  -_- ab",
            "*a*",
            "аа()",
            "abc\\00",
            "aa@example.org",
            "аа\u{200b}а",
            "(sn=*)",
            "foo*",
            "а.б-",
        ] {
            assert!(search_key(s, true).is_none(), "{s}");
            assert!(Select::User(s.into()).filter(true, true).is_none(), "{s}");
        }
        assert_eq!(search_key(" @USER  ", false), search_key("user", false));
        assert_eq!(
            search_key("Орлов    Але", false),
            search_key("ОРЛОВ Але", false)
        );
        for q in [
            "Орл",
            "Орл   А",
            "Орл..",
            "Орлов",
            "Орлов Але",
            "Але Орлов",
            "Орлов Алексей Сергеевич",
        ] {
            let f = Select::User(q.into()).filter(true, false).unwrap();
            assert_eq!(f.contains("(description="), q.contains("Орлов"));
            assert!(!f.contains("=*"));
            if q == "Але Орлов" {
                assert!(f.contains(&format!("(description={}*)", escape("Орлов Але"))))
            }
            if q.contains("Сергеевич") {
                assert!(f.contains(&format!("(description={}*)", escape(q))))
            }
        }
        let p = Person {
            login: "employee1".into(),
            display: "Alex Orlov".into(),
            ..Default::default()
        };
        assert!(Select::User("Орлов".into()).accept(&p));
        assert!(Select::User("Orl Al".into()).accept(&p));
        assert!(Select::User("@employee1".into()).accept(&p));
    }
    #[test]
    fn delayed_directory_prefix_fixture() {
        let data = [
            "Орлов Алексей Сергеевич",
            "Орлов Алексей Сергеевич",
            "Орлов Борис",
            "Орлик Илья",
            "Орленко Виктор",
            "Орленко Денис",
        ];
        let cases = [
            ("Орл", 5, 1098),
            ("Орлов", 3, 3804),
            ("Орлов Але", 2, 3898),
            ("Орлов Алексей", 2, 3634),
            ("Орлов Алексей Сергеевич", 2, 3912),
            ("Алексей Орлов", 0, 3801),
        ];
        for (q, n, delay) in cases {
            let start = std::time::Instant::now();
            std::thread::sleep(std::time::Duration::from_millis(delay));
            let raw = data.iter().filter(|s| s.starts_with(q)).take(5).count();
            assert_eq!(raw, n);
            let f = Select::User(q.into()).filter(true, false).unwrap();
            let hits = data
                .iter()
                .filter(|s| {
                    s.char_indices()
                        .skip(1)
                        .map(|(i, _)| &s[..i])
                        .chain([**s])
                        .any(|pre| f.contains(&format!("(description={}*)", escape(pre))))
                })
                .count();
            assert_eq!(
                hits,
                if q == "Орл" {
                    0
                } else if n == 0 {
                    2
                } else {
                    n
                }
            );
            println!(
                "prefix simulation {delay}ms {:?}, raw={raw}, description={hits}",
                start.elapsed()
            );
        }
    }
}
