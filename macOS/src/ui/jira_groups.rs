//! Derived view of the current user's confirmed Mattermost contacts.
//! No Jira data or folded groups are written to the profile.
use super::*;
use matterflow::jira::{Board, Config, Issue};
use std::sync::{Arc, Weak};

pub(super) const HEADER: f32 = 28.;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Role {
    Author,
    User,
    Both,
    Mixed,
}
impl Role {
    fn title(self, l: Lang) -> &'static str {
        match self {
            Self::Author => l.t("Автор", "Reporter"),
            Self::User => "User",
            Self::Both => l.t("Автор и User", "Reporter and User"),
            Self::Mixed => "",
        }
    }
}
fn assignments(item: &Issue, cfg: &Config, known: &HashMap<String, usize>) -> Vec<(usize, Role)> {
    let mut people = std::collections::BTreeMap::new();
    if cfg.use_reporter()
        && let Some(&i) = known.get(&cfg.login(&item.author.login))
    {
        people.insert(i, Role::Author);
    }
    if cfg.use_users() {
        for u in &item.users {
            if let Some(&i) = known.get(&cfg.login(&u.login)) {
                people
                    .entry(i)
                    .and_modify(|r| {
                        if *r == Role::Author {
                            *r = Role::Both
                        }
                    })
                    .or_insert(Role::User);
            }
        }
    }
    people.into_iter().collect()
}
struct Entry {
    index: usize,
    roles: Vec<Role>,
}
struct Group {
    id: Id,
    rows: Vec<Entry>,
    members: Vec<usize>,
}
fn activity(item: &Issue) -> i64 {
    item.when.max(item.born)
}
fn collect(board: &Board, cfg: &Config, users: &[&User]) -> Vec<Group> {
    let known: HashMap<_, _> = users
        .iter()
        .enumerate()
        .map(|(i, u)| (u.username.to_ascii_lowercase(), i))
        .collect();
    let mut sets = HashMap::<Vec<usize>, Vec<Entry>>::new();
    for (index, item) in board.items.iter().enumerate() {
        if item.done {
            continue;
        }
        let parts = assignments(item, cfg, &known);
        if parts.is_empty() {
            continue;
        }
        let (members, roles) = parts.into_iter().unzip();
        sets.entry(members)
            .or_default()
            .push(Entry { index, roles });
    }
    let order = |entry: &Entry| {
        let item = &board.items[entry.index];
        (std::cmp::Reverse(activity(item)), item.key.as_str())
    };
    let mut groups = Vec::with_capacity(sets.len());
    for (members, mut rows) in sets {
        let mut ids = members
            .iter()
            .map(|&i| users[i].id.as_str())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        let id = Id::new(("jira-participants", ids));
        rows.sort_unstable_by_key(order);
        groups.push(Group { id, rows, members });
    }
    groups.sort_unstable_by_key(|g| order(&g.rows[0]));
    groups
}
#[derive(Clone, Copy)]
enum Kind {
    Header,
    Member(usize, Role),
}
struct Line {
    group: usize,
    kind: Kind,
    top: f32,
}
#[derive(Default)]
pub(super) struct Layout {
    board: Weak<Board>,
    roster: Option<Id>,
    groups: Vec<Group>,
    lines: Vec<Line>,
    height: f32,
    pub(super) dirty: bool,
    memberships: HashMap<usize, Vec<Id>>,
    row_height: f32,
    anchors: Vec<(Id, f32)>,
}
impl Layout {
    pub(super) fn refresh(
        &mut self,
        board: &Arc<Board>,
        cfg: &Config,
        users: &[&User],
        folded: &mut HashSet<Id>,
        height: f32,
        pinned:usize,
    ) -> Option<f32> {
        let roster = Id::new((pinned,
            users
                .iter()
                .map(|u| (&u.id, &u.username))
                .collect::<Vec<_>>(),
        ));
        if self.board.as_ptr() != Arc::as_ptr(board) || self.roster != Some(roster) {
            self.groups = collect(board, cfg, users);
            // Members follow the roster order. Keep issues intact and rank
            // groups by their first pinned participant, then issue activity.
            if pinned>0 {self.groups.sort_by_key(|g|g.members.first().copied().unwrap_or(pinned).min(pinned));}
            self.board = Arc::downgrade(board);
            self.roster = Some(roster);
            self.dirty = true;
            if !folded.is_empty() {
                let present = self.groups.iter().map(|g| g.id).collect::<HashSet<_>>();
                folded.retain(|id| present.contains(id));
            }
        }
        if !self.dirty && self.row_height == height {
            return None;
        }
        self.row_height = height;
        self.dirty = false;
        self.lines.clear();
        self.memberships.clear();
        let mut y = 0.;
        let mut offsets = [None; 3];
        for (group, g) in self.groups.iter().enumerate() {
            for (slot, (id, delta)) in offsets.iter_mut().zip(&self.anchors) {
                if *id == g.id {
                    *slot = Some((y + delta).max(0.));
                }
            }
            self.lines.push(Line {
                group,
                kind: Kind::Header,
                top: y,
            });
            y += HEADER;
            if folded.contains(&g.id) {
                continue;
            }
            for (ix, &pos) in g.members.iter().enumerate() {
                self.memberships.entry(pos).or_default().push(g.id);
                let first = g.rows[0].roles[ix];
                let role = if g.rows.iter().all(|e| e.roles[ix] == first) {
                    first
                } else {
                    Role::Mixed
                };
                self.lines.push(Line {
                    group,
                    kind: Kind::Member(pos, role),
                    top: y,
                });
                y += height;
            }
        }
        self.height = y;
        offsets.into_iter().flatten().next()
    }
    pub(super) fn anchor(&mut self, y: f32) {
        self.anchors.clear();
        if y <= 0. {
            return;
        }
        let top = self.lines.partition_point(|r| r.top <= y).saturating_sub(1);
        let Some(row) = self.lines.get(top) else {
            return;
        };
        let first = self.lines.partition_point(|r| r.group < row.group);
        for r in &self.lines[first..] {
            if matches!(r.kind, Kind::Header) {
                self.anchors.push((self.groups[r.group].id, y - r.top));
                if self.anchors.len() == 3 {
                    break;
                }
            }
        }
    }
    pub(super) fn active_group(&self, pos: usize, preferred: Option<Id>) -> Option<Id> {
        let list = self.memberships.get(&pos)?;
        preferred
            .filter(|id| list.contains(id))
            .or_else(|| list.first().copied())
    }
    pub(super) fn member(&self, line: usize, l: Lang) -> Option<(usize, &'static str, Id)> {
        let line = &self.lines[line];
        match line.kind {
            Kind::Header => None,
            Kind::Member(i, role) => Some((i, role.title(l), self.groups[line.group].id)),
        }
    }
    pub(super) fn header(
        &self,
        ui: &mut Ui,
        pos: usize,
        b: &Board,
        cfg: &Config,
        users: &[&User],
        folded: &mut HashSet<Id>,
        manager: &jira::Manager,
        l: Lang,
    ) -> bool {
        let g = &self.groups[self.lines[pos].group];
        let issue = &b.items[g.rows[0].index];
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER), Sense::hover());
        let key_font = semibold(13.);
        let measure = |s: &str| {
            ui.painter()
                .layout_no_wrap(s.to_owned(), key_font.clone(), acc_color())
                .size()
                .x
        };
        let extra = format!("+{}", g.rows.len() - 1);
        let more = if g.rows.len() > 1 {
            measure(&extra) + 17.
        } else {
            0.
        };
        let left = r.left() + 8.;
        let width = (measure(&issue.key) + 9.).min((r.width() - more - 50.).max(12.));
        let key = Rect::from_min_size(pos2(left, r.top()), vec2(width, HEADER));
        let id = ui.id().with(g.id);
        let open = ui
            .interact(key, id.with(("open", &issue.key)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{} · {}", issue.key, issue.summary));
        let a = motion::level(ui.ctx(), open.id, open.hovered(), false);
        truncated(
            ui,
            key.left_center() + vec2(4., 0.),
            &issue.key,
            key_font,
            acc_color().gamma_multiply(0.86 + a * 0.14),
            width - 6.,
        );
        if open.clicked() {
            manager.jump_issue(&issue.key);
            ui.ctx().request_repaint();
        }
        if more > 0. {
            let area = Rect::from_min_size(key.right_top(), vec2(more, HEADER));
            let btn = ui
                .interact(area, id.with("more"), Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            let k = motion::level(ui.ctx(), btn.id, btn.hovered(), false);
            ui.painter().rect_filled(
                area.shrink2(vec2(1., 4.)),
                6,
                acc_color().gamma_multiply(0.09 + 0.1 * k),
            );
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                &extra,
                semibold(12.),
                acc_color(),
            );
            Popup::menu(&btn)
                .id(id.with("issues"))
                .show(|ui| menu(ui, g, b, cfg, users, manager, l));
        }
        let zone = Rect::from_min_max(pos2(key.right() + more, r.top()), r.max);
        let toggle = ui
            .interact(zone, id.with("fold"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(&issue.summary);
        let k = motion::level(ui.ctx(), toggle.id, toggle.hovered(), false);
        if zone.width() > 50. {
            ui.painter().hline(
                zone.left() + 8. ..=zone.right() - 34.,
                zone.center().y,
                Stroke::new(1_f32, dim_color().gamma_multiply(0.18 + k * 0.12)),
            );
        }
        mark(
            ui,
            r.right_center() - vec2(17., 0.),
            if folded.contains(&g.id) {
                "chevron-right"
            } else {
                "chevron-down"
            },
            15.,
            if toggle.hovered() {
                acc_color()
            } else {
                dim_color()
            },
        );
        if toggle.clicked() {
            if !folded.remove(&g.id) {
                folded.insert(g.id);
            }
            ui.ctx().request_repaint();
            return true;
        }
        false
    }
}

pub(super) fn show<R>(
    layout: Option<&Layout>,
    area: ScrollArea,
    ui: &mut Ui,
    h: f32,
    n: usize,
    draw: impl FnOnce(&mut Ui, std::ops::Range<usize>) -> R,
) -> egui::scroll_area::ScrollAreaOutput<R> {
    let Some(layout) = layout else {
        return area.show_rows(ui, h, n, draw);
    };
    area.show_viewport(ui, |ui, v| {
        ui.set_height(layout.height);
        let start = layout
            .lines
            .partition_point(|row| row.top <= v.top())
            .saturating_sub(1);
        let end = layout
            .lines
            .partition_point(|row| row.top < v.bottom())
            .max(start);
        let top = layout.lines.get(start).map_or(0., |r| r.top);
        let mut rect = ui.max_rect();
        rect.min.y += top;
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.skip_ahead_auto_ids(start);
            draw(ui, start..end)
        })
        .inner
    })
}

