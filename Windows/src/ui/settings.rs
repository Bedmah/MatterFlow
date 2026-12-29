use super::*;

fn event_labels(l:Lang)->[&'static str;3]{
    [l.t("Показывать все","Show all"),l.t("Скрыть изменения состава","Hide membership changes"),l.t("Скрыть все","Hide all")]
}
fn event_options(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    ui.set_width(234.);
    ui.label(small(l.t("Во всех чатах","Across all chats")));
    for (i,label) in event_labels(l).into_iter().enumerate(){
        let selected=if *all{2}else{usize::from(*joins)};
        if kit::choice(ui,i==selected,label).clicked(){
            *all=i==2;
            *joins=i==1;
            ui.ctx().request_repaint();
            ui.close();
        }
    }
}
pub(super) fn event_menu(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    kit::submenu(ui,"eye-off",l.t("Служебные сообщения","Service messages"),|ui|event_options(ui,joins,all,l));
}
fn event_setting(ui:&mut Ui, joins:&mut bool, all:&mut bool,l:Lang){
    ui.horizontal_wrapped(|ui|{
        ui.label(l.t("Служебные сообщения","Service messages"));
        let i=if *all{2}else{usize::from(*joins)};
        ComboBox::from_id_salt("notice_visibility").selected_text(event_labels(l)[i])
            .show_ui(ui,|ui|event_options(ui,joins,all,l));
    });
}


fn deferred_zoom(ui:&mut Ui, current:&mut i32)->Response{
    let id=ui.id().with(("zoom-draft",ui.ctx().viewport_id()));
    let frame=ui.ctx().cumulative_frame_nr();
    let draft=ui.data_mut(|d|d.remove_temp::<(u64,i32)>(id))
        .filter(|(stamp,_)|stamp.saturating_add(1)>=frame);
    let mut value=draft.map_or(*current,|(_,v)|v);
    let r=ui.add(Slider::new(&mut value,60..=200).step_by(5.).suffix("%"));
    let (down,released,focus)=ui.input(|i|(i.pointer.primary_down(),i.pointer.primary_released(),i.focused));
    if focus && down && (r.changed() || draft.is_some() || r.is_pointer_button_down_on()){
        ui.data_mut(|d|d.insert_temp(id,(frame,value)));
    }else if focus && (r.changed() || draft.is_some() && released){
        *current=value;
    }
    r
}

