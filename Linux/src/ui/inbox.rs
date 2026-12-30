use super::*;
use crate::controller::Chat;
use planner::{Operation, Plan};
fn unavailable(e: Error) -> bool {
    matches!(e, Error::Rejected(400) | Error::Forbidden | Error::Missing)
}
fn issue(lang: Lang, e: Error) -> String {
    if unavailable(e) {
        lang.t(
            "Планирование недоступно. Проверьте лицензию, разрешения и настройки сервера.",
            "Scheduling unavailable. Check your license, permissions and server settings.",
        )
        .into()
    } else {
        lang.error(e).to_string()
    }
}
pub(super) fn schedule_bar(ui: &mut Ui, s: &mut Controller, l: Lang, root: &str,channel:&str) {
    let c = &s.chat;
    let mut n = 0;
    let mut failed = 0;
    let mut first = None;
    for v in c.desk.queue(channel, root) {
        if v.error_code.is_empty() {
            n += 1;
            first.get_or_insert(v.scheduled_at);
        } else {
            failed += 1
        }
    }
    if n + failed == 0 {
        return;
    }
    let mut label = format!("{} {}", l.t("Запланировано", "Scheduled"), n);
    if let Some(at) = first {
        let time = planner::local_time(at);
        let day = if time.date() == planner::local_time(planner::now()).date() {
            l.t("сегодня в", "today at").to_string()
        } else {
            time.strftime("%d.%m").to_string()
        };
        label.push_str(&format!(" · {day} {}", time.strftime("%H:%M")));
    }
    if failed > 0 {
        label.push_str(&format!(" · {} {failed}", l.t("Ошибок", "Failed")))
    }
    if c.desk.schedule_issue.is_some() {
        label.push_str(" · !")
    }
    let (r, b) = kit::line(ui, 30.);
    let tint = if failed > 0 { bad_color() } else { acc_color() };
    mark(
        ui,
        r.left_center() + vec2(13., 0.),
        "calendar-clock",
        17.,
        tint,
    );
    truncated(
        ui,
        r.left_center() + vec2(31., 0.),
        &label,
        semibold(14.),
        tint,
        (r.width() - 55.).max(20.),
    );
    mark(
        ui,
        r.right_center() - vec2(11., 0.),
        "chevron-right",
        16.,
        tint,
    );
    qa_rect(
        ui,
        s,
        if root.is_empty() {
            "qa_queue"
        } else {
            "qa_thread_queue"
        },
        r,
    );
    if b.on_hover_text(label).clicked() {
        s.show_queue(root,channel.into())
    }
}
impl App {
    pub(super) fn scheduled_dialogs(&mut self, ctx: &Context, detached: bool) {
        let c = &self.state.chat;
        let root = c
            .desk
            .dialog
            .as_ref()
            .map(|d| d.post.root_id.as_str())
            .or_else(|| c.desk.queue_view.as_ref().map(|(_, r)| r.as_str()));
        if detached
            != (c.thread_ui.detached
                && root.is_some_and(|id| matches!(&c.panel,Panel::Thread(k) if k==id)))
        {
            return;
        }
        if c.desk.dialog.is_some() {
            self.plan_dialog(ctx);
            return;
        }
        let Some((ch, root)) = c.desk.queue_view.clone() else {
            return;
        };
        if !c.valid_slot(&crate::controller::slot(&ch,&root)) || !root.is_empty() && !matches!(&c.panel,Panel::Thread(k) if k==&root) {
            self.state.chat.desk.queue_view = None;
            return;
        }
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let s = &self.state;
        let mut close = false;
        let mut retry = false;
        let mut plan = None;
        let mut jump = None;
        let mut create = false;
        let modal=kit::modal("chat-queue").show(ctx,|ui|{
 kit::sheet(ctx,ui,510.);
 let mut queue:Vec<_>=c.desk.queue(&ch,&root).collect();
 queue.sort_by_key(|v|v.scheduled_at);
 ui.horizontal(|ui|{
  let (r,_)=ui.allocate_exact_size(Vec2::splat(28.),Sense::hover());mark(ui,r.center(),"calendar-clock",22.,acc_color());
  let caption=format!("{}  ·  {}",t("Запланированные","Scheduled"),queue.len());
  let (r,_)=ui.allocate_exact_size(vec2((ui.available_width()-78.).max(60.),34.),Sense::hover());truncated(ui,r.left_center(),&caption,semibold(18.),txt_color(),r.width());
  if s.running("schedule-list"){ui.add_sized(Vec2::splat(30.),Spinner::new());}else if tool(ui,"refresh-cw",t("Обновить","Refresh"),30.).clicked(){retry=true;}
  close=tool(ui,"x",t("Закрыть","Close"),30.).clicked();
 });
 let caption=if root.is_empty(){channel(c,&ch)}else{format!("{} · {}",channel(c,&ch),t("Обсуждение","Thread"))};
 ui.add(Label::new(small(caption)).truncate());
 ui.separator();
 if !c.enabled("ScheduledPosts"){ui.label(small(t("Сервер не поддерживает планирование.","Scheduling unavailable on this server.")));return}
 if let Some(e)=c.desk.schedule_issue{kit::error(ui,&issue(l,e));if ui.button(t("Повторить","Retry")).clicked(){retry=true}}
 let mut count=0;
 kit::scroll(ctx,("channel-queue",&ch,&root),195.).show(ui,|ui|{
let today=planner::local_time(planner::now()).date();
 let mut day=None;
 for p in queue{
 let time=planner::local_time(p.scheduled_at);
 let date=time.date();
 if day!=Some(date){
   day=Some(date);
   let label=if date==today{t("Сегодня","Today").to_owned()}else if today.tomorrow().ok()==Some(date){t("Завтра","Tomorrow").into()}else{time.strftime("%d.%m.%Y").to_string()};
   kit::section(ui,&label);
 }
  count+=1;
 ui.push_id(&p.id,|ui|{
 Frame::NONE.fill(field_color()).corner_radius(10).inner_margin(12).show(ui,|ui|{
 ui.set_width(ui.available_width());
 let compact=ui.available_width()<345.;
 ui.horizontal_top(|ui|{
 let clock=title(time.strftime("%H:%M").to_string(),16.).color(acc_color());
 if !compact{ui.add_sized([55.,24.],Label::new(clock.clone()));}
 let w=(ui.available_width()-42.).max(50.);
 ui.vertical(|ui|{
 ui.set_width(w);
 ui.spacing_mut().item_spacing.y=4.;
 if compact{ui.label(clock);}
  if !p.root_id.is_empty() && ui.link(t("К началу обсуждения","Go to thread root")).clicked(){jump=Some(p.root_id.clone());}
 let mut body=p.message.as_str();
 if let Some((id,text))=crate::controller::quote::parse(c,s.api.as_ref().map_or("",|a|&a.base),body){
 if ui.link(t("Цитата · К сообщению","Quote · Go to message")).clicked(){jump=Some(id.to_owned())}body=text;
 }
 if !body.is_empty(){rich::preview(ui,body,&mut self.media,&c.extra.emoji);}
 if let Some(files)=&p.file_ids && !files.is_empty(){ui.label(small(format!("{} · {}",t("Вложения","Attachments"),files.len())));}
 if p.recurring(){ui.label(small(t("Повторяется","Recurring")));}
 ui.horizontal_wrapped(|ui|{
 let failed=!p.error_code.is_empty();
 let (r,_)=ui.allocate_exact_size(Vec2::splat(16.),Sense::hover());
 mark(ui,r.center(),if failed{"circle-alert"}else{"clock-3"},14.,if failed{bad_color()}else{dim_color()});
  if !p.error_code.is_empty(){
 ui.colored_label(bad_color(),match p.error_code.as_str(){
 "channel_archived"=>t("Канал архивирован","Channel archived"),"no_channel_permission"|"no_channel_member"=>t("Нет доступа к каналу","No channel access"),"thread_deleted"=>t("Обсуждение удалено","Thread deleted"),"channel_not_found"=>t("Канал не найден","Channel not found"),_=>t("Ошибка отправки. Проверьте права и вложения.","Delivery failed. Check permissions and attachments.")});}
 else{ui.label(small(t("Ожидает отправки","Pending delivery")));}
 });
 });
  let menu=tool(ui,"ellipsis",t("Действия","Actions"),30.);
 if count==1{qa_rect(ui,s,"qa_plan_menu",menu.rect);}
 Popup::menu(&menu).show(|ui|{
 ui.set_width(226.);
 let can=!c.desk.schedule_issue.is_some_and(unavailable);
 for (op,label,shift) in [(Operation::Save,t("Изменить","Edit"),false),(Operation::Save,t("Перенести","Reschedule"),true),(Operation::Now,t("Отправить сейчас","Send now"),false)]{
 if !can || op==Operation::Now&&p.recurring(){continue}
 if kit::command(ui,if shift{"calendar-clock"}else if op==Operation::Now{"send"}else{"pencil"},label,false,false).clicked(){let mut d=Plan::change(p.clone(),true,op);d.move_only=shift;plan=Some(d);ui.close()}
 }
 if !p.message.is_empty()&&kit::command(ui,"copy",t("Скопировать текст","Copy text"),false,false).clicked(){ctx.copy_text(p.message.clone());ui.close()}
 if can{ui.separator();if kit::command(ui,"trash-2",t("Отменить отправку","Cancel delivery"),true,false).clicked(){plan=Some(Plan::change(p.clone(),true,Operation::Cancel));ui.close()}}
 });
 });
 });
 });
 }
 if count==0 && !s.running("schedule-list") && c.desk.schedule_issue.is_none() && c.desk.loaded{
 kit::empty(ui,"calendar-clock",t("Нет запланированных сообщений","Nothing scheduled"));
 ui.vertical_centered(|ui|{create=ui.add(primary(t("Запланировать сообщение","Schedule message"))).clicked();});
 }
 });
 });
        let s = &mut self.state;
        if create {
            s.chat.desk.queue_view = None;
            s.chat.plan(true, root,ch);
            return;
        }
        if retry {
            s.fetch_work(true)
        }
        if close || modal.should_close() || jump.is_some() {
            s.chat.desk.queue_view = None
        }
        if let Some(id) = jump {
            s.jump(id)
        }
        if let Some(d) = plan {
            s.error = None;
            s.chat.desk.dialog = Some(d)
        }
    }
}

