//! Jira wiki text only. No HTML renderer, network loaders or executable macros.
use super::*;
#[derive(Debug, PartialEq)]
enum Token<'a> {
    Text(&'a str),
    Styled(char, &'a str),
    User(&'a str),
    File(&'a str),
    Issue(&'a str),
    Link(&'a str, &'a str),
    Unknown(&'a str),
}
fn safe_url(s: &str) -> bool {
    !s.chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '\\')
        && url::Url::parse(s).is_ok_and(|u| {
            matches!(u.scheme(), "http" | "https")
                && u.has_host()
                && u.username().is_empty()
                && u.password().is_none()
        })
}
fn tokens(mut s: &str) -> Vec<Token<'_>> {
    let mut v = vec![];
    let mut pos = 0;
    while pos < s.len() {
        if v.len() > 500 {
            v.push(Token::Unknown(s));
            return v;
        }
        let rest = &s[pos..];
        let c = rest.chars().next().unwrap();
        let boundary = pos == 0 || !s[..pos].chars().next_back().unwrap().is_alphanumeric();
        let mut found = None;
        if c == '['
            && let Some(end) = rest.find(']')
        {
            let inside = &rest[1..end];
            let (caption, url) = inside.split_once('|').unwrap_or((inside, inside));
            let token = if let Some(name) = url.strip_prefix('~').filter(|x| api::login_ok(x)) {
                Token::User(name)
            } else if let Some(name) = url.strip_prefix('^') {
                Token::File(name)
            } else if safe_url(url) {
                Token::Link(caption, url)
            } else if api::issue_key(url) {
                Token::Issue(url)
            } else {
                Token::Unknown(&rest[..=end])
            };
            found = Some((token, end + 1))
        } else if c == '!'
            && let Some(end) = rest[1..].find('!')
        {
            let filename = rest[1..1 + end].split('|').next().unwrap_or("");
            if !filename.is_empty() {
                found = Some((Token::File(filename), end + 2))
            }
        } else if rest.starts_with("{{")
            && let Some(end) = rest[2..].find("}}")
        {
            found = Some((Token::Styled('`', &rest[2..end + 2]), end + 4))
        } else if boundary
            && matches!(c, '*' | '_' | '+' | '-' | '^' | '~' | '?')
            && let Some(end) = rest[1..].find(c)
            && end > 0
        {
            let value = &rest[1..1 + end];
            if value.trim() == value {
                found = Some((Token::Styled(c, value), end + 2))
            }
        } else if boundary && (rest.starts_with("https://") || rest.starts_with("http://")) {
            let url = rest
                .split_whitespace()
                .next()
                .unwrap()
                .trim_end_matches(['.', ',', ';', ')', ']']);
            if safe_url(url) {
                found = Some((Token::Link(url, url), url.len()))
            }
        } else if boundary && c.is_ascii_uppercase() {
            let key = rest
                .split(|x: char| {
                    !(x.is_ascii_uppercase() || x.is_ascii_digit() || x == '_' || x == '-')
                })
                .next()
                .unwrap();
            if api::issue_key(key) {
                found = Some((Token::Issue(key), key.len()))
            }
        } else if c == '{'
            && let Some(end) = rest.find('}')
        {
            found = Some((Token::Unknown(&rest[..=end]), end + 1))
        }
        if let Some((tok, n)) = found {
            if pos > 0 {
                v.push(Token::Text(&s[..pos]))
            }
            v.push(tok);
            s = &s[pos + n..];
            pos = 0;
        } else {
            pos += c.len_utf8()
        }
    }
    if !s.is_empty() {
        v.push(Token::Text(s))
    }
    v
}
#[derive(Default)]
pub(super) struct Events {
    pub dm: Option<String>,
    pub me:String,
    pub people:std::sync::Arc<std::collections::HashMap<String,String>>,
    pub lookup:std::collections::BTreeSet<String>,
    pub thumbs:std::collections::HashMap<String,Option<TextureHandle>>,
    pub need:Option<api::Attachment>,
    pub file: Option<api::Attachment>,
    pub go: Option<usize>,
    pub partial: bool,
}
impl Events{
    pub fn image(&mut self,ui:&mut Ui,file:&api::Attachment,inline:bool){
        let size=if inline{vec2(ui.available_width().clamp(60.,218.),120.)}else{vec2(56.,42.)};
        let (r,b)=ui.allocate_exact_size(size,Sense::click());
        if !ui.is_rect_visible(r){return}
        ui.painter().rect_filled(r,7,dim_color().gamma_multiply(0.13));
        if file.url.is_empty(){ui.painter().text(r.center(),Align2::CENTER_CENTER,"Нет доступа",font(11.),dim_color());return}
        match self.thumbs.get(&file.id){
            Some(Some(tex))=>{
                let sz=tex.size_vec2();let show=sz*(r.width()/sz.x).min(r.height()/sz.y);
                egui::Image::new((tex.id(),show)).corner_radius(6).paint_at(ui,Rect::from_center_size(r.center(),show));
            }
            Some(None)=>{ui.painter().text(r.center(),Align2::CENTER_CENTER,"Ошибка",font(11.),bad_color());}
            None=>{if self.need.is_none() && self.thumbs.len()<32{self.need=Some(file.clone())}
                ui.painter().text(r.center(),Align2::CENTER_CENTER,if self.thumbs.len()<32{"…"}else{"Фото"},font(14.),dim_color());}
        }
        if b.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(&file.name).clicked(){self.file=Some(file.clone())}
    }
}
pub(super) struct Wiki<'a> {
    pub cfg: &'a Config,
    pub b: &'a Board,
    pub d: &'a Detail,
    pub lang: Lang,
    pub out: &'a mut Events,
}
impl Wiki<'_> {
    fn inline(&mut self, ui: &mut Ui, s: &str) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(0., 2.);
            for tok in tokens(s) {
                match tok {
                    Token::Text(x) => {
                        ui.label(x);
                    }
                    Token::Styled(mode, x) => {
                        let r = RichText::new(x);
                        ui.label(match mode {
                            '*' => r.strong(),
                            '_' => r.italics(),
                            '+' => r.underline(),
                            '-' => r.strikethrough(),
                            '^' => r.raised().small(),
                            '~' => r.small(),
                            '?' => r.italics(),
                            _ => r.code(),
                        });
                    }
                    Token::Link(caption, url) => {
                        if ui.link(caption).on_hover_text(url).clicked() {
                            browse(ui, url.into())
                        }
                    }
                    Token::User(x) => {
                        let login = self.cfg.login(x);
                        if !login.is_empty() && login==self.out.me {ui.label(format!("@{x} (вы)"));} else if self.out.people.contains_key(&login) {
                            if ui
                                .link(format!("@{x}"))
                                .on_hover_text(format!("Mattermost · @{login}"))
                                .clicked()
                            {
                                self.out.dm = Some(login)
                            }
                        } else {
                            self.out.lookup.insert(login);
                            ui.label(format!("@{x}")).on_hover_text("Нет подтверждённого профиля Mattermost");
                        }
                    }
                    Token::Issue(key) => {
                        if ui.link(key).on_hover_text(self.cfg.url(key)).clicked() {
                            if let Some(i) = self.b.items.iter().position(|v| v.key == key) {
                                self.out.go = Some(i)
                            } else {
                                browse(ui, self.cfg.url(key))
                            }
                        }
                    }
                    Token::File(name) => {
                        let mut files = self.d.files.iter().filter(|v| v.name == name);
                        if let Some(f) = files.next().filter(|_| files.next().is_none()) {
                            if f.image{self.out.image(ui,f,true)}
                            else if ui.link(format!("▸ {name}")).clicked(){if !f.url.is_empty(){browse(ui,f.url.clone())}else{self.out.partial=true}}
                        } else if safe_url(name) {
                            if ui.link(name).on_hover_text(name).clicked() {
                                browse(ui, name.into())
                            }
                        } else {
                            self.out.partial = true;
                            ui.label(small(name));
                        }
                    }
                    Token::Unknown(x) => {
                        self.out.partial = true;
                        ui.label(x);
                    }
                }
            }
        });
    }
    pub fn render(&mut self, ui: &mut Ui, s: &str) {
        if s.len() > 64000 || s.lines().count() > 1200 || s.lines().any(|line| line.len() > 16000) {
            self.out.partial = true;
            ui.label(small(self.lang.t(
                "Большой текст доступен в Jira",
                "Open large content in Jira",
            )));
            return;
        }
        let mut lines = s.lines().peekable();
        let mut number = 0;
        while let Some(line) = lines.next() {
            let line = line.trim();
            if line.is_empty() {
                ui.add_space(3.);
                continue;
            }
            if line.starts_with("{code")
                || line.starts_with("{noformat}")
                || line.starts_with("{quote}")
            {
                let tag = if line.starts_with("{quote}") {
                    "{quote}"
                } else if line.starts_with("{noformat}") {
                    "{noformat}"
                } else {
                    "{code}"
                };
                let Some((_, first)) = line.split_once('}') else {
                    self.out.partial = true;
                    ui.label(line);
                    continue;
                };
                let mut body = String::new();
                let mut tail = String::new();
                let mut part = first;
                loop {
                    if let Some((before, after)) = part.split_once(tag) {
                        body.push_str(before);
                        tail = after.to_string();
                        break;
                    }
                    body.push_str(part);
                    if let Some(x) = lines.next() {
                        body.push('\n');
                        part = x
                    } else {
                        self.out.partial = true;
                        break;
                    }
                }
                Frame::NONE
                    .fill(field_color())
                    .inner_margin(10)
                    .corner_radius(8)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        if tag == "{quote}" {
                            for s in body.trim().lines() {
                                self.inline(ui, s)
                            }
                        } else {
                            ui.monospace(body.trim_matches('\n'));
                        }
                    });
                if !tail.is_empty() {
                    self.inline(ui, &tail)
                }
            } else if line.starts_with('|') {
                let mut rows = vec![line];
                while let Some(next) = lines.next_if(|v| v.trim_start().starts_with('|')) {
                    rows.push(next.trim())
                }
                let width = ui.available_width();
                let n = rows
                    .iter()
                    .map(|r| {
                        r.trim_matches('|')
                            .split(if r.starts_with("||") { "||" } else { "|" })
                            .count()
                    })
                    .max()
                    .unwrap_or(1);
                if n > 16 || rows.len() > 250 {
                    self.out.partial = true;
                    ui.label(small(self.lang.t(
                        "Большая таблица доступна в Jira",
                        "Open large table in Jira",
                    )));
                    continue;
                }
                for row in rows {
                    let head = row.starts_with("||");
                    let cells = row.trim_matches('|').split(if head { "||" } else { "|" });
                    Frame::NONE
                        .fill(if head {
                            field_color()
                        } else {
                            line_color().gamma_multiply(0.25)
                        })
                        .inner_margin(6)
                        .corner_radius(4)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let draw = |ui: &mut Ui| {
                                for cell in cells {
                                    ui.vertical(|ui| {
                                        if n as f32 * 95. < width {
                                            ui.set_width(((width - 16.) / n as f32 - 9.).max(40.))
                                        }
                                        self.inline(ui, cell.trim());
                                    });
                                }
                            };
                            if n as f32 * 95. < width {
                                ui.horizontal_top(draw);
                            } else {
                                draw(ui)
                            }
                        });
                }
            } else if line.starts_with("----") {
                ui.separator();
            } else if let Some(x) = line.strip_prefix("bq. ") {
                Frame::NONE
                    .fill(field_color())
                    .inner_margin(9)
                    .corner_radius(7)
                    .show(ui, |ui| self.inline(ui, x));
            } else if line.as_bytes().first() == Some(&b'h')
                && line.as_bytes().get(1).is_some_and(u8::is_ascii_digit)
                && line.get(2..4) == Some(". ")
            {
                ui.label(title(&line[4..], 16.));
            } else if let Some((prefix, body)) = line.split_once(' ')
                && prefix.chars().all(|c| matches!(c, '*' | '#' | '-'))
            {
                let mark = if prefix.ends_with('#') {
                    number += 1;
                    format!("{number}.")
                } else {
                    "•".to_string()
                };
                ui.horizontal_top(|ui| {
                    ui.add_space((prefix.len().min(6) - 1) as f32 * 10.);
                    ui.colored_label(acc_color(), mark);
                    ui.vertical(|ui| self.inline(ui, body));
                });
            } else {
                number = 0;
                self.inline(ui, line)
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn safe_wiki() {
        assert!(!safe_url("javascript:alert(1)"));
        assert!(!safe_url("https://name:pass@example.org"));
        assert_eq!(
            tokens("[~alex] *text* DEMO-3"),
            vec![
                Token::User("alex"),
                Token::Text(" "),
                Token::Styled('*', "text"),
                Token::Text(" "),
                Token::Issue("DEMO-3")
            ]
        );
        assert_eq!(
            tokens("!test.png|thumbnail! [^log.txt]"),
            vec![
                Token::File("test.png"),
                Token::Text(" "),
                Token::File("log.txt")
            ]
        );
        assert!(matches!(
            tokens("[click|javascript:do()]")[0],
            Token::Unknown(_)
        ));
    }
}