// The preview is local and never displays real names or messages.
fn sample(ui: &mut Ui, l: Lang, classic: bool, flat: bool, quotes: bool) {
    let t = |a, b| l.t(a, b);

    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(r, 12, bg_color());
    let left = r.left() + 14.;
    let right = r.right() - 14.;
    let top = r.top() + 12.;

    let question = t("Во сколько встреча?", "What time is the meeting?");
    let answer = t("В 11:00. До встречи!", "At 11:00. See you there!");
    if !classic {
        painter.rect_filled(
            place(left, top, 186., 32.),
            CornerRadius {
                sw: 3,
                ..CornerRadius::same(12)
            },
            feed::incoming(),
        );
    }
    text(
        ui,
        pos2(left + 10., top + 16.),
        question,
        font(14.),
        txt_color(),
    );
    let x = if classic { left } else { right - 196. };
    let y = top + 40.;
    if !classic {
        painter.rect_filled(
            place(x, y, 196., 54.),
            CornerRadius {
                se: 3,
                ..CornerRadius::same(12)
            },
            feed::outgoing(),
        );
    }
    if flat && quotes {
        painter.rect_filled(place(x + 10., y + 7., 3., 15.), 2, acc_color());
        text(
            ui,
            pos2(x + 19., y + 14.),
            question,
            semibold(12.),
            acc_color(),
        );
    } else if !quotes {
        text(
            ui,
            pos2(x + 10., y + 14.),
            "…/pl/8f9c2e…",
            font(12.),
            acc_color(),
        );
    } else {
        mark(
            ui,
            pos2(x + 18., y + 15.),
            "messages-square",
            14.,
            acc_color(),
        );
        text(
            ui,
            pos2(x + 33., y + 14.),
            t("1 ответ", "1 reply"),
            semibold(12.),
            acc_color(),
        );
    }
    text(ui, pos2(x + 10., y + 36.), answer, font(14.), txt_color());
    ui.add_space(4.);
}
fn chat_choices(ui: &mut Ui, s: &mut Controller, cfg: &mut services::Prefs, l: Lang) {
    let t = |a, b| l.t(a, b);
    let mut flat = s.chat.inline_dm;
    kit::setting(
        ui,
        "messages-square",
        t("Личные сообщения без обсуждений", "Inline replies in DMs"),
        t(
            "Ответы остаются в личной переписке",
            "Replies stay in the conversation",
        ),
        &mut flat,
    );
    if flat != s.chat.inline_dm {
        let key = s.chat.dm_scope.clone();
        cfg.flat_chosen.insert(key.clone());
        if flat {
            cfg.flat_dms.insert(key);
        } else {
            cfg.flat_dms.remove(&key);
        }
        s.set_inline_dm(flat)
    }
    kit::setting(
        ui,
        "layout-grid",
        t(
            "Классический вид без пузырьков",
            "Classic view without bubbles",
        ),
        "",
        &mut cfg.classic,
    );
    kit::setting(
        ui,
        "quote",
        t("Ссылки на сообщения как цитаты", "Message links as quotes"),
        t(
            "Нажмите на цитату, чтобы перейти к оригиналу",
            "Click a quote to see the original",
        ),
        &mut cfg.link_cards,
    );
    kit::setting(
        ui,
        "image",
        t(
            "Масштабировать фото колёсиком",
            "Zoom photos with the mouse wheel",
        ),
        t(
            "Без Ctrl. Для перелистывания используйте стрелки",
            "Without Ctrl. Use the arrow keys to browse",
        ),
        &mut cfg.wheel_zoom,
    );
    sample(ui, l, cfg.classic, flat, cfg.link_cards);
}
use services::Page;
#[derive(Clone,Copy,PartialEq)]
struct NameOptions {
    rules: matterflow::model::NameRules,
    transliterate: bool,
    names: u8,
}
impl NameOptions {
    fn from_cfg(cfg:&services::Prefs)->Self {
        Self{rules:cfg.rules_for_display(),transliterate:cfg.transliterate,names:cfg.names}
    }
    fn save(self,cfg:&mut services::Prefs){
        cfg.ad.hide_names=!self.rules.directory;
        cfg.name_rules=self.rules;
        cfg.transliterate=self.transliterate;
        cfg.names=self.names;
    }
}
fn reorder_sources(order:&mut [u8;3],from:usize,to:usize) {
    if to>from{order[from..=to].rotate_left(1)}
    else if from>to{order[to..=from].rotate_right(1)}
}
fn name_sources(ui:&mut Ui,cfg:&mut NameOptions,l:Lang,active:bool,restricted:bool,quick:bool){
    let t=|a,b|l.t(a,b);
    let mut rules=cfg.rules;
    ui.label(small(if quick{t("Перетащите источники в порядке приоритета.","Drag the preferred source to the top.")}
        else{t("Перетащите нужный источник выше. Ручное имя всегда в приоритете.","Drag to reorder sources. A manual name takes priority.")}));
    if restricted{ui.label(small(t("Отображение имён ограничено настройками сервера.","Name display is restricted by the server.")));}
    ui.add_space(3.);
    let height=if quick{45.}else{50.};
    let pitch=height+4.;
    let (area,_)=ui.allocate_exact_size(vec2(ui.available_width(),pitch*3.-4.),Sense::hover());
    #[cfg(test)]
    ui.ctx().data_mut(|d|d.insert_temp(Id::new("qa_source_area"),area));
    let row=|i:usize| Rect::from_min_size(area.min+vec2(0.,pitch*i as f32),vec2(area.width(),height));
    let arrows=area.width()>=354.;
    let mut order=rules.order;
    let mut held=None;
    let mut move_to=None;
    let pointer=ui.input(|i|i.pointer.interact_pos());
    let escape=ui.ctx().dragged_id().or_else(||ui.ctx().drag_stopped_id()).is_some_and(|id|order.iter().any(|key|id==ui.id().with(("name-source",*key)))) &&
        ui.input_mut(|i|i.consume_key(Modifiers::NONE,Key::Escape));
    if escape{ui.ctx().stop_dragging();}
    for (i,key) in rules.order.into_iter().enumerate(){
        let mut hit=row(i);
        hit.max.x-=if arrows{116.}else{56.};
        let drag=ui.interact(hit,ui.id().with(("name-source",key)),Sense::drag()).on_hover_cursor(CursorIcon::Grab);
        if !escape && (drag.dragged_by(PointerButton::Primary)||drag.drag_stopped_by(PointerButton::Primary)) && let Some(p)=pointer {
            let from=ui.input(|i|i.pointer.press_origin()).unwrap_or(p);
            let center=(row(i).center().y+p.y-from.y).clamp(row(0).center().y,row(2).center().y);
            let target=(((p.y-area.top())/pitch).floor() as usize).min(2);
            if drag.drag_stopped_by(PointerButton::Primary){
                if area.expand(10.).contains(p){move_to=Some((i,target));}
            }else{
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                reorder_sources(&mut order,i,target);
                held=Some((key,center));
                ui.painter().rect_filled(row(target),9,acc_color().gamma_multiply(0.13));
                ui.painter().rect_stroke(row(target),9,Stroke::new(1_f32,acc_color()),StrokeKind::Inside);
            }
        }
    }
    let mut indices=[0,1,2];
    if let Some((key,_))=held{indices.sort_by_key(|i|order[*i]==key);}
    for i in indices{
        let key=order[i];
        let (label,hint,on)=match key {
            0=>("Active Directory",if active{t("Из справочника","Directory")}else{t("Если подключён","When connected")},rules.directory),
            1=>(t("Локальная кириллица","Local Cyrillic"),t("На устройстве, без AD","On device, no AD"),cfg.transliterate),
            _=>("Mattermost",t("Исходное имя","Original name"),true)
        };
        let mut r=row(i);
        let lifting=held.filter(|(k,_)|*k==key);
        if let Some((_,y))=lifting{
            r=r.translate(vec2(0.,y-r.center().y));
            ui.painter().rect_filled(r.translate(vec2(0.,3.)),10,Color32::from_black_alpha(42));
        }
        let hot=held.is_none()&&ui.rect_contains_pointer(r);
        ui.painter().rect_filled(r,10,if lifting.is_some(){selected_color()}else if hot{motion::mix(field_color(),acc_color(),0.08)}else{field_color()});
        let left=r.left_center();
        let ink=if on{txt_color()}else{dim_color()};
        for x in [12.,17.]{for y in [-5.,0.,5.]{ui.painter().circle_filled(left+vec2(x,y),1.25,dim_color());}}
        let right=r.right_center();
        let w=(r.width()-if arrows{151.}else{93.}).max(22.);
        truncated(ui,left+vec2(32.,-9.),label,semibold(14.),ink,w);
        truncated(ui,left+vec2(32.,10.),hint,font(12.),dim_color(),w);
        if arrows && held.is_none(){
            for (x,delta,icon,desc) in [(96.,-1isize,"chevron-up",t("Выше","Up")),(68.,1,"chevron-down",t("Ниже","Down"))] {
                let at=right-vec2(x,0.);
                let j=i as isize+delta;
                if (0..3).contains(&j){
                    let b=ui.interact(Rect::from_center_size(at,vec2(27.,36.)),ui.id().with(("prio",key,delta)),Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
                    if b.hovered(){ui.painter().rect_filled(b.rect,8,selected_color());}
                    mark(ui,at,icon,16.,if b.hovered(){acc_color()}else{dim_color()});
                    if b.on_hover_text(desc).clicked(){move_to=Some((i,j as usize));}
                }
            }
        }
        if key==2{mark(ui,right-vec2(29.,0.),"check",16.,acc_color());}
        else {
            let mut u=ui.new_child(UiBuilder::new().id_salt(("source",key)).max_rect(Rect::from_center_size(right-vec2(29.,0.),vec2(38.,32.))).layout(Layout::left_to_right(Align::Center)));
            if kit::switch(&mut u,on).clicked() && held.is_none(){if key==0{rules.directory=!on}else{cfg.transliterate=!on}}
        }
    }
    if let Some((from,to))=move_to{reorder_sources(&mut rules.order,from,to);ui.ctx().request_repaint();}
    if rules.order[0]==2{ui.label(small(t("При наличии имени в Mattermost замена не потребуется.","A Mattermost name will be used whenever present.")));}
    if cfg.transliterate {
        ui.label(small(if rules.force{t("Незнакомые имена тоже преобразуются. Возможны ошибки.","Includes unfamiliar names. Spelling may be incorrect. Check the original in the profile.")}
        else{t("Возможны ошибки. Оригинал доступен в профиле.","Spelling may differ. Check the original in the profile.")}));
        if !quick {ui.collapsing(t("Проверить написание","Try a name"),|ui|{
            kit::toggle(ui,&mut rules.force,t("Преобразовывать и незнакомые имена","Also convert unfamiliar names"));
            let id=ui.id().with("local-preview");
            let mut input=ui.ctx().data(|d|d.get_temp::<String>(id)).unwrap_or_else(||"Alexey Petrov".into());
            if ui.add(TextEdit::singleline(&mut input).char_limit(120).desired_width(f32::INFINITY)).changed(){
                ui.ctx().data_mut(|d|d.insert_temp(id,input.clone()));
            }
            ui.label(title(localized_name(&input,"",rules.force).unwrap_or(input),15.));
        });}
    }
    cfg.rules=rules;
    let labels=[t("Согласно Mattermost","Server default"),t("Имя и фамилия","Full name"),t("Никнейм","Nickname"),t("Логин","Username")];
    ui.horizontal_wrapped(|ui|{
        ui.label(small(t("Отображение","Display")));
        egui::ComboBox::from_id_salt("mm-name-style").selected_text(labels[cfg.names.min(3) as usize]).show_ui(ui,|ui|{
            for (i,label) in labels.into_iter().enumerate(){ui.selectable_value(&mut cfg.names,i as u8,label);}
        });
    });
    if cfg.names==3 || cfg.names==2{ui.label(small(t("Выбранный логин или никнейм заменяет ФИО.","The selected username or nickname overrides full names.")));}
}

include!("guide.rs");
pub(super) struct Setup {
    trial: Option<(std::time::Instant, u8)>,
    stamp: Option<String>,
    defer: bool,
    request: bool,
    draft: Option<Guide>,
    resume: Option<Page>,
}
struct Guide {
    language:Lang,
    employee_names:NameOptions,
    intro: Intro,
    skip_updates: bool,
    skipped:[bool;5],
    integration:usize,
    dismissed:[bool;2],
    animations:bool,
    wheel:bool,
    joins:bool,
    hide_events:bool,
    ctrl:bool,
    spell:spell::Options,
    quick:bool,
    recent:bool,
    standard:bool,
    page: Page,
    identity: String,
    scope: String,
    step: usize,
    folders_only: bool,
    light: bool,
    graphite:bool,graphite_tone:u8,
    compact: bool,
    classic: bool,
    flat: bool,
    quotes: bool,
    flags: [bool; 5],
    transfer_counts: bool,
    hide: bool,
    level: u8,
    sound: bool,
    manual: bool,
}
impl Setup {
    pub(super) fn integration(&self,id:usize)->bool{self.draft.as_ref().is_some_and(|g|g.step==3 && g.integration==id)}
    // The running trial signals startup first. Only NSIS commit writes this version's stamp.
    fn awaiting_commit(&mut self, ctx: &Context, read: impl FnOnce() -> Option<String>) -> bool {
        let Some((next, attempts)) = self.trial else { return false };
        let now = std::time::Instant::now();
        if now < next {
            ctx.request_repaint_after(next - now);
            return true;
        }
        let expected = concat!("update-", env!("CARGO_PKG_VERSION"));
        if read().as_deref() == Some(expected) {
            self.stamp = Some(expected.into());
            self.trial = None;
            return false;
        }
        if attempts >= 31 {
            self.trial = None; // A late commit will be picked up on the next launch.
        } else {
            let wait = std::time::Duration::from_millis(250);
            self.trial = Some((now + wait, attempts + 1));
            ctx.request_repaint_after(wait);
        }
        true
    }
    pub(super) fn load(restore: bool) -> Self {
        let defer = std::env::args_os()
            .skip(1)
            .any(|s| s == "--autostart" || s == "--open-uri");
        let trial = restore && std::env::args_os().nth(1).is_some_and(|s| s == "--updated");
        let stamp = if restore && !trial {
            protocol::install_stamp().filter(|s| !defer || s.starts_with("update-"))
        } else { None };
        Self {
            trial: trial.then(|| (std::time::Instant::now(), 0)),
            defer: defer && stamp.is_none(),
            stamp,
            request: false,
            draft: None,
            resume: None,
        }
    }
}
fn account_key(v: &Controller) -> String {
    if v.chat.dm_scope.is_empty() || v.chat.team.is_empty() {
        String::new()
    } else {
        format!("{}-{}-{}", v.slot, v.chat.dm_scope, v.chat.team)
    }
}
impl App {
    pub(super) fn initial_choices(&self) -> bool {
        self.setup.draft.is_some() || self.setup.request
    }
    fn guide_seed(&mut self, page: Page, manual: bool, folders_only: bool) -> Guide {
        let cfg = &self.dock.cfg;
        let v = self.dock.controller(&self.state, page);
        let scope = v.map_or_else(String::new, account_key);
        let identity = v.map_or_else(String::new, |v| v.chat.dm_scope.clone());
        let fallback = nav::Prefs::default();
        let pref = self.desktop.folders().get(&scope).unwrap_or(&fallback);
        let (recent, flags, transfer_counts, hide) = (
            pref.mode("all") == "recent", pref.guide_flags(), !pref.no_inbox_badge, pref.hide_filed,
        );
        Guide {
            language:self.lang,employee_names:NameOptions::from_cfg(cfg),
            skip_updates:cfg.skip_update_guide,
            intro:Intro::Full,skipped:[false;5],integration:0,dismissed:[false;2],
            animations:cfg.animations,wheel:cfg.wheel_zoom,joins:cfg.hide_joins,hide_events:cfg.hide_events,ctrl:cfg.ctrl_enter,
            spell:cfg.spell,quick:!cfg.hide_quick,recent,standard:false,
            page,
            identity,
            scope,
            manual,
            step: if folders_only{2}else{0},
            folders_only,
            light: self.light,graphite:cfg.graphite,graphite_tone:cfg.graphite_tone,
            compact: cfg.strip == 2,
            classic: cfg.classic,
            flat: v.filter(|v|!v.chat.dm_scope.is_empty()).map_or(cfg.flat_default,|v|cfg.inline_for(&v.chat.dm_scope)),
            quotes: cfg.link_cards,
            flags, transfer_counts, hide,
            level: cfg.level(false),
            sound: self.desktop.setup_audio(),
        }
    }
    #[cfg(test)]
    pub(super) fn qa_update_start(&mut self, ctx:&Context) {
        self.state.isolated=false;
        self.setup.stamp=Some(concat!("update-",env!("CARGO_PKG_VERSION")).into());
        self.setup_start(ctx);
        self.state.isolated=true;
    }
    #[cfg(test)]
    pub(super) fn qa_guide_page(&mut self, step:usize) { self.setup.draft.as_mut().unwrap().step=step; }
    #[cfg(test)]
    pub(super) fn qa_setup_start(&mut self,ctx:&Context){
        self.setup.request=true;
        self.setup_start(ctx)
    }
    pub(super) fn setup_start(&mut self, ctx: &Context) {
        if self.setup.draft.is_some() || self.desktop.hidden || self.pending_uri.is_some() {
            return;
        }
        if self.setup.awaiting_commit(ctx, protocol::install_stamp) { return; }
        let cfg = &self.dock.cfg;
        let page = self.dock.page;
        let queued = self
            .setup
            .stamp
            .as_ref()
            .is_some_and(|v| *v != cfg.setup_stamp);
        let manual = self.setup.request;
        let upgrade=queued && self.setup.stamp.as_deref().is_some_and(|s|s.starts_with("update-"));
        if upgrade && !manual && (cfg.skip_update_guide || cfg.news_seen==env!("CARGO_PKG_VERSION")) {
            if let Some(stamp) = self.setup.stamp.take() {
                self.dock.cfg.setup_stamp = stamp;
                self.dock.cfg.news_seen = env!("CARGO_PKG_VERSION").into();
                self.desktop.persist(&self.dock.cfg);
            }
            return;
        }
        let signed = self.dock.controller(&self.state, page).is_some_and(|s| {
            !account_key(s).is_empty()
                && cfg.deferred_folders && !cfg.chat_setup.contains(&s.chat.dm_scope)
                && matches!(s.chat.panel, Panel::Closed)
                && s.chat.extra.viewer.is_none()
                && s.chat.reminder.is_none()
                && s.chat.desk.dialog.is_none()
        });
        if !manual
            && (self.setup.defer
                || self.state.isolated
                || self.state.form.busy
                || self.nav.modal()
                || choices::showing(ctx, &self.state.chat)
                || (!queued && (!signed || cfg.setup_skip)))
        {
            return;
        }
        if page.web() {
            self.setup.resume = Some(page);
            self.dock.select(ctx, &mut self.state, Page::Settings);
        }
        let p = if page.web() || matches!(page,Page::Settings|Page::Jira) {
            self.dock
                .cfg
                .order
                .iter()
                .copied()
                .find(|p| {
                    self.dock
                        .controller(&self.state, *p)
                        .is_some_and(|s| s.api.is_some())
                })
                .or_else(|| {
                    self.dock.cfg.order.iter().copied().find(|p| {
                        p.web()
                            && !self.dock.cfg.mm
                            && self
                                .dock
                                .cfg
                                .accounts
                                .iter()
                                .any(|a| a.enabled && a.id == *p)
                    })
                })
                .unwrap_or(Page::Mattermost)
        } else {
            page
        };
        self.setup.draft = Some(self.guide_seed(
            p,
            manual,
            !manual && !queued && self.dock.cfg.deferred_folders && signed,
        ));
        if !manual && queued && let Some(g)=self.setup.draft.as_mut(){
            if upgrade {
                g.intro=Intro::News;
                if let Some(stamp) = self.setup.stamp.take() {
                    self.dock.cfg.setup_stamp = stamp;
                    self.dock.cfg.news_seen = env!("CARGO_PKG_VERSION").into();
                    self.desktop.persist(&self.dock.cfg);
                }
            }
            else if self.setup.stamp.as_deref().is_some_and(|s|s.starts_with("again-"))||!self.dock.cfg.setup_stamp.is_empty(){g.intro=Intro::Again;}
        }
        self.setup.request = false;
    }
    fn jira_folder_offer(&mut self,ctx:&Context){
        if !self.dock.jira.suggest_folder||self.desktop.hidden||self.dock.page.web(){return}
        let page=jira::owner(&self.state,&self.dock.cfg.jira);
        let Some(s)=self.dock.controller(&self.state,page).filter(|s|self.dock.jira.for_user(s).is_some())else{return};
        let key=account_key(s);if key.is_empty(){return}
        let pref=self.desktop.folders().entry(key).or_default();
        pref.enable_jira_default();
        self.dock.jira.suggest_folder=false;
        self.desktop.persist(&self.dock.cfg);
        ctx.request_repaint();
    }
    fn ad_offer(&mut self,ctx:&Context){
        let page=self.dock.page;
        if self.desktop.hidden||!matches!(page,Page::Mattermost|Page::Native(_))||self.dock.cfg.ad.enabled{return}
        let Some(ctrl)=self.dock.controller(&self.state,page)else{return};
        let key=ctrl.chat.dm_scope.clone();
        if key.is_empty()||ctrl.api.is_none()||!self.dock.cfg.chat_setup.contains(&key)||self.dock.cfg.ad_seen.contains(&key){return}
        let slot=ctrl.slot;
        let mut open=false;let mut skip=false;
        let result=kit::modal("ad-intro").show(ctx,|ui|{
            kit::sheet(ctx,ui,410.);
            ui.label(small("Дополнительно  ·  Active Directory"));
            ui.label(title("Привычные имена коллег",20.));
            ui.label("Показывайте ФИО и должность из справочника Windows в чатах и заявках Jira.");
            Frame::NONE.fill(ui.visuals().faint_bg_color).inner_margin(12).corner_radius(10).show(ui,|ui|{
                ui.set_width(ui.available_width());
                ui.label(small("Пример  ·  Ivan Ivanov"));
                ui.label(title("Иванов Иван",17.));
                ui.label(small("Инженер  ·  Отдел разработки"));
            });
            ui.label(small("Подключение необязательно. До включения в настройках запросов к домену не будет."));
            ui.add_space(6.);
            ui.horizontal_wrapped(|ui|{
                skip=ui.add(button("Пропустить")).clicked();
                open=ui.add(primary("Настроить")).clicked();
            });
        });
        if skip||open||result.should_close(){
            self.dock.cfg.ad_seen.insert(key.clone());
            if open{
                self.dock.cfg.ad.scope=key;self.dock.cfg.ad.slot=slot;
                self.dock.select(ctx,&mut self.state,Page::Settings);self.dock.settings_section=7;
            }
            self.desktop.persist(&self.dock.cfg)
        }
    }
    pub(super) fn first_chat(&mut self, ctx: &Context) {
        let Some(mut g) = self.setup.draft.take() else {
            if self.dock.jira.suggest_folder {self.jira_folder_offer(ctx);}else{self.ad_offer(ctx);}
            return;
        };
        let mut skip = false;
        let mut commit = false;
        let mut pick = None;
        let v = self.dock.controller(&self.state, g.page);
        if !g.scope.is_empty() && v.map_or_else(String::new, account_key) != g.scope {
            self.setup.resume = None;
            ctx.request_repaint();
            return;
        }
        if v.map_or_else(String::new, account_key) != g.scope {
            let tmp = self.guide_seed(g.page, g.manual, false);
            g.identity = tmp.identity;
            g.scope = tmp.scope;
            g.flags = tmp.flags;
            g.transfer_counts = tmp.transfer_counts;
            g.recent=tmp.recent;
            g.hide = tmp.hide;
            g.flat = tmp.flat;
        }
        let web = g.page.web();
        let active = !web && !g.scope.is_empty();
        if web && !matches!(g.step,0|4) {
            g.step = 4;
            g.folders_only = false;
        }
        let res=kit::modal("first_chat").show(ctx,|ui|{
            self.guide_ui(ctx,ui,&mut g,&mut pick,&mut skip,&mut commit,active);
        });
        if let Some(page)=pick{
            let tmp=self.guide_seed(page,g.manual,false);
            g.page=page;g.scope=tmp.scope;g.identity=tmp.identity;g.flags=tmp.flags;g.transfer_counts=tmp.transfer_counts;g.hide=tmp.hide;g.flat=tmp.flat;
            g.recent=tmp.recent;g.standard=false;
            if g.page.web() != web {g.step=0;g.skipped=[false;5];}
        }
        if !skip && !commit && !res.should_close() {
            self.setup.draft = Some(g);
            return;
        }
        let apply = commit && !skip && !res.should_close();
        if let Some(stamp) = self.setup.stamp.take() {
            if stamp.starts_with("update-"){self.dock.cfg.news_seen=env!("CARGO_PKG_VERSION").into();}
            self.dock.cfg.setup_stamp = stamp;
        }
        let update = g.intro == Intro::News;
        if update && !apply {
            if let Some(p) = self.setup.resume.take() { self.dock.select(ctx, &mut self.state, p); }
            return;
        }
        if update { self.dock.cfg.skip_update_guide = g.skip_updates; }
        let step=|i:usize|apply && !g.skipped[i] && (!g.folders_only||i==2||i==3);
        if !update && !g.manual && !web {
            self.dock.cfg.deferred_folders = !active && (step(2)||step(3));
            self.dock.cfg.setup_skip = !active && !apply;
        }
        if active {
            // Marking setup complete must not change the default for this identity.
            let flat=if step(1){g.flat}else{self.dock.cfg.inline_for(&g.identity)};
            let change_flat = !update || flat != self.dock.cfg.inline_for(&g.identity);
            if change_flat {
                if flat {
                    self.dock.cfg.flat_dms.insert(g.identity.clone());
                } else {
                    self.dock.cfg.flat_dms.remove(&g.identity);
                }
                if step(1) {
                    self.dock.cfg.flat_chosen.insert(g.identity.clone());
                    if let Some(s) = self.dock.controller_mut(&mut self.state, g.page) {
                        s.set_inline_dm(flat);
                    }
                }
            }
            if !update {
                self.dock.cfg.chat_setup.insert(g.identity.clone());
                self.dock.cfg.jira_seen.insert(g.identity.clone());
                self.dock.cfg.ad_seen.insert(g.identity.clone());
            }
            if step(2){
                let pref=self.desktop.folders().entry(g.scope).or_default();
                if g.flags != pref.guide_flags() {pref.apply_flags(g.flags);}
                pref.hide_filed=g.hide;
                if !g.flags[0]{pref.no_inbox_badge=!g.transfer_counts;}
                if g.recent && pref.mode("all")!="recent"{pref.use_recent();}
            }
            if step(0)&&g.standard && let Some(s)=self.dock.controller(&self.state,g.page){
                for key in [false,true].map(|light|wallpaper::scope(s,light)){
                self.dock.cfg.wallpapers.remove(&key);self.dock.cfg.local_overlays.remove(&key);}
            }
        }else if step(1)&&!web{self.dock.cfg.flat_default=g.flat;}
        let cfg=&mut self.dock.cfg;
        if step(0){
            self.light=g.light;cfg.graphite=g.graphite;cfg.graphite_tone=g.graphite_tone;cfg.animations=g.animations;
            if g.compact!=(cfg.strip==2){cfg.strip=if g.compact{2}else{0};}
            if !web{cfg.classic=g.classic;}
        }
        if !web && step(1){cfg.link_cards=g.quotes;cfg.wheel_zoom=g.wheel;cfg.hide_joins=g.joins;cfg.hide_events=g.hide_events;cfg.ctrl_enter=g.ctrl;}
        if !web && step(2) && g.level!=cfg.level(false){cfg.preview_mode=Some(g.level);cfg.private=g.level>=2;}
        if step(4){
            self.lang=g.language;
            if !web{
                cfg.spell=g.spell;cfg.hide_quick=!g.quick;
                if !update || g.employee_names != NameOptions::from_cfg(cfg) {g.employee_names.save(cfg);}
            }
        }
        let sound=if !web && step(2){g.sound}else{self.desktop.setup_audio()};
        self.desktop.finish_setup(&self.dock.cfg, self.light, sound,self.lang);
        let resume = self.setup.resume.take();
        if let Some(p) = if apply
            && resume.is_none() && g.page != self.dock.page
            && self.dock.cfg.order.contains(&g.page)
            && (!self.dock.welcome || active || g.page != Page::Mattermost)
        {
            Some(g.page)
        } else {
            resume
        } {
            self.dock.select(ctx, &mut self.state, p)
        }
        ctx.request_repaint();
    }
    pub(super) fn preferences(&mut self, ctx: &Context) {
        if std::mem::take(&mut self.state.chat.conveniences){self.settings_page=5;}
        if std::mem::take(&mut self.state.chat.quick.setup) {
            self.settings_page = 18;
        }
        if self.state.chat.extra.picker.as_deref() == Some("favorite/") {
            return;
        }
        if !matches!(self.state.chat.panel, Panel::Settings) {
            self.settings_page = 0;
            self.wall.cancel();
            return;
        }
        let s = &mut self.state;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let rows = [
            ("settings", t("Основные", "General")),
            ("layout-grid", t("Внешний вид", "Appearance")),
            (
                "folder-open",
                t("Папки и навигация", "Folders and navigation"),
            ),
            ("message-circle", t("Чаты", "Chats")),
            ("messages-square", t("Удобства", "Convenience")),
            ("bell", t("Уведомления и звуки", "Notifications and sounds")),
            ("users-round", t("Аккаунты", "Accounts")),
            (
                "panels-top-left",
                t("Подключённые сервисы", "Connected services"),
            ),
            ("lock", t("Конфиденциальность", "Privacy")),
            (
                "corner-down-left",
                t("Горячие клавиши", "Keyboard shortcuts"),
            ),
            ("sliders-horizontal", t("Дополнительно", "Advanced")),
            ("circle-help", t("О программе", "About")),
        ];
        let page = self.settings_page;
        let mut back = false;
        let mut close = false;
        let mut services = false;
        let groups=[
 ("folder-open",t("Папки и навигация","Folders and navigation"),t("Список чатов и фильтры","Chat list and filters")),
 ("users-round",t("Имена сотрудников","People and names"),t("ФИО, поиск и кэш","Names, search and cache")),
 ("panels-top-left",t("Интеграции","Integrations"),"Jira и Active Directory"),
 ("messages-square",t("Сообщения и переписки","Conversations"),t("Ответы, цитаты и фото","Replies, quotes and photos")),
 ("smile",t("Реакции","Reactions"),t("Избранное и частые","Favorites and history")),
 ("check",t("Орфография","Spelling"),t("Языки и личный словарь","Languages and personal dictionary"))];
        let jira_status=self.dock.jira.summary();
        let jira_link=self.dock.jira.for_user(s).is_some();
        let ad_status=if s.ad.blocked{"Ограничено политикой"}else if s.ad.fail>0{"Нет связи"}else if s.ad.active()&&s.ad.last>0{"Подключено"}else if s.ad.active(){"Включено"}else{"Не подключено"};
        let mut section=None;
        let cfg = &mut self.dock.cfg;
        let modal=kit::modal("preferences").show(ctx,|ui|{
  kit::sheet(ctx,ui,480.);
  (back,close)=kit::heading(ui,l,if page==0{t("Настройки","Settings")}else if page==13{t("Фон чата","Chat background")}else if page>=14{groups[page-14].1}else{rows[page-1].1},page!=0);
  kit::scroll(ctx,("settings",page),120.).show(ui,|ui|{
   let me=&s.chat.me;
   match page{
   0=>{
    let profile=s.chat.users.get(&me.id).unwrap_or(me);
let presence=s.chat.extra.presence.get(&me.id);
let custom=matterflow::status::enabled(&s.chat.extra.cfg).then(||matterflow::status::Status::read(profile,jiff::Timestamp::now())).flatten();
let (r,b)=ui.allocate_exact_size(vec2(ui.available_width(),if custom.is_some(){110.}else{88.}),Sense::click());
let p=ui.painter();p.rect_filled(r,14,if b.hovered(){selected_color()}else{field_color()});
self.media.face(ui,r.left_center()+vec2(41.,0.),28.,profile,presence);
let at=r.left_top()+vec2(84.,21.);let w=r.width()-117.;
truncated(ui,at,&profile.title(),semibold(17.),txt_color(),w);
truncated(ui,at+vec2(0.,22.),&format!("@{}",profile.username),font(14.),acc_color(),w);
let state=presence.map_or(t("Статус неизвестен","Unknown status"),|v|super::panel::status(l,v));
truncated(ui,at+vec2(0.,44.),state,font(13.),if presence.is_some_and(|p|p=="online"){ok_color()}else{dim_color()},w);
if let Some(custom)=custom{
 let pos=at+vec2(0.,66.);
 popup::paint_emoji(ui,&mut self.media,&s.chat.extra.emoji,&custom.emoji,pos+vec2(9.,0.),18.,true);
 let mut label=custom.text.clone();if let Some(end)=custom.end{let now=jiff::Timestamp::now();let secs=(end.as_second()-now.as_second()).clamp(1,60) as u64;ctx.request_repaint_after(Duration::from_secs(secs));if !label.is_empty(){label.push_str(" · ")} label.push_str(&matterflow::status::until(end,&jiff::Zoned::now(),l.0));}
 truncated(ui,pos+vec2(24.,0.),&label,font(13.),txt_color(),w-24.);
}
mark(ui,r.right_center()-vec2(17.,0.),"chevron-right",15.,dim_color());
if b.on_hover_cursor(CursorIcon::PointingHand).clicked(){s.profile(&me.id.clone())}
    ui.add_space(6.);
    for (i,(icon,label)) in rows.iter().enumerate(){
    if matches!(i,3|6|9){ui.separator();}
    let b=kit::row(ui,icon,label,"");
    if i==4{qa_rect(ui,s,"qa_comfort",b.rect)}
 if i==1{qa_rect(ui,s,"qa_appearance",b.rect)}
    if i==11{qa_rect(ui,s,"qa_about",b.rect)}
    if i==5{qa_rect(ui,s,"qa_alerts",b.rect)}
    if b.clicked(){if i==7{services=true}else{self.settings_page=i+1}}
    }
    ui.separator();ui.vertical_centered(|ui|{ui.label(small(concat!("MatterFlow  ",env!("CARGO_PKG_VERSION"))));});
   }
   1=>{
    kit::section(ui,t("Язык","Language"));
    ui.horizontal(|ui|{ui.selectable_value(&mut self.lang.0,false,"Русский");ui.selectable_value(&mut self.lang.0,true,"English");});
    kit::section(ui,t("Интерфейс","Interface"));
    motion::setting(ui,l,&mut cfg.animations);
    kit::section(ui,t("При запуске и закрытии","Startup and closing"));
    self.desktop.general(ui,l,s.isolated);
    kit::toggle(ui,cfg.native.get_mut(&s.slot).map(|a| &mut a.auto).unwrap_or(&mut cfg.mm_auto),t("Запускать Mattermost","Start Mattermost"));
   }
   13=>{if self.wall.settings(ui,s,cfg,self.light,l){self.settings_page=2;}}
   2=>{
    kit::section(ui,t("Тема","Theme"));
    graphite::picker(ui,s,l,&mut self.light,&mut cfg.graphite,&mut cfg.graphite_tone);
let wall=kit::row(ui,"image",t("Фон чата","Chat background"),"");
qa_rect(ui,s,"qa_background",wall.rect);if wall.clicked(){self.wall.cancel();self.settings_page=13;}
    kit::toggle(ui,&mut cfg.compact_rows,t("Компактный список чатов","Compact chat list"));
    kit::section(ui,t("Масштаб интерфейса","Interface zoom"));
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().slider_width=(ui.available_width()-174.).clamp(92.,340.);
        let old=cfg.interface_zoom;
        deferred_zoom(ui,&mut cfg.interface_zoom);
        if ui.button(t("Сбросить","Reset")).clicked(){cfg.interface_zoom=100}
        if old!=cfg.interface_zoom{ctx.set_zoom_factor(cfg.interface_zoom as f32/100.);}
    });
    kit::section(ui,t("Размер сообщения","Message size"));
    ui.horizontal_wrapped(|ui|{
        ui.spacing_mut().slider_width=(ui.available_width()-174.).clamp(92.,340.);
        ui.add(Slider::new(&mut cfg.text_size,13..=20));
    });
    ui.add_space(6.);
    Frame::NONE.fill(bg_color()).inner_margin(14).corner_radius(12).show(ui,|ui|{
        ui.set_width(ui.available_width());
        Frame::NONE.fill(field_color()).inner_margin(Margin::symmetric(12,8)).corner_radius(10).show(ui,|ui|{
            ui.set_max_width(ui.available_width().min(336.));
            ui.label(RichText::new(t("Так выглядит текст переписки","A preview of the message text")).size(cfg.text_size as f32));
        });
    });
   }
   3=>{
    kit::toggle(ui,&mut cfg.classic_nav,t("Классические категории","Classic categories"));
    if !cfg.classic_nav {
     if kit::row(ui,"folder-open",t("Управление папками","Manage folders"),"").clicked(){self.nav.show_folders(false,Some(page));close=true;}
     kit::toggle(ui,&mut cfg.narrow_folders,t("Папки без подписей","Folder icons only"));
     kit::toggle(ui,&mut cfg.avatars,t("Только аватары чатов","Chat avatars only"));
    }
    kit::toggle(ui,&mut cfg.hide_empty,t("Скрывать пустые категории","Hide empty categories"));
   }
   4=>{
    if kit::row(ui,"messages-square",t("Удобства","Convenience"),t("Ответы и вид чата","Replies and layout")).clicked(){self.settings_page=5;}
    ui.separator();
    event_setting(ui,&mut cfg.hide_joins,&mut cfg.hide_events,l);
    kit::toggle(ui,&mut cfg.ctrl_enter,t("Отправлять по Ctrl+Enter","Send with Ctrl+Enter"));
    if kit::row(ui,"users-round",t("Имена сотрудников","People and names"),t("Источники и формат","Sources and display")).clicked(){self.settings_page=15;}
}
5=>{
for(i,(icon,label,sub))in groups.iter().enumerate(){
 if i==3{ui.separator();}
 let (r,b)=kit::line(ui,61.);
 let level=motion::level(ctx,b.id,b.hovered(),true);
 let pos=r.left_center()+vec2(23.,0.);
 ui.painter().rect_filled(Rect::from_center_size(pos,Vec2::splat(35.)),11,acc_color().gamma_multiply(0.13+0.12*level));
 mark(ui,pos,icon,18.,acc_color());
 let width=(r.width()-84.).max(28.);
 truncated(ui,r.left_center()+vec2(52.,-10.),label,semibold(15.),txt_color(),width);
 truncated(ui,r.left_center()+vec2(52.,11.),sub,font(13.),dim_color(),width);
 mark(ui,r.right_center()-vec2(18.-level*2.,0.),"chevron-right",16.,motion::mix(dim_color(),acc_color(),level));
 if b.clicked(){self.settings_page=14+i;}
}
ui.separator();
let run=kit::row(ui,"sliders-horizontal",t("Пройти быструю настройку","Run quick setup"),"");
qa_rect(ui,s,"qa_restart_setup",run.rect);
kit::toggle(ui,&mut cfg.skip_update_guide,t("Не показывать после обновлений","Skip setup after updates"));
if run.clicked(){self.setup.request=true;close=true;}
   }
   19=>spell::spelling(ui,s,&mut cfg.spell,l),
   14=>{
 kit::toggle(ui,&mut cfg.classic_nav,t("Классические категории","Classic categories"));
    if !cfg.classic_nav{
 for (flag,name) in [(false,t("Управление папками","Manage folders")),(true,t("Рекомендуемые папки","Recommended folders"))]{
 let entry=kit::row(ui,if flag{"list-filter"}else{"folder-open"},name,"");
 qa_rect(ui,s,if flag{"qa_rec_link"}else{"qa_mine_link"},entry.rect);
 if entry.clicked(){self.nav.show_folders(flag,Some(page));close=true;}
 }
}
let scope=format!("{}-{}-{}",s.slot,s.chat.dm_scope,s.chat.team);
let folder=self.desktop.folders().entry(scope).or_default();
if !cfg.classic_nav{
 kit::toggle(ui,&mut cfg.narrow_folders,t("Папки без подписей","Folder icons only"));
 kit::toggle(ui,&mut cfg.avatars,t("Только аватары чатов","Chat avatars only"));
}
kit::toggle(ui,&mut cfg.hide_empty,t("Скрывать пустые категории","Hide empty categories"));
nav::filed_switch(ui,folder,l);
if jira_link&&!cfg.classic_nav{
 kit::section(ui,"Jira");let mut on=folder.has_jira();
 kit::setting(ui,"folder-open","Папка Jira","Сотрудники из активных заявок",&mut on);
 if on!=folder.has_jira(){folder.toggle_jira(on)}
 if on{let mut grouped=folder.grouped();kit::setting(ui,"list","Группировать по заявкам","Объединять заявки с одинаковыми участниками",&mut grouped);if grouped!=folder.grouped(){folder.jira_by_issue=Some(grouped);}}
}
   }
   15=>{
 let ex=&s.chat.extra.cfg;
 let restricted=ex.is_null() || ex["LockTeammateNameDisplay"]==true || ex["LockTeammateNameDisplay"]=="true" || ex["ShowFullName"]==false || ex["ShowFullName"]=="false";
 let mut names=NameOptions::from_cfg(cfg);
 name_sources(ui,&mut names,l,s.ad.active(),restricted,false);
 names.save(cfg);
 if kit::row(ui,"users-round","Active Directory",ad_status).clicked(){section=Some(7)}
 if s.ad.active(){
 ui.collapsing(t("Формат AD и кэш","Directory format and cache"),|ui|{
 ad::names(ui,&mut cfg.ad,l);ad::retention(ui,&mut cfg.ad,Some(&s.ad));
 if ui.add(button(t("Очистить кэш имён","Clear cached names"))).clicked(){s.ad.erase()}
 });
 }
}
16=>{
 if kit::row(ui,"panels-top-left","Jira",jira_status).clicked(){section=Some(6)}
 if kit::row(ui,"users-round","Active Directory",ad_status).clicked(){section=Some(7)}
 if !cfg.jira.base.is_empty(){kit::setting(ui,"panels-top-left","Синхронизация Jira","Выключение приостановит обмен, сохранив подключение.",&mut cfg.jira.enabled);}
 super::jira::preferences(ui,cfg);
 if jira_link&&kit::row(ui,"folder-open","Настроить папку Jira","").clicked(){self.settings_page=14;}
   }
   17=>{
chat_choices(ui,s,cfg,l);
event_setting(ui,&mut cfg.hide_joins,&mut cfg.hide_events,l);
kit::toggle(ui,&mut cfg.ctrl_enter,t("Отправлять по Ctrl+Enter","Send with Ctrl+Enter"));
   }
   18=>{
let mut quick=!cfg.hide_quick;kit::toggle(ui,&mut quick,t("Быстрые реакции в меню сообщения","Quick reactions in the message menu"));cfg.hide_quick=!quick;
kit::section(ui,&format!("{}   {} / 6",t("Быстрые реакции","Quick reactions"),s.chat.quick.favorites.len()));
ui.label(small(t("До шести избранных. Перетащите для сортировки или нажмите, чтобы убрать.","Pick up to six. Drag to reorder, click to remove.")));
let favorites=s.chat.quick.favorites.clone();
let mut remove=None;let mut move_to=None;
ui.horizontal_wrapped(|ui|{
  let drag=ui.make_persistent_id(("quick-sort",s.slot,&s.chat.dm_scope));
  for (i,key) in favorites.iter().enumerate(){
    let (r,b)=ui.allocate_exact_size(Vec2::splat(35.),Sense::click_and_drag());
    ui.painter().rect_filled(r,9,if b.hovered(){selected_color()}else{field_color()});
    popup::glyph(ui,&mut self.media,&s.chat,key,r.center(),22.);
    if b.drag_started(){ui.data_mut(|d|d.insert_temp(drag,i));}
    if b.dragged() && let Some(at)=b.interact_pointer_pos(){ui.ctx().set_cursor_icon(CursorIcon::Grabbing);let n=ui.ctx().layer_painter(LayerId::new(Order::Tooltip,drag));n.circle_filled(at,18.,selected_color());n.text(at,Align2::CENTER_CENTER,rich::emoji(key).chars().take(3).collect::<String>(),font(16.),txt_color());}
    if b.contains_pointer()&&let Some(from)=ui.data(|d|d.get_temp::<usize>(drag)){
      ui.painter().rect_stroke(r,9,Stroke::new(1.5_f32,acc_color()),StrokeKind::Inside);
      if ui.input(|v|v.pointer.primary_released()){move_to=Some((from,i))}
    }
    if b.on_hover_cursor(CursorIcon::Grab).on_hover_text(format!("{} :{key}:",t("Убрать","Remove"))).clicked(){remove=Some(key.clone());}
  }
  if !ui.input(|v|v.pointer.primary_down()){ui.data_mut(|d|d.remove::<usize>(drag));}
  if favorites.len()<6 && ui.add(primary(t("+ Добавить","+ Add"))).clicked(){s.chat.extra.picker_query.clear();s.chat.extra.picker_group=0;s.chat.extra.picker=Some("favorite/".into());}
});
let q=&mut s.chat.quick;
if let Some(n)=remove{q.toggle(n)}
if let Some((from,to))=move_to&&from!=to&&from<q.favorites.len(){let n=q.favorites.remove(from);q.favorites.insert(to,n);q.dirty=true;}
if ui.add_enabled(!q.history.is_empty()||!s.chat.extra.recent.is_empty(),button(t("Очистить историю частых реакций","Clear frequent reactions"))).clicked(){q.history.clear();s.chat.extra.recent.clear();q.dirty=true;}
   }

   6|9=>{
    self.desktop.alert_settings(ui,l,cfg,&self.dock.webs,s.chat.online,page==9);
    if page==6{
    super::notify::overrides(ui,l,&mut cfg.signals,&s.chat);
    super::notify::group(ui,"delivery","bell",t("Доставка Mattermost","Mattermost delivery"),t("На сервере","On server"),|ui|{
    let mode=s.chat.me.notify_props["desktop"].as_str().unwrap_or("").to_owned();
    for (key,label) in [("all",t("Все сообщения","All messages")),("mention",t("Личные и упоминания","DMs and mentions")),("none",t("Выключены","Off"))]{
    if kit::choice(ui,mode==key,label).clicked() && mode!=key{s.command(Command::Notify(key.to_owned()))}
    }});
    self.desktop.alert_reset(ui,l,cfg);
    }
   }
   7=>{
    if kit::person(ui,&me.title(),&format!("@{}",me.username),&me.id,true).clicked(){s.profile(&me.id.clone());}
    ui.label(small(&s.api.as_ref().unwrap().base));
    if kit::row(ui,"settings-2",t("Управление аккаунтами","Manage accounts"),"Mattermost").clicked(){services=true;}
    if kit::command(ui,"log-out",t("Выйти из аккаунта","Sign out"),true,false).clicked(){s.confirm_logout=true;close=true;}
   }
   10=>{
    kit::toggle(ui,&mut cfg.shortcuts,t("Переключать сервисы по Ctrl+1…9","Switch services with Ctrl+1…9"));
    for (key,caption) in [("Ctrl+K",t("Глобальный поиск","Global search")),("Ctrl+F",t("Поиск по чату","Search chat")),("Ctrl+Shift+F",t("Поиск в обсуждении","Search thread")),("Alt+↑ / ↓",t("Сменить папку","Switch folder")),("Alt+←",t("Вернуться в чат","Previous chat")),("Shift+Enter",t("Новая строка","Line break")),("Esc",t("На уровень назад","Go back")),("Ctrl+± / 0",t("Масштаб активного окна","Zoom active window"))]{kit::shortcut(ui,caption,key);}
   }
   11=>{
    if s.chat.extra.plugins.iter().any(|p|p=="playbooks")&&kit::row(ui,"list","Playbooks","").clicked(){s.playbooks(true,0,None)}
    kit::section(ui,t("Плагины сервера","Server plugins"));
    if s.chat.extra.plugins.is_empty(){ui.label(small(t("Нет доступных плагинов","No available plugins")));}
    for plugin in &s.chat.extra.plugins{ui.label(plugin);}
    if kit::row(ui,"settings-2",t("Параметры сервисов и диагностика","Service options and diagnostics"),"").clicked(){services=true;}
   }
   _=>{ui.vertical_centered(|ui|{ui.image((self.logo.id(),Vec2::splat(56.)));});self.upgrade.controls(ui,l,s);
contact(ui,l);}
   }
   if let Some(e)=s.error{kit::error(ui,&l.error(e))}
  });});
        let exit = modal.should_close();
        if services||section.is_some() {
            s.dismiss();
            self.dock.native_settings(s.slot);
            self.dock.select(ctx, s, services::Page::Settings);
            if let Some(selected)=section{self.dock.settings_section=selected}
        } else if close || exit && page == 0 {
            s.leave_preferences()
        } else if back || exit {
            if page>=14{self.settings_page=5;}else if page == 13 {
                self.wall.cancel();
                self.settings_page = 2;
            } else {
                self.settings_page = 0;
            }
        }
    }
}

