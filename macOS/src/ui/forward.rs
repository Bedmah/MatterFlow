use super::*;
use crate::controller::Chat;

fn stage(c: &mut Chat, base: &str, post: &str, target: &str) -> bool {
    if c.removals.contains(post)
        || c.outbox.contains_key(target)
        || !c.members.contains_key(target)
        || !c
            .channels
            .iter()
            .any(|ch| ch.id == target && ch.delete_at == 0)
    {
        return false;
    }
    let Some(link) = c.permalink(base, post) else {
        return false;
    };
    let text = c.drafts.text(target);
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n')
    }
    text.push_str(&link);
    text.push('\n');
    true
}
impl App {
    pub(super) fn forward_sheet(&mut self, ctx: &Context) {
        let s = &mut self.state;
        let c = &mut s.chat;
        let Some((post, mut filter)) = c.forward.take() else {
            return;
        };
        let Some(api) = s.api.as_ref() else { return };
        if c.removals.contains(&post) {
            return;
        }
        let l = self.lang;
        let t = |a, b| l.t(a, b);
        let mut dest = None;
        let mut close = false;
        let modal=kit::modal("forward-link").show(ctx,|ui|{
            kit::sheet(ctx,ui,420.);
            close=kit::heading(ui,l,t("Переслать сообщение","Forward message"),false).1;
            ui.label(small(t("Ссылка появится в черновике. Прочитать оригинал смогут только участники исходного чата.","Adds a link to the draft. Only people with access can read the original.")));
            let input=kit::search(ui,&mut filter,t("Найти чат или собеседника","Find a chat or person"));
            if ctx.memory(|m|m.focused().is_none()){input.request_focus();}
            let q=filter.trim().to_lowercase();
            let mut rows:Vec<_>=c.channels.iter().filter(|ch|ch.delete_at==0 && c.members.contains_key(&ch.id) && !c.outbox.contains_key(&ch.id))
                .filter_map(|ch|{
                    let name=ch.title(&c.me.id,&c.users);
                    let peer=ch.peer(&c.me.id).and_then(|id|c.users.get(id));
                    if !q.is_empty() && !name.to_lowercase().contains(&q) && !ch.name.to_lowercase().contains(&q)
                        && !peer.is_some_and(|u|u.username.to_lowercase().contains(q.trim_start_matches('@'))){return None}
                    Some((ch,name,peer))
                }).collect();
            rows.sort_by_key(|(ch,_,_)|std::cmp::Reverse(c.row_time(ch)));
            if rows.is_empty(){kit::empty(ui,"search",t("Чаты не найдены","No chats found"))}
            ScrollArea::vertical().id_salt(("forward",&c.dm_scope,&post)).max_height((ctx.content_rect().height()-240.).clamp(72.,380.))
                .show_rows(ui,42.,rows.len(),|ui,range|for i in range{
                    let (ch,name,peer)=&rows[i];
                    let (r,b)=kit::line(ui,42.);

                    if b.hovered(){ui.painter().rect_filled(r,8,field_color());}
                    let at=r.left_center()+vec2(21.,0.);
                    if let Some(u)=peer{self.media.face(ui,at,16.,u,None)}
                    else {mark(ui,at,match ch.kind.as_str(){"G"=>"users-round","P"=>"lock",_=>"hash"},18.,dim_color())}
                    truncated(ui,at+vec2(26.,0.),name,semibold(14.),txt_color(),r.width()-82.);
                    mark(ui,r.right_center()-vec2(14.,0.),"chevron-right",16.,dim_color());
                    if b.on_hover_cursor(CursorIcon::PointingHand).clicked(){dest=Some(ch.id.clone())}
                });
        });
        if let Some(id) = dest {
            if stage(c, &api.base, &post, &id) {
                s.open(id);
                self.focus = true;
            } else {
                s.error = Some(Error::Forbidden)
            }
        } else if !close && !modal.should_close() {
            c.forward = Some((post, filter))
        }
    }
}

#[test]
fn forward_link_keeps_draft_and_never_queues_send() {
    let mut c = Chat::default();
    let post = "p".repeat(26);
    c.team = "team".into();
    c.teams.push(Team {
        id: "team".into(),
        name: "my-team".into(),
        display_name: String::new(),
    });
    c.channels.push(Channel {
        id: "dest".into(),
        kind: "D".into(),
        ..Default::default()
    });
    let base = "https://example.test";
    assert!(!stage(&mut c, base, &post, "dest"));
    c.members.insert("dest".into(), Membership::default());
    *c.drafts.text("dest") = "**текст**".into();
    assert!(stage(&mut c, base, &post, "dest"));
    assert_eq!(
        c.drafts.get("dest"),
        format!("**текст**\n{base}/my-team/pl/{post}\n")
    );
    assert!(c.outbox.is_empty());
}