fn menu(
    ui: &mut Ui,
    g: &Group,
    b: &Board,
    cfg: &Config,
    users: &[&User],
    manager: &jira::Manager,
    l: Lang,
) {
    let screen = ui.ctx().content_rect();
    ui.set_width((screen.width() - 48.).clamp(195., 354.));
    ui.spacing_mut().item_spacing.y = 0.;
    ScrollArea::vertical()
        .id_salt(g.id)
        .max_height((screen.height() * 0.62).min(375.))
        .show_rows(ui, 76., g.rows.len(), |ui, range| {
            for i in range {
                let entry = &g.rows[i];
                let item = &b.items[entry.index];
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 76.), Sense::hover());
                let left = r.left() + 8.;
                let go = ui
                    .interact(
                        Rect::from_min_max(r.min, pos2(r.right() - 64., r.bottom())),
                        ui.id().with(("go", &item.key)),
                        Sense::click(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand);
                if go.hovered() {
                    ui.painter().rect_filled(r.shrink(1.), 6, field_color());
                }
                if i > 0 {
                    ui.painter().hline(
                        r.left() + 6. ..=r.right() - 6.,
                        r.top(),
                        Stroke::new(1_f32, dim_color().gamma_multiply(0.18)),
                    );
                }
                let free = (r.width() - 78.).max(60.);
                let key_w = ui
                    .painter()
                    .layout_no_wrap(item.key.clone(), semibold(13.), acc_color())
                    .size()
                    .x
                    .min(free * 0.64);
                truncated(
                    ui,
                    pos2(left, r.top() + 16.),
                    &item.key,
                    semibold(13.),
                    acc_color(),
                    key_w + 2.,
                );
                truncated(
                    ui,
                    pos2(left + key_w + 10., r.top() + 16.),
                    &item.state,
                    font(12.),
                    jira::page::state_color(item),
                    free - key_w - 10.,
                );
                truncated(
                    ui,
                    pos2(left, r.top() + 38.),
                    &item.summary,
                    font(14.),
                    txt_color(),
                    r.width() - 76.,
                );
                let roles = entry
                    .roles
                    .iter()
                    .zip(&g.members)
                    .map(|(&role, &j)| format!("{} · {}", users[j].title(), role.title(l)))
                    .collect::<Vec<_>>()
                    .join("   /   ");
                truncated(
                    ui,
                    pos2(left, r.top() + 59.),
                    &roles,
                    font(12.),
                    dim_color(),
                    r.width() - 76.,
                );
                if go
                    .on_hover_ui(|ui| {
                        ui.set_max_width(360.);
                        ui.label(format!("{} · {}", item.key, item.state));
                        ui.label(&item.summary);
                        ui.label(small(roles));
                    })
                    .clicked()
                {
                    manager.jump_issue(&item.key);
                    ui.close();
                }
                let mut tools = ui.new_child(
                    UiBuilder::new()
                        .id_salt(&item.key)
                        .max_rect(Rect::from_min_size(
                            r.right_center() - vec2(62., 14.),
                            vec2(60., 28.),
                        ))
                        .layout(egui::Layout::left_to_right(Align::Center)),
                );
                tools.spacing_mut().item_spacing.x = 1.;
                if tool(
                    &mut tools,
                    "external-link",
                    l.t("Открыть в браузере", "Open in browser"),
                    28.,
                )
                .clicked()
                {
                    ui.ctx().open_url(OpenUrl::new_tab(cfg.url(&item.key)));
                    ui.close()
                }
                if tool(
                    &mut tools,
                    "link",
                    l.t("Скопировать ссылку", "Copy link"),
                    28.,
                )
                .clicked()
                {
                    ui.ctx().copy_text(cfg.url(&item.key));
                    ui.close()
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use matterflow::jira::{Match, Person};
    fn item(n: i64, author: &str, users: &[&str]) -> Issue {
        let who = |s: &str| Person {
            login: s.into(),
            ..Default::default()
        };
        Issue {
            key: format!("DEMO-{n}"),
            author: who(author),
            users: users.iter().map(|u| who(u)).collect(),
            when: n,
            selection: Match::Found,
            reporter_present: true,
            ..Default::default()
        }
    }
    #[test]
    fn jira_group_changes_and_roles() {
        let mut cfg = Config::default();
        cfg.map.insert("jira.a".into(), "a".into());
        let a = User {
            id: "1".into(),
            username: "a".into(),
            ..Default::default()
        };
        let b = User {
            id: "2".into(),
            username: "b".into(),
            ..Default::default()
        };
        let people = [&a, &b];
        let mut board = Board {
            items: vec![
                item(1, "jira.a", &["a", "a"]),
                item(5, "a", &[]),
                item(4, "unknown", &["a"]),
                item(3, "a", &["unknown"]),
                item(2, "a", &["a", "b"]),
                item(6, "b", &["a"]),
                item(7, "unknown", &[]),
            ],
            ..Default::default()
        };
        board.reindex(&cfg);
        let mut board = Arc::new(board);
        let mut l = Layout::default();
        let mut closed = HashSet::new();
        l.refresh(&board, &cfg, &people, &mut closed, 65.,0);
        assert_eq!(l.groups.len(), 2);
        assert_eq!(l.groups[0].members, [0, 1]);
        assert_eq!(l.groups[1].rows.len(), 4);
        assert_eq!(l.groups[1].rows[0].index, 1);
        assert_eq!(l.groups[1].rows[3].roles, [Role::Both]);
        assert!(matches!(l.lines[4].kind, Kind::Member(0, Role::Mixed)));
        let id = l.groups[1].id;
        assert_eq!(l.active_group(0, Some(id)), Some(id));
        l.anchor(l.lines[3].top + 6.);
        let mut old = Arc::try_unwrap(board).ok().unwrap();
        old.items[1].done = true;
        old.items[0].when = 20;
        old.items.retain(|v| v.key != "DEMO-3");
        old.reindex(&cfg);
        board = Arc::new(old);
        assert_eq!(l.refresh(&board, &cfg, &people, &mut closed, 65.,0), Some(6.));
        assert_eq!(l.groups[0].rows.len(), 2);
        closed.insert(id);
        l.dirty = true;
        l.refresh(&board, &cfg, &people, &mut closed, 65.,0);
        assert_ne!(l.active_group(0, Some(id)), Some(id));
        let mut old = Arc::try_unwrap(board).ok().unwrap();
        old.items[1].done = false;
        old.items[1].users.push(Person {
            login: "b".into(),
            ..Default::default()
        });
        let groups = collect(&old, &cfg, &people);
        assert_eq!(groups[1].rows.len(), 3);
        let missing = Board {
            items: vec![Issue {
                key: "DEMO-1".into(),
                selection: Match::Missing,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(!missing.complete_after(&old));
        let mut pref = Prefs::default();
        pref.add_jira();
        assert!(pref.grouped());
        pref.jira_by_issue = Some(false);
        let pref: Prefs = serde_json::from_slice(&serde_json::to_vec(&pref).unwrap()).unwrap();
        assert!(!pref.grouped());
    }
}