pub(super) const SUPPORT_URL: &str = "https://t.me/bebmah";
pub(super) fn telegram(ui: &Ui, center: Pos2) {
    let p = ui.painter();
    p.circle_filled(center, 14., Color32::from_rgb(35, 157, 220));
    let points = [
        (-9., -0.1),
        (8.2, -6.8),
        (5.4, 7.2),
        (-2.2, 1.9),
        (4.5, -3.9),
        (-4.2, 1.5),
    ];
    for tri in [[0, 1, 5], [1, 4, 5], [1, 2, 4], [4, 2, 3]] {
        p.add(Shape::convex_polygon(
            tri.into_iter()
                .map(|i| center + vec2(points[i].0, points[i].1))
                .collect(),
            Color32::WHITE,
            Stroke::NONE,
        ));
    }
}
pub(super) fn contact(ui: &mut Ui, l: Lang) -> (Rect, Rect) {
    let t = |a, b| l.t(a, b);
    ui.separator();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.), Sense::hover());
        telegram(ui, r.center());
        let link = ui.hyperlink_to(
            t(
                "Разработчик · Telegram @bebmah",
                "Developer · Telegram @bebmah",
            ),
            SUPPORT_URL,
        );
        let copy = tool(ui, "copy", t("Скопировать контакт", "Copy contact"), 30.);
        if copy.clicked() {
            ui.ctx().copy_text("@bebmah".into());
        }
        (link.rect, copy.rect)
    })
    .inner
}
#[cfg(test)]
mod contact_tests {
    use super::*;
    #[test]
    fn deferred_zoom_commits_on_release(){
        let ctx=Context::default();
        let mut current=100;
        let mut pos=Pos2::ZERO;
        for i in 0..8{
            if i>=3 && i<=5{pos.x+=42.;}
            let mut events=vec![Event::PointerMoved(pos)];
            if matches!(i,2|6){events.push(Event::PointerButton{pos,button:PointerButton::Primary,pressed:i==2,modifiers:Default::default()});}
            let _=ctx.run(RawInput{events,..Default::default()},|ctx|{
                CentralPanel::default().show(ctx,|ui|{
                    ui.spacing_mut().slider_width=250.;
                    let r=deferred_zoom(ui,&mut current);
                    if i==0{pos=r.rect.left_center()+vec2(61.,0.);}
                });
            });
            if i<6 {assert_eq!(current,100)}else{assert!(current>140)}
        }
    }
    #[test]
    fn telegram_is_click_only() {
        for lang in [Lang(false), Lang(true)] {
            let ctx = Context::default();
            let mut loc = (Rect::NOTHING, Rect::NOTHING);
            let draw = |events, loc: &mut (Rect, Rect)| {
                ctx.run(
                    RawInput {
                        events,
                        ..Default::default()
                    },
                    |ctx| {
                        CentralPanel::default().show(ctx, |ui| {
                            *loc = contact(ui, lang);
                        });
                    },
                )
                .platform_output
                .commands
            };
            for _ in 0..2 {
                assert!(draw(vec![], &mut loc).is_empty());
            }
            for (pos, link) in [(loc.1.center(), false), (loc.0.center(), true)] {
                for pressed in [true, false] {
                    let result = draw(
                        vec![
                            Event::PointerMoved(pos),
                            Event::PointerButton {
                                pos,
                                button: PointerButton::Primary,
                                pressed,
                                modifiers: Modifiers::NONE,
                            },
                        ],
                        &mut loc,
                    );
                    if pressed {
                        assert!(result.is_empty());
                        continue;
                    }
                    if link {
                        assert!(
                            matches!(&result[..],[OutputCommand::OpenUrl(u)] if u.url=="https://t.me/bebmah")
                        )
                    } else {
                        assert!(matches!(&result[..],[OutputCommand::CopyText(t)] if t=="@bebmah"))
                    }
                }
            }
        }
    }
}

