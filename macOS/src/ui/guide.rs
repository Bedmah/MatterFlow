#[derive(Copy, Clone, PartialEq, Eq)]
enum Intro {
    Full,
    Again,
    News,
}
// Keep stable page identifiers for skip/commit and the deferred folder-only guide.
fn guide_order(web:bool,folders_only:bool)->&'static [usize]{
    if web{&[4,0]}else if folders_only{&[2,3]}else{&[4,0,1,2,3]}
}
fn preview_box(ui: &mut Ui, show: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .fill(field_color())
        .inner_margin(12)
        .corner_radius(12)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            show(ui);
        });
}
impl App {
    fn guide_ui(
        &mut self,
        ctx: &Context,
        ui: &mut Ui,
        g: &mut Guide,
        pick: &mut Option<Page>,
        skip: &mut bool,
        commit: &mut bool,
        active: bool,
    ) {
        let l = if g.skipped[4] && g.step!=4 {self.lang}else{g.language};
        let t = |a, b| l.t(a, b);
        let web = g.page.web();
        kit::sheet(ctx, ui, 526.);
        let heading = [
                        t("Внешний вид", "Appearance"),
                t("Сообщения и переписки", "Messages and chats"),
                t("Папки и уведомления", "Folders and notifications"),
                t("Корпоративные сервисы", "Integrations"),
                t("Удобства", "Convenience"),
        ][g.step];
        let (_, close) = kit::heading(ui, l, heading, false);
        *skip |= close;
        let pages=guide_order(web,g.folders_only);
        let count=pages.len();
        let index=pages.iter().position(|&id|id==g.step).expect("guide page");
        let end=pages[count-1];
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 18.), Sense::hover());
        let w = (r.width() - 55. - 4. * count as f32) / count as f32;
        for j in 0..count {
            let on = j <= index;
            let amount = if g.animations && ctx.style().animation_time > 0. {
                ctx.animate_bool_with_time(ui.id().with(("progress", j)), on, 0.13)
            } else {
                if on { 1. } else { 0. }
            };
            ui.painter().rect_filled(
                place(r.left() + j as f32 * (w + 4.), r.center().y - 2., w, 4.),
                3,
                motion::mix(field_color(), acc_color(), amount),
            );
        }
        ui.painter().text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            format!("{} / {}", index + 1, count),
            semibold(13.),
            dim_color(),
        );
        let h = (ctx.content_rect().height() - 224.).clamp(92., if web { 252. } else { 410. });
        kit::scroll(ctx,("guide",g.step,g.integration,web),220.).max_height(h).auto_shrink([false,false]).show(ui,|ui|{
 ui.set_min_height(h-3.);
 ui.add_space(5.);
 if g.step==0 && self.dock.cfg.order.len()>1{
 ui.horizontal_wrapped(|ui|{
  for &p in &self.dock.cfg.order{
   if matches!(p,Page::Jira|Page::Settings){continue}
   let name=if let Some(v)=self.dock.controller(&self.state,p)&&v.api.is_some(){v.chat.me.title()}else{self.dock.label(p)};
   let b=ui.add_sized(vec2(ui.available_width().min(160.),28.),Button::selectable(p==g.page,name.clone()).truncate()).on_hover_text(name);if b.clicked(){*pick=Some(p)}
  }
 });}
 match g.step{
 0|1=>{
 if !web{
 let old=IS_LIGHT.replace(g.light);let prior=graphite::replace(g.graphite.then_some(g.graphite_tone));
 let top=ui.cursor().min;sample(ui,l,g.classic,g.flat,g.quotes);IS_LIGHT.set(old);graphite::replace(prior);
 let hit=ui.interact(Rect::from_min_size(top,vec2(ui.available_width(),118.)),ui.id().with("preview"),Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
 qa_rect(ui,&self.state,"qa_guide_sample",hit.rect);
 if g.step==0{
 if hit.on_hover_text(t("Сменить тему примера","Switch preview theme")).clicked(){g.light=!g.light;g.graphite=false;}
 }else if hit.on_hover_text(t("Переключить вид цитаты","Toggle quote preview")).clicked(){g.quotes=!g.quotes;}
 ui.add_space(5.);
 }
 if g.step==0{
 graphite::picker(ui,&self.state,l,&mut g.light,&mut g.graphite,&mut g.graphite_tone);
 if !web{let mut bubbles=!g.classic;kit::toggle(ui,&mut bubbles,t("Пузырьки сообщений","Message bubbles"));g.classic=!bubbles;}
 kit::toggle(ui,&mut g.compact,t("Компактная панель сервисов","Compact service bar"));
 kit::toggle(ui,&mut g.animations,t("Анимации","Animations"));
 if web{ui.label(small(t("Вид переписки и уведомления задаются в eXpress.","Manage chats and notifications in eXpress.")));}
 else if active && self.dock.controller(&self.state,g.page).is_some_and(|s|{[false,true].into_iter().any(|light|{let k=wallpaper::scope(s,light);self.dock.cfg.wallpapers.contains_key(&k)||self.dock.cfg.local_overlays.contains_key(&k)})}){
 kit::toggle(ui,&mut g.standard,t("Вернуть стандартный фон","Restore default wallpaper"));
 }else{ui.label(small(t("Фон переписки по умолчанию · зависит от темы","Default chat wallpaper follows the theme")));}
 }else{
 kit::toggle(ui,&mut g.flat,t("Личные чаты без обсуждений","Inline replies in direct chats"));
 kit::toggle(ui,&mut g.quotes,t("Ссылки на сообщения как цитаты","Message links as quotes"));
 kit::toggle(ui,&mut g.wheel,t("Масштаб фото колёсиком","Zoom photos with the wheel"));
 event_setting(ui,&mut g.joins,&mut g.hide_events,l);
 kit::toggle(ui,&mut g.ctrl,t(desktop_text!("Отправлять по Ctrl+Enter","Отправлять по ⌘Enter"),desktop_text!("Send with Ctrl+Enter","Send with ⌘Enter")));
 }
 }
 2=>{
 let labels=[t("Непрочитанные","Unread"),t("Упоминания","Mentions"),t("Личные","Direct"),t("Группы","Groups"),t("Каналы","Channels")];
 if active{
 ui.label(small(t("Папки на боковой панели","Sidebar folders")));
 ui.horizontal_wrapped(|ui|{for (v,label) in g.flags.iter_mut().zip(labels){
  if ui.selectable_label(*v,label).clicked(){*v=!*v}
 }});
 if !g.flags[0] {kit::toggle(ui,&mut g.transfer_counts,t("Показывать счётчики «Новых» на «Все»","Show Unread counters on All"));}
 ui.horizontal_wrapped(|ui|{
  for (i,key) in ["inbox","bell","at-sign","message-circle","users-round","hash"].into_iter().enumerate(){
    if i>0&&!g.flags[i-1]{continue}
    let (r,b)=ui.allocate_exact_size(vec2(32.,29.),Sense::hover());
    if i==0{kit::tile(ui,r.center(),key);}else{mark(ui,r.center(),key,17.,dim_color())}
    b.on_hover_text(if i==0{t("Все","All")}else{labels[i-1]});
  }
 });
 if !g.recent{if ui.add(button(t("Сортировать «Все» по активности","Sort All by activity"))).clicked(){g.recent=true}}
 else{ui.label(small(t("Порядок чатов · по активности","Chats ordered by activity")));}
 kit::toggle(ui,&mut g.hide,t("Скрывать чаты из папок в «Все»","Hide filed chats in All"));
 }else{ui.label(small(t("После входа в Mattermost можно выбрать папки. По умолчанию сверху недавние чаты.","Choose folders after sign-in. Recent chats come first.")));}
 ui.separator();
 let levels=[t("Отправитель и сообщение","Sender and message"),t("Только отправитель","Sender only"),t("Скрывать содержимое","Hide content"),t("Без уведомлений","Notifications off")];
 ui.label(small(t(desktop_text!("Уведомления Windows","Уведомления macOS"),desktop_text!("Windows notifications","macOS notifications"))));
 ComboBox::from_id_salt("guide-level").width(ui.available_width()-12.).selected_text(levels[g.level.min(3) as usize]).show_ui(ui,|ui|{for(i,name)in levels.into_iter().enumerate(){ui.selectable_value(&mut g.level,i as u8,name);}});
 if g.level!=3{kit::toggle(ui,&mut g.sound,t("Звук уведомлений","Notification sound"));}
 preview_box(ui,|ui|{
 ui.label(title(if g.level<2{t("Анна · Студия","Anna · Studio")}else if g.level==2{t("Новое сообщение","New message")}else{t("Показ выключен","Notifications off")},15.));
 if g.level==0{ui.label(small(t("Встречаемся в 11:00","See you at 11:00")));}
 });
 }
 3=>{
 if g.integration==1{
 let was_hidden=self.dock.cfg.ad.hide_names;
 ad::settings(ui,&mut self.dock,&mut self.state,l);
 if self.dock.cfg.ad.hide_names!=was_hidden {g.employee_names.rules.directory=!self.dock.cfg.ad.hide_names;}
 }else if g.integration==2{
 let opts=jira::accounts(&self.dock,&self.state);
 let d=&mut self.dock;
 d.jira.settings(ui,&self.state,&mut d.cfg.jira,opts,l);
 }else{
 ui.label(small(if active{t("По желанию. Изменения подключений применяются сразу.","Optional. Connection changes apply immediately.")}else{t("Для подключения сначала войдите в Mattermost. Вернуться можно через «Удобства».","Sign in to Mattermost first, then return via Convenience.")}));
 for (i,(name,desc,example)) in [
 ("Active Directory",t("Русские имена и поиск сотрудников по ФИО","Russian names and employee search"),t("Соколова Анна   ·   @demo","Anna Sokolova   ·   @demo")),
 ("Jira",t("Заявки в профилях и отдельная папка переписок","Issues in profiles and a chat folder"),t("DEMO-24   ·   Обновить макет   ·   В работе","DEMO-24   ·   Update design   ·   In progress"))].into_iter().enumerate(){

 ui.add_space(6.);
 preview_box(ui,|ui|{
 ui.horizontal(|ui|{
 let(r,_)=ui.allocate_exact_size(Vec2::splat(30.),Sense::hover());
 if i==0{kit::tile(ui,r.center(),"users-round")}else{jira::badge(ui,r.center(),22.)}
 ui.label(title(name,16.));
 });
 ui.label(desc);
 if i==0{ui.label(small(t("В разработке","In development")));return;}
 if !g.dismissed[i]{ui.label(small(example));}
 ui.horizontal_wrapped(|ui|{
 if ui.add_enabled(active,button(t("Настроить","Configure"))).clicked(){
 g.integration=i+1;g.dismissed[i]=false;
 if let Some(slot)=self.dock.controller(&self.state,g.page).map(|s|s.slot){
 if i==1&&self.dock.cfg.jira.base.is_empty(){self.dock.jira.preferred=Some(slot);}
 if i==0&&!self.dock.cfg.ad.enabled&&self.dock.cfg.ad.scope.is_empty(){self.dock.cfg.ad.slot=slot;self.dock.cfg.ad.scope=g.identity.clone();}
 }
 }
 if !g.dismissed[i]&&ui.add(Button::new(small(t("Пропустить","Skip"))).frame(false)).clicked(){g.dismissed[i]=true;}
 });
 });
 }
 }
 }
 _=>{
 ui.horizontal_wrapped(|ui|{
    ui.label(title(t("Язык интерфейса","Interface language"),15.));
    ui.selectable_value(&mut g.language.0,false,"Русский");
    ui.selectable_value(&mut g.language.0,true,"English");
 });
 if g.intro==Intro::News{
    ui.label(small(t("В 0.0.3 локальные правила уведомлений сброшены. Проверьте баннеры, звук и исключения. Приватность и заглушение в Mattermost сохранены.","Local notification rules were reset in 0.0.3. Review banners, sounds and exceptions. Privacy and Mattermost mutes are unchanged.")));
    ui.collapsing(t("Что нового в MatterFlow","What's new in MatterFlow"),|ui|{
        ui.label(small(t("Независимые счётчики в Dock и строке меню. Выбор источника имён. Обновлённые уведомления и обсуждения.","Independent Dock and menu bar badges, name priorities, updated notifications and threads.")));
    });
 }else if g.intro==Intro::Again{
    ui.label(small(t("Ваши настройки сохранены. Можно оставить их без изменений.","Your settings were preserved. You can leave them unchanged.")));
 }
 if web{ui.label(small(t("Имена в eXpress задаются в самом сервисе.","Names in eXpress are managed by that service.")));return;}
 ui.add_space(5.);
 ui.label(title(t("Имена сотрудников","Employee names"),16.));
 let owner=self.dock.controller(&self.state,g.page);
 let restricted=owner.is_some_and(|s|{
    let conf=&s.chat.extra.cfg;
    !conf.is_null() && (conf["LockTeammateNameDisplay"]==true || conf["LockTeammateNameDisplay"]=="true" || conf["ShowFullName"]==false || conf["ShowFullName"]=="false")
 });
 name_sources(ui,&mut g.employee_names,l,owner.is_some_and(|s|s.ad.active()),restricted,true);
 ui.separator();
 ui.collapsing(t("Орфография, быстрые реакции и подсказки","Spelling, quick reactions and tips"),|ui|{
 kit::toggle(ui,&mut g.spell.enabled,t("Проверять орфографию на устройстве","Check spelling on this device"));
 if g.spell.enabled{
 ui.horizontal_wrapped(|ui|{ui.checkbox(&mut g.spell.ru,t("Русский","Russian"));ui.checkbox(&mut g.spell.en,t("Английский","English"));});
 if !g.spell.ru&&!g.spell.en{g.spell.enabled=false;g.spell.ru=true;g.spell.en=true;}
 kit::toggle(ui,&mut g.spell.tech,t("Игнорировать технические обозначения","Ignore technical terms"));
 }
 kit::toggle(ui,&mut g.quick,t("Быстрые реакции в меню сообщения","Quick reactions in message menu"));
 ui.separator();
 ui.label(title(t("Попробуйте в чате","Try in chat"),16.));
 ui.label(small(t("Перетащите файл на другой чат, чтобы добавить его в черновик. Для отправки позже нажмите календарь у поля ввода.","Drag a file onto a chat to attach it to the draft. Use the calendar to schedule a message.")));
 kit::shortcut(ui,t("Глобальный поиск","Global search"),desktop_text!("Ctrl+K","⌘K"));
 kit::shortcut(ui,t("Сменить папку","Switch folder"),desktop_text!("Alt+↑ / ↓","⌥↑ / ↓"));
 kit::shortcut(ui,t("Новая строка","New line"),"Shift+Enter");
 });
 }
 }
 });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            if g.integration != 0 {
                if ui
                    .add(button(t("Назад к сервисам", "Back to services")))
                    .clicked()
                {
                    g.integration = 0;
                }
                return;
            }
            if ui
                .add_enabled(index>0, button(t("Назад", "Back")))
                .clicked()
            {
                g.step=pages[index-1];
            }
            if ui
                .add(Button::new(small(t("Пропустить всё", "Skip all"))).frame(false))
                .clicked()
            {
                *skip = true;
            }
            let remaining = ui.available_size_before_wrap().x;
            if remaining > 208. {
                ui.add_space(remaining - 202.);
            }
            let pass = ui.add(button(t("Пропустить", "Skip")));
            let b = ui.add(primary(if g.step == end {
                t("Готово", "Done")
            } else {
                t("Далее", "Next")
            }));
            qa_rect(ui, &self.state, "qa_guide_next", b.rect);
            if pass.clicked() || b.clicked() {
                g.skipped[g.step] = pass.clicked();
                if g.step == end {
                    *commit = true
                } else {
                    g.step=pages[index+1];
                }
            }
        });
    }
}