fn channel(c: &Chat, id: &str) -> String {
    c.channels
        .iter()
        .find(|ch| ch.id == id)
        .map(|ch| ch.title(&c.me.id, &c.users))
        .unwrap_or_else(|| short(id))
}
fn when(at: i64) -> String {
    planner::local_time(at)
        .strftime("%d.%m.%Y %H:%M")
        .to_string()
}
fn snippet(s: &str) -> String {
    s.chars()
        .take(180)
        .collect::<String>()
        .replace(['\n', '\r'], " ")
}
impl App {
    pub(super) fn shelf_ui(&mut self, ctx: &Context) {
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let s = &mut self.state;
        let page = s.chat.desk.page;
        let scheduled = page == Shelf::Scheduled;
        let mut next = None;
        let mut open = None;
        let mut plan = None;
        CentralPanel::default().frame(Frame::NONE.fill(bg_color()).inner_margin(20)).show(ctx,|ui|{
 ui.horizontal(|ui|{
 if tool(ui,"arrow-left",t("Назад","Back"),32.).clicked(){next=Some(Shelf::Chat)}
 ui.label(title(if scheduled{t("Запланированные","Scheduled")}else{t("Черновики","Drafts")},22.));
 ui.with_layout(Layout::right_to_left(Align::Center),|ui|{
 if tool(ui,"refresh-cw",t("Обновить","Refresh"),32.).clicked(){next=Some(page)}
 if s.running("schedule-list")||s.running("worklist")||s.running("tracked")||s.running("readall"){ui.spinner();}
 });
 });
 ui.add_space(6.);
 ui.horizontal_wrapped(|ui|{
 if ui.selectable_label(!scheduled,t("Черновики","Drafts")).clicked(){next=Some(Shelf::Drafts)}
 if ui.selectable_label(scheduled,t("Запланированные","Scheduled")).clicked(){next=Some(Shelf::Scheduled)}
 ui.add(TextEdit::singleline(&mut s.chat.desk.filter).hint_text(t("Поиск по тексту и чату","Filter by text or chat")).desired_width(240.).margin(8));
 });
 if let Some(e)=s.error{ui.colored_label(bad_color(),lang.error(e));}
 if let Some(note)=&s.chat.desk.note{ui.colored_label(ok_color(),note);}
 ui.add_space(8.);
 let c=&s.chat;
 let q=c.desk.filter.trim().to_lowercase();
 if scheduled&&!c.enabled("ScheduledPosts"){kit::empty(ui,"calendar-clock",t("Отложенная отправка недоступна на этом сервере","Scheduling is unavailable on this server"));return}
 if scheduled && let Some(e)=c.desk.schedule_issue{kit::error(ui,&issue(lang,e));}
 let rows=if scheduled{&c.desk.planned}else{&c.desk.drafts};
 let mut visible=0;
 ScrollArea::vertical().id_salt(("drafts",&c.team,scheduled)).show(ui,|ui|{
 if !scheduled{
 for (key,body) in c.drafts.entries(){let (id,root)=key.split_once(':').unwrap_or((key,""));
 if !c.channels.iter().any(|ch|ch.id==id){continue;}
 let label=channel(c,id);
 if !q.is_empty()&&!body.to_lowercase().contains(&q)&&!label.to_lowercase().contains(&q){continue}
 visible+=1;
 if icons::nav(ui,"square-pen",&format!("{} · {}    {}",if root.is_empty(){t("На этом ПК","Local")}else{t("Обсуждение","Thread")},label,snippet(body)),false,0).clicked(){open=Some((id.to_owned(),root.to_owned()));}
 }
 }
 for post in rows{
 let label=channel(c,&post.channel_id);
 if !q.is_empty()&&!post.message.to_lowercase().contains(&q)&&!label.to_lowercase().contains(&q){continue}
 visible+=1;
 Frame::NONE.fill(surface_color()).corner_radius(12).inner_margin(14).show(ui,|ui|{
 ui.set_width(ui.available_width());
 if scheduled&&post.scheduled_at>0&&post.error_code.is_empty()&&post.processed_at==0{ui.horizontal(|ui|{
 let (r,_)=ui.allocate_exact_size(Vec2::splat(18.),Sense::hover());mark(ui,r.center(),"clock-3",16.,acc_color());
 ui.label(small(t("В расписании","Scheduled")));
 });}
 ui.add(Label::new(title(format!("{}    ·    {}",label,when(if scheduled{post.scheduled_at}else{post.update_at})),15.)).truncate());
 if !post.root_id.is_empty(){ui.label(small(t("Ответ в обсуждении","Thread reply")));}
 rich::preview(ui,&post.message,&mut self.media,&c.extra.emoji);
 if let Some(ids)=&post.file_ids && !ids.is_empty(){ui.label(small(format!("{}  {}",t("Вложений","Files"),ids.len())));}
 if !post.error_code.is_empty(){ui.colored_label(bad_color(),match post.error_code.as_str(){
 "channel_archived"=>"Канал архивирован","no_channel_permission"|"no_channel_member"=>"Нет доступа к каналу","thread_deleted"=>"Обсуждение удалено","channel_not_found"=>"Канал не найден",_=>"Сервер не отправил сообщение. Проверьте права и вложения."});}
 ui.horizontal_wrapped(|ui|{
 if ui.add(button(t("Изменить","Edit"))).clicked(){plan=Some(Plan::change(post.clone(),scheduled,Operation::Save));}
 if !post.recurring(){
 if scheduled&&ui.add(button(t("Отправить сейчас","Send now"))).clicked(){plan=Some(Plan::change(post.clone(),true,Operation::Now));}
 if !scheduled {
    let key=crate::controller::slot(&post.channel_id,&post.root_id);
    let local=c.drafts.has(&key) || c.attached.contains_key(&key);
    let label=if local {t("Открыть локальную версию","Open local version")}else{t("В редактор","Compose")};
    if ui.add(button(label)).clicked(){open=Some((post.channel_id.clone(),post.root_id.clone()));}
    if local {
        ui.label(small(t("Серверную версию можно открыть через «Изменить».","Use Edit for the server version.")));
    }
 }
 }else{ui.label(small(t("Повторяющееся сообщение","Recurring message")));}
 if ui.add(button(if scheduled{t("Отменить отправку","Cancel delivery")}else{t("Удалить","Delete")})).clicked(){plan=Some(Plan::change(post.clone(),scheduled,Operation::Cancel));}
 });
 });
 }
 if visible==0&&(!scheduled||c.desk.schedule_issue.is_none()&&!s.running("schedule-list"))&&!s.running("worklist")&&!c.desk.failed{kit::empty(ui,if scheduled{"calendar-clock"}else{"square-pen"},if scheduled{t("Нет запланированных сообщений","Nothing scheduled")}else{t("Нет черновиков","No drafts")});}
 });
 });
        if let Some(p) = next {
            if p == Shelf::Chat {
                s.dismiss()
            } else {
                s.shelf(p)
            }
        }
        if let Some((id, root)) = open {
            let key = crate::controller::slot(&id, &root);
            if !s.chat.channels.iter().any(|c| c.id == id) {
                s.error = Some(Error::Forbidden);
                return;
            }
            if page == Shelf::Drafts
                && let Some(p) = s
                    .chat
                    .desk
                    .drafts
                    .iter()
                    .find(|p| p.channel_id == id && p.root_id == root)
                && !s.chat.drafts.has(&key)
                && !s.chat.attached.contains_key(&key)
            {
                let msg = if let Some((id, body)) = s
                    .api
                    .as_ref()
                    .and_then(|a| crate::controller::quote::parse(&s.chat, &a.base, &p.message))
                {
                    s.chat.drafts.1.insert(key.clone(), id.into());
                    body
                } else {
                    &p.message
                };
                *s.chat.drafts.text(&key) = msg.to_string();
                let files: Vec<_> = p
                    .file_ids
                    .iter()
                    .flatten()
                    .enumerate()
                    .map(|(i, f)| crate::controller::Attachment {
                        stamp: None,
                        _lease: None,
                        id: rand::random(),
                        path: format!("Вложение {}", i + 1).into(),
                        image: None,
                        uploaded: Some(f.clone()),
                    })
                    .collect();
                if !files.is_empty() {
                    s.chat.attached.insert(key, files);
                }
            }
            s.open(id);
            if !root.is_empty() {
                s.thread(root)
            }
            self.focus = true;
        }
        if plan.is_some() {
            s.chat.desk.dialog = plan;
        }
    }
    pub(super) fn reminder_dialog(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        if let Some((ch, at, start)) = &s.chat.reminder_ack {
            if start.elapsed() >= Duration::from_secs(4) {
                s.chat.reminder_ack = None;
            } else if *ch == s.chat.current {
                let when = planner::in_zone(*at, &planner::reminder_zone(&s.chat.me))
                    .strftime("%d.%m.%Y %H:%M");
                Area::new(Id::new("personal_reminder"))
                    .anchor(Align2::CENTER_TOP, [0., 66.])
                    .interactable(false)
                    .order(Order::Foreground)
                    .show(ctx, |ui| {
                        Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(format!("{}  {when}", t("Напоминание", "Reminder")));
                        });
                    });
                ctx.request_repaint_after(Duration::from_secs(4).saturating_sub(start.elapsed()));
            }
        }
        if s.running("reminder") {
            return;
        }
        let Some(mut d) = s.chat.reminder.take() else {
            return;
        };
        if d.picker != 0 && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            d.picker = 0
        }
        let mut cancel = false;
        let mut apply = false;
        let modal = kit::modal("remind_at").show(ctx, |ui| {
            kit::sheet(ctx, ui, 425.);
            cancel = kit::heading(ui, l, t("Напомнить", "Remind me"), false).1;
            let mut valid = false;
            kit::scroll(ctx, "remind_body", 164.).show(ui, |ui| {
                valid = time_fields(ui, &mut d, l, s.isolated, true);
                if let Some(e) = s.chat.reminder_error {
                    let msg = match e {
                        Error::Forbidden | Error::Unauthorized => t(
                            "Нет доступа к сообщению или напоминаниям.",
                            "Access to the post or reminders was denied.",
                        )
                        .into(),
                        Error::Missing | Error::Rejected(405 | 501) => t(
                            "Сообщение или функция напоминаний недоступны.",
                            "Post or reminders unavailable.",
                        )
                        .into(),
                        Error::Rejected(400) => t(
                            "Сервер отклонил напоминание. Проверьте дату и время.",
                            "Reminder rejected. Check date and time.",
                        )
                        .into(),
                        _ => l.error(e),
                    };
                    kit::error(ui, &msg)
                }
            });
            ui.add_space(6.);
            let label = format!(
                "{} {} {} {}",
                t("Напомнить", "Remind me on"),
                d.date,
                t("в", "at"),
                d.time
            );
            apply = ui
                .add_enabled_ui(valid && d.picker == 0, |ui| {
                    ui.add_sized([ui.available_width(), 40.], primary(&label))
                        .clicked()
                })
                .inner;
        });
        if cancel || modal.should_close() {
            s.chat.reminder_error = None;
            return;
        }
        if apply
            && let Some(at) =
                planner::parse_in(&d.date, &d.time, &d.zone).filter(|at| *at > planner::now())
        {
            s.set_reminder(d.post.id.clone(), at);
        }
        s.chat.reminder = Some(d);
    }
    pub(super) fn plan_dialog(&mut self, ctx: &Context) {
        let lang = self.lang;
        let t = |a, b| lang.t(a, b);
        let s = &mut self.state;
        let busy = s.running("worksave");
        let mut ok = false;
        let mut cancel = false;
        let c = &mut s.chat;
        let support =
            c.enabled("ScheduledPosts") && !c.desk.schedule_issue.is_some_and(unavailable);
        let isolated = s.isolated;
        let Some(mut plan) = c.desk.dialog.take() else {
            return;
        };
        let d = &mut plan;
        if d.picker != 0 && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            d.picker = 0
        }
        let is_save = d.action == Operation::Save;
        let scheduled = d.scheduled;
        let title_text = match d.action {
            Operation::Cancel => t("Подтвердите удаление", "Confirm removal"),
            Operation::Now => t("Отправить сейчас?", "Send now?"),
            Operation::Save if d.move_only => t("Перенести отправку", "Reschedule"),
            Operation::Save if scheduled => t("Запланировать сообщение", "Schedule message"),
            _ => t("Черновик на сервере", "Server draft"),
        };
        let modal=kit::modal("schedule").show(ctx,|ui|{
 kit::sheet(ctx,ui,458.);
 cancel=kit::heading(ui,lang,title_text,false).1;
 let mut valid=!scheduled ||support;
 kit::scroll(ctx,"plan_body",180.).show(ui,|ui|{
            ui.add_enabled_ui(!busy, |ui| {
                if is_save {
                    if d.move_only{rich::preview(ui,&d.post.message,&mut self.media,&c.extra.emoji);}else{
 let key=Id::new(("planned",&d.post.channel_id,&d.post.root_id,&d.post.id));
ui.horizontal_wrapped(|ui|{
 editor::toggle(ui,key,lang);
 ui.label(small(channel(c,&d.post.channel_id)));
 if !d.post.root_id.is_empty(){ui.label(small(t("В ветку","Thread")));}
});
if let Some(id)=&d.quote{
 let (r,_)=ui.allocate_exact_size(vec2(ui.available_width(),48.),Sense::hover());
 if feed::quote_card(ui,&mut self.media,c,s.api.as_ref().map_or("",|a|&a.base),id,lang,r,true).1{d.quote=None}
}
Frame::NONE.fill(field_color()).corner_radius(10).show(ui,|ui|{
 editor::Field{id:key,lang,hint:t("Текст сообщения","Message"),size:self.dock.cfg.text_size,focus:false,images:false,submit:None}.show(ui,&mut d.post.message,&mut self.media,&c.extra.emoji);
});
                    }
 if scheduled {
                    valid=time_fields(ui,d,lang,isolated,false);
 if !support{valid=false;kit::error(ui,&issue(lang,c.desk.schedule_issue.unwrap_or(Error::Missing)));}
 } else if d.from_composer {
                        ui.label(small(t(
                            "Сохранение заменит черновик этого чата или треда на сервере.",
                            "Saving replaces the server draft for this conversation.",
                        )));
                    }
                } else {
                    rich::preview(ui,&d.post.message,&mut self.media,&c.extra.emoji);
                }
                let files = d.post.file_ids.as_ref().map_or(0, Vec::len)
                    + if d.from_composer {
                        c.attached.get(&crate::controller::slot(&d.post.channel_id,&d.post.root_id)).map_or(0, Vec::len)
                    } else {
                        0
                    };
                if files > 0 {
                    ui.label(small(format!("{}  {files}", t("Вложений", "Files"))));
                }
                valid &= !is_save || !d.post.message.trim().is_empty() || files > 0;
                if let Some(e) = s.error {
                    if scheduled&&matches!(e,Error::Rejected(400)){kit::error(ui,t("Сервер отклонил расписание (HTTP 400). Проверьте дату и доступность функции. Черновик сохранён.","Server rejected the schedule (HTTP 400). Check the time and feature availability. Draft retained."));}else{ui.colored_label(bad_color(), lang.error(e));}
                    if e.uncertain() {
                        ui.label(small(t("Результат не подтверждён. Сверьте расписание на сервере перед повтором.","Unconfirmed. Check the refreshed schedule before retrying.")));
                        valid = false;
                    }
                }
                });});
 ui.add_space(4.);
 let label=match d.action{
 Operation::Save if scheduled&&ui.available_width()<330.=>format!("{}  {}",t("Запланировать","Schedule"),d.time),
 Operation::Save if scheduled=>format!("{}  {}  {}  {}",t("Запланировать на","Schedule for"),d.date,t("в","at"),d.time),
 Operation::Save=>t("Сохранить","Save").into(),Operation::Now=>t("Отправить","Send").into(),Operation::Cancel=>t("Удалить","Remove").into()};
 if scheduled && !support {valid=false;}
 ok=ui.add_enabled_ui(!busy&&valid&&d.picker==0,|ui|ui.add_sized([ui.available_width(),40.],primary(&label)).clicked()).inner;
 if busy{ui.spinner();ui.add(ProgressBar::new(s.progress.fraction()));}
 });
        if !busy && (cancel || modal.should_close()) {
            if d.from_composer && d.post.message != d.original {
                *c.drafts.text(&crate::controller::slot(
                    &d.post.channel_id,
                    &d.post.root_id,
                )) = d.post.message.clone();
            }
            if d.from_composer {
                let key = crate::controller::slot(&d.post.channel_id, &d.post.root_id);
                if let Some(id) = d.quote.take() {
                    c.drafts.1.insert(key, id);
                } else {
                    c.drafts.1.remove(&key);
                }
            }
            return;
        }
        s.chat.desk.dialog = Some(plan);
        if ok {
            s.commit_work()
        }
    }
}
fn time_fields(ui: &mut Ui, d: &mut Plan, l: Lang, isolated: bool, reminder: bool) -> bool {
    let t = |a, b| l.t(a, b);
    let n = planner::now();
    ui.ctx().request_repaint_after(Duration::from_millis(
        60000 - (n + 5000).rem_euclid(60000) as u64,
    ));
    for day in [true, false] {
        let which = if day { 1 } else { 2 };
        let row = ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(24., 46.), Sense::hover());
            mark(
                ui,
                r.center(),
                if day { "calendar-days" } else { "clock-3" },
                19.,
                acc_color(),
            );
            let width = (ui.available_width() - 44.).max(60.);
            let field = ui
                .allocate_ui_with_layout(vec2(width, 54.), Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 0.;
                    ui.label(small(if day {
                        if reminder {
                            t("Дата", "Date")
                        } else {
                            t("Дата отправки", "Delivery date")
                        }
                    } else {
                        if reminder {
                            t("Время", "Time")
                        } else {
                            t("Время отправки", "Delivery time")
                        }
                    }));
                    let (field, hint, limit) = if day {
                        (&mut d.date, t("ДД.ММ.ГГГГ", "DD.MM.YYYY"), 10)
                    } else {
                        (&mut d.time, t("ЧЧ:ММ", "HH:MM"), 5)
                    };
                    ui.add(
                        TextEdit::singleline(field)
                            .hint_text(hint)
                            .char_limit(limit)
                            .font(semibold(17.))
                            .frame(false)
                            .desired_width(width - 8.)
                            .margin(2),
                    )
                })
                .inner;
            let b = tool(
                ui,
                if d.picker == which {
                    "chevron-up"
                } else {
                    "chevron-down"
                },
                if day {
                    t("Календарь", "Calendar")
                } else {
                    t("Выбрать время", "Select time")
                },
                32.,
            );
            if isolated {
                ui.ctx().data_mut(|mem| {
                    mem.insert_temp(Id::new(if day { "qa_calendar" } else { "qa_time" }), b.rect)
                });
            }
            if field.changed() {
                d.picker = 0
            }
            (
                b.clicked(),
                field.clicked()
                    || field.has_focus()
                        && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)),
            )
        });
        if row.inner.0 || row.inner.1 || row.response.interact(Sense::click()).clicked() {
            d.picker = if d.picker == which && !row.inner.1 {
                0
            } else {
                which
            };
            d.reveal = true;
        }
        if d.picker == which {
            let mut picked = false;
            if day {
                // Keep the month, navigation and weekdays in the same viewport as the dates.
                // Only the enclosing sheet scrolls when a short window cannot fit everything.
                let month = ui.scope(|ui| {
                    picked = calendar(
                        ui,
                        &mut d.date,
                        l,
                        d.reveal,
                        planner::in_zone(n, &d.zone).date(),
                    );
                });
                if d.reveal {
                    ui.scroll_to_rect_animation(
                        month.response.rect,
                        None,
                        style::ScrollAnimation::none(),
                    );
                }
            } else {
                ScrollArea::vertical()
                    .id_salt(("schedule_choices", which))
                    .max_height((ui.ctx().content_rect().height() * 0.32).clamp(115., 235.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        let cols = if ui.available_width() >= 265. { 4 } else { 2 };
                        let w = (ui.available_width() - 8.) / cols as f32 - 4.;
                        ui.spacing_mut().item_spacing = vec2(4., 3.);
                        let current =
                            jiff::civil::Time::strptime(planner::TIME, &d.time).unwrap_or_default();
                        let nearest = current.hour() as usize * 4 + current.minute() as usize / 15;
                        let mut last = None;
                        for row in 0..96 / cols {
                            ui.horizontal(|ui| {
                                for j in 0..cols {
                                    let i = row * cols + j;
                                    let v = format!("{:02}:{:02}", i / 4, i % 4 * 15);
                                    let future = planner::parse_in(&d.date, &v, &d.zone)
                                        .is_some_and(|at| at > n + 5000);
                                    let b = ui.add_enabled(
                                        future,
                                        Button::selectable(v == d.time, &v).min_size(vec2(w, 30.)),
                                    );
                                    if future && d.reveal && i >= nearest && last.is_none() {
                                        last = Some(b.rect);
                                        b.request_focus()
                                    }
                                    if isolated && i == 95 {
                                        ui.ctx().data_mut(|mem| {
                                            mem.insert_temp(
                                                Id::new("qa_last_time"),
                                                b.rect.intersect(ui.clip_rect()),
                                            )
                                        });
                                    }
                                    if b.clicked() {
                                        d.time = v;
                                        picked = true
                                    }
                                }
                            });
                        }
                        if let Some(r) = last {
                            ui.scroll_to_rect_animation(
                                r,
                                Some(Align::Center),
                                style::ScrollAnimation::none(),
                            )
                        }
                    });
            }
            if d.reveal {
                ui.ctx().request_repaint()
            }
            d.reveal = false;
            if picked {
                d.picker = 0;
            }
        }
        if day {
            ui.separator();
        }
    }

    if d.picker != 1 || ui.ctx().content_rect().height() >= 600. {
        ui.horizontal_wrapped(|ui| {
            for (label, ms) in [
                (t("Через 30 мин", "In 30 min"), n + 1800000),
                (t("Через час", "In 1 hour"), n + 3600000),
            ] {
                if ui.add(button(label).corner_radius(14)).clicked() {
                    let z = planner::in_zone(ms, &d.zone);
                    d.date = z.strftime(planner::DATE).to_string();
                    d.picker = 0;
                    d.time = z.strftime(planner::TIME).to_string();
                }
            }
            if ui
                .add(button(t("Завтра в 09:00", "Tomorrow 09:00")).corner_radius(14))
                .clicked()
                && let Ok(day) = planner::in_zone(n, &d.zone).date().tomorrow()
            {
                d.date = day.strftime(planner::DATE).to_string();
                d.picker = 0;
                d.time = "09:00".into();
            }
        });
    }
    if let Some(at) = planner::parse_in(&d.date, &d.time, &d.zone).filter(|at| *at > n + 5000) {
        let zone = planner::in_zone(at, &d.zone);
        ui.label(small(format!(
            "{}   ·   {}",
            if reminder {
                t("Часовой пояс", "Time zone")
            } else {
                t("Местное время", "Local time")
            },
            zone.strftime("%Z   UTC%:z")
        )));
        true
    } else {
        kit::error(
            ui,
            t(
                "Выберите будущую дату и однозначное местное время.",
                "Choose a future, unambiguous date and time.",
            ),
        );
        false
    }
}
fn calendar(
    ui: &mut Ui,
    value: &mut String,
    l: Lang,
    reveal: bool,
    today: jiff::civil::Date,
) -> bool {
    let mut picked = false;
    let current = jiff::civil::Date::strptime(planner::DATE, &*value).unwrap_or(today);
    let key = ui.id().with(("month", &*value));
    let mut month = ui
        .data(|d| d.get_temp::<jiff::civil::Date>(key))
        .unwrap_or(current.first_of_month());
    let compact = ui.ctx().content_rect().height() < 600.;
    let h = if compact { 24. } else { 29. };
    ui.spacing_mut().item_spacing = vec2(4., 2.);
    ui.spacing_mut().interact_size.y = h;
    ui.spacing_mut().button_padding.y = 2.;
    let cell = ((ui.available_width() - 24.) / 7.).floor();
    ui.horizontal(|ui| {
        if tool(ui, "chevron-left", l.t("Назад", "Previous"), 28.).clicked()
            && let Ok(d) = month.yesterday()
        {
            month = d.first_of_month()
        }
        let names = if l.0 {
            [
                "January",
                "February",
                "March",
                "April",
                "May",
                "June",
                "July",
                "August",
                "September",
                "October",
                "November",
                "December",
            ]
        } else {
            [
                "Январь",
                "Февраль",
                "Март",
                "Апрель",
                "Май",
                "Июнь",
                "Июль",
                "Август",
                "Сентябрь",
                "Октябрь",
                "Ноябрь",
                "Декабрь",
            ]
        };
        ui.add_sized(
            [(ui.available_width() - 32.).max(100.), 30.],
            Label::new(title(
                format!("{}  {}", names[month.month() as usize - 1], month.year()),
                15.,
            )),
        );
        if tool(ui, "chevron-right", l.t("Дальше", "Next"), 28.).clicked()
            && let Ok(d) = month.last_of_month().tomorrow()
        {
            month = d
        }
    });
    ui.data_mut(|d| d.insert_temp(key, month));
    ui.horizontal(|ui| {
        for day in if l.0 {
            ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"]
        } else {
            ["Пн", "Вт", "Ср", "Чт", "Пт", "Сб", "Вс"]
        } {
            ui.add_sized([cell, 24.], Label::new(small(day)));
        }
    });
    let offset = month.weekday().to_monday_zero_offset();

    for row in 0..6 {
        if row * 7 - offset >= month.days_in_month() {
            break;
        }
        ui.horizontal(|ui| {
            for i in 0..7 {
                let n = row * 7 + i - offset + 1;
                if !(1..=month.days_in_month()).contains(&n) {
                    ui.allocate_space(vec2(cell, h));
                    continue;
                }
                if let Ok(date) = jiff::civil::Date::new(month.year(), month.month(), n) {
                    let b = ui.add_enabled(
                        date >= today,
                        Button::selectable(date == current, n.to_string()).min_size(vec2(cell, h)),
                    );
                    if date == current && reveal && date >= today {
                        b.request_focus();
                    }
                    if b.clicked() {
                        *value = date.strftime(planner::DATE).to_string();
                        picked = true;
                    }
                }
            }
        });
    }
    picked
}