#[test]
fn guide_defaults_and_migration(){
 let mut p=services::Prefs::default();assert!(p.inline_for("a"));
 p.flat_chosen.insert("a".into());assert!(!p.inline_for("a")&&p.inline_for("b"));
 let old:services::Prefs=serde_json::from_str(r#"{"flat_dms":["b"],"chat_setup":["a","b"]}"#).unwrap();
 assert!(!old.inline_for("a")&&old.inline_for("b"));
 let restored:services::Prefs=serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();assert!(!restored.inline_for("a"));
}
#[test]
fn guide_upgrade_only_once_and_preferences_preserved(){
    let ctx=Context::default();
    let mut app=App::new(&ctx,false);
    app.state.isolated=false;
    app.setup.stamp=Some("update-1".into());
    app.dock.cfg.strip=0;app.dock.cfg.ctrl_enter=true;app.dock.cfg.hide_quick=true;app.dock.cfg.spell.tech=true;
    app.setup_start(&ctx);
    let g=app.setup.draft.take().unwrap();
    assert!(g.intro==Intro::News && !g.compact&&g.ctrl&&!g.quick&&g.spell.tech);
    app.dock.cfg.news_seen=env!("CARGO_PKG_VERSION").into();
    app.setup.stamp=Some("update-2".into());
    app.state.isolated=true;
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.request=true;app.setup_start(&ctx);
    assert!(app.setup.draft.take().unwrap().intro==Intro::Full);
    let cfg=services::Prefs::default();
    assert!(cfg.strip==2&&cfg.animations&&cfg.link_cards&&cfg.flat_default&&!cfg.classic&&!cfg.ctrl_enter&&!cfg.wheel_zoom&&!cfg.hide_joins);
    assert!(cfg.spell.enabled&&cfg.spell.ru&&cfg.spell.en&&!cfg.spell.tech&&!cfg.hide_quick&&!cfg.ad.enabled&&!cfg.jira.enabled);
}
#[test]
fn setup_only_on_interactive_install_and_reinstall() {
    let ctx = Context::default();
    let mut app = App::new(&ctx, false);
    app.state.isolated = false;
    app.setup.stamp = Some("install".into());
    app.setup.defer = true;
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.defer = false;
    app.setup_start(&ctx);
    assert!(app.initial_choices());
    let draft = app.setup.draft.take().unwrap();
    assert!(draft.scope.is_empty());
    assert_eq!(draft.step, 0);
    app.dock.cfg.setup_stamp = "install".into();
    app.setup_start(&ctx);
    assert!(!app.initial_choices());
    app.setup.stamp = Some("reinstall".into());
    app.dock.cfg.classic = true;
    app.dock.cfg.preview_mode = Some(2);
    app.setup_start(&ctx);
    let guide = app.setup.draft.take().unwrap();
    assert!(guide.intro==Intro::Again);
    assert!(guide.classic);
    assert_eq!(guide.level, 2);
    app.state.isolated = true;
}

#[cfg(test)]
mod priority_ui_tests {
    use super::*;
    fn frame(a:&mut App,ctx:&Context,events:Vec<Event>){
        let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(740.,840.))),events,..Default::default()},|ctx|a.first_chat(ctx));
    }
    fn button(pos:Pos2,pressed:bool)->Event{
        Event::PointerButton{pos,button:PointerButton::Primary,pressed,modifiers:Default::default()}
    }
    fn pos(ctx:&Context,key:&str)->Pos2{
        ctx.data(|d|d.get_temp::<Rect>(Id::new(key)).unwrap().center())
    }
    fn start()->(App,Context){
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.qa_setup_start(&ctx);
        for _ in 0..5{frame(&mut a,&ctx,vec![]);}
        (a,ctx)
    }
    #[test]
    fn guide24_escape_with_login_behind_modal() {
        let ctx=Context::default();
        let mut a=App::new(&ctx,false);
        a.dock.welcome=false;
        a.qa_update_start(&ctx);
        for n in 0..7 {
            let events=if n==6 { vec![Event::Key{key:Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}] } else {vec![]};
            let _=ctx.run(RawInput{screen_rect:Some(Rect::from_min_size(Pos2::ZERO,vec2(920.,690.))),events,..Default::default()},|ctx| {
                a.auth(ctx);
                a.first_chat(ctx);
            });
        }
        assert!(!a.initial_choices());
        assert!(!a.dock.welcome);
    }
    #[test]
    fn guide24_navigation_matrix() {
        for dpi in [1.,1.25,1.5,1.75,2.] {
            for en in [false,true] {
                for light in [false,true] {
                    let ctx=Context::default();
                    let mut a=App::new(&ctx,false);
                    a.state.chat.dm_scope="fixture".into();
                    a.state.chat.team="team".into();
                    a.lang=Lang(en); a.light=light;
                    a.qa_update_start(&ctx);
                    let screen=Rect::from_min_size(Pos2::ZERO,vec2(720.,700.)/dpi);
                    let render=|a:&mut App, events| {
                        let mut raw=RawInput{screen_rect:Some(screen),events,..Default::default()};
                        raw.viewports.get_mut(&ViewportId::ROOT).unwrap().native_pixels_per_point=Some(dpi);
                        let _=ctx.run(raw,|ctx| {IS_LIGHT.set(light);palette(ctx,light);a.first_chat(ctx);});
                    };
                    let get=|key|ctx.data(|d|d.get_temp::<Rect>(Id::new(key)).unwrap());
                    let mut initial=None;
                    for (step,back) in [(0,false),(1,true),(0,false),(1,false),(4,false),(2,false)] {
                        for _ in 0..4 {render(&mut a,vec![]);}
                        assert_eq!(a.setup.draft.as_ref().unwrap().step,step);
                        let next=get("qa_guide_next");
                        let skip=get("qa_guide_skip");
                        let body=get("qa_guide_body");
                        let mid=if step==0{next}else{get("qa_guide_back")};
                        let state=(body,next.right(),next.bottom(),skip.left());
                        let original=initial.get_or_insert(state);
                        assert_eq!(*original,state,"{dpi} {en} {step}");
                        assert!(screen.contains_rect(next)&&screen.contains_rect(body)&&screen.contains_rect(skip)
                            && skip.right()<mid.left() && (step==0||mid.right()<next.left())
                            && (skip.center().y-next.center().y).abs()<1.5 && body.bottom()<next.top(),
                            "{dpi} {en} {step} {skip:?} {mid:?} {next:?}");
                        if step==4 {
                            render(&mut a,vec![Event::Key{key:Key::Enter,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
                        }else{
                            let p=if back{mid}else{next}.center();
                            render(&mut a,vec![Event::PointerMoved(p),button(p,true)]);
                            render(&mut a,vec![button(p,false)]);
                        }
                    }
                    assert!(!a.initial_choices());
                }
            }
        }
    }
    #[test]
    fn trial24_requires_installer_commit() {
        let ctx=Context::default();
        let mut s=Setup::load(false);
        s.trial=Some((std::time::Instant::now(),0));
        assert!(s.awaiting_commit(&ctx,||Some("update-0.2.3".into())));
        assert!(s.stamp.is_none());
        s.trial=Some((std::time::Instant::now(),31));
        assert!(s.awaiting_commit(&ctx,||None));
        assert!(s.stamp.is_none() && s.trial.is_none());
        s.trial=Some((std::time::Instant::now(),2));
        let next=concat!("update-",env!("CARGO_PKG_VERSION"));
        assert!(!s.awaiting_commit(&ctx,||Some(next.into())));
        assert_eq!(s.stamp.as_deref(),Some(next));
    }
    #[test]
    fn guide24_skip_close_apply_and_manual() {
        for action in ["skip","close","apply","disabled"] {
            let ctx=Context::default();
            let mut a=App::new(&ctx,false);
            a.state.chat.dm_scope="test".into();
            a.state.chat.team="team".into();
            a.dock.cfg.skip_update_guide=action=="disabled";
            a.dock.cfg.signals.thread_new=false;
            a.dock.cfg.ctrl_enter=true;
            a.qa_update_start(&ctx);
            let before=serde_json::to_value(&a.dock.cfg).unwrap();
            let folders=serde_json::to_value(a.desktop.folders()).unwrap();
            if action!="disabled" {
                let g=a.setup.draft.as_mut().unwrap();
                assert!(g.intro==Intro::News && g.ctrl);
                g.ctrl=false;
                g.skip_updates=true;
                for _ in 0..5 { frame(&mut a,&ctx,vec![]); }
                if action=="close" {
                    frame(&mut a,&ctx,vec![Event::Key{key:Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
                } else {
                    for _ in 0..if action=="apply" {4} else {1} {
                        for _ in 0..4 {frame(&mut a,&ctx,vec![]);}
                        let p=pos(&ctx,if action=="apply" {"qa_guide_next"} else {"qa_guide_skip"});
                        frame(&mut a,&ctx,vec![Event::PointerMoved(p),button(p,true)]);
                        frame(&mut a,&ctx,vec![button(p,false)]);
                    }
                }
            }
            assert!(!a.initial_choices(),"{action}");
            assert_eq!(a.dock.cfg.news_seen,env!("CARGO_PKG_VERSION"));
            if action=="apply" {
                assert!(a.dock.cfg.skip_update_guide && !a.dock.cfg.ctrl_enter && !a.dock.cfg.signals.thread_new);
            } else {
                assert_eq!(before,serde_json::to_value(&a.dock.cfg).unwrap());
                assert_eq!(folders,serde_json::to_value(a.desktop.folders()).unwrap());
            }
            a.qa_update_start(&ctx);
            assert!(!a.initial_choices());
            a.qa_setup_start(&ctx);
            assert!(a.initial_choices());
        }
    }
    #[test]
    fn names23_drag_first_to_last_and_cancel(){
        for cancel in [false,true]{
            let (mut a,ctx)=start();
            a.setup.draft.as_mut().unwrap().step=4;
            for _ in 0..5 {frame(&mut a,&ctx,vec![]);}
            let top=pos(&ctx,"qa_source_area")-vec2(130.,49.);
            let bottom=top+vec2(0.,98.);
            frame(&mut a,&ctx,vec![Event::PointerMoved(top),button(top,true)]);
            for i in 1..=4{
                frame(&mut a,&ctx,vec![Event::PointerMoved(top.lerp(bottom,i as f32/4.))]);
            }
            assert!(ctx.dragged_id().is_some());
            if cancel{
                frame(&mut a,&ctx,vec![Event::Key{key:Key::Escape,physical_key:None,pressed:true,repeat:false,modifiers:Default::default()}]);
            }
            frame(&mut a,&ctx,vec![button(bottom,false)]);
            let draft=a.setup.draft.as_ref().unwrap_or_else(||panic!("guide closed during drag cancel={cancel}"));
            assert_eq!(draft.employee_names.rules.order,if cancel{[0,1,2]}else{[1,2,0]});
            assert_eq!(a.dock.cfg.name_rules.order,[0,1,2]);
        }
    }
    #[test]
    fn names23_skip_keeps_language_and_priority(){
        let (mut a,ctx)=start();
        let g=a.setup.draft.as_mut().unwrap();
        g.language=Lang(true);
        g.employee_names.rules.order=[2,1,0];
        g.employee_names.transliterate=true;
        g.skipped[4]=true;
        g.step=3;
        for _ in 0..5{frame(&mut a,&ctx,vec![]);}
        let p=pos(&ctx,"qa_guide_next");
        frame(&mut a,&ctx,vec![Event::PointerMoved(p),button(p,true)]);
        frame(&mut a,&ctx,vec![button(p,false)]);
        assert!(!a.lang.0 && !a.initial_choices() && !a.dock.cfg.transliterate);
        assert_eq!(a.dock.cfg.name_rules.order,[0,1,2]);
    }
    #[test]
    fn names23_click_through_and_restore_settings(){
        let (mut a,ctx)=start();
        assert_eq!(guide_order(true,false),[0,4]);
        assert_eq!(guide_order(false,true),[2,3]);
        let g=a.setup.draft.as_mut().unwrap();
        g.language=Lang(true);
        g.employee_names.rules.order=[1,2,0];
        g.employee_names.transliterate=true;
        for i in [0,1,4,2,3]{
            assert_eq!(a.setup.draft.as_ref().unwrap().step,i);
            for _ in 0..4{frame(&mut a,&ctx,vec![]);}
            let p=pos(&ctx,"qa_guide_next");
            frame(&mut a,&ctx,vec![Event::PointerMoved(p),button(p,true)]);
            frame(&mut a,&ctx,vec![button(p,false)]);
        }
        assert!(a.lang.0 && !a.initial_choices());
        let saved=serde_json::to_string(&a.dock.cfg).unwrap();
        let prefs:services::Prefs=serde_json::from_str(&saved).unwrap();
        assert_eq!(prefs.rules_for_display().order,[1,2,0]);
        assert!(prefs.transliterate&&prefs.rules_for_display().force);
        let old:services::Prefs=serde_json::from_str(r#"{"name_rules":{"order":[2,0,1],"force":false}}"#).unwrap();
        assert!(old.rules_for_display().force);
        assert_eq!(old.rules_for_display().order,[2,0,1]);
    }
}
