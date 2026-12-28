// A row can stay visible for hours without ever being opened. Refresh only
// outstanding direct-message previews. Never send a view or mark from here.
#[derive(Default)]
struct SidebarChecks {
    next: Option<Instant>,
    checked: HashMap<String, (String, Instant)>,
}
pub(super) struct SidebarResult {
    epoch: u64,
    channel: String,
    post: String,
    plugin: Option<Result<Option<(String, i64)>>>,
    standard: Option<Result<Option<ResultSet>>>,
}

impl Controller {
    pub fn sidebar_receipts(&mut self, rows: &[usize]) {
        if rows.is_empty()
            || self.paused
            || !self.foreground
            || !self.chat.online
            || self.running("receipt-sidebar")
            || self.api.is_none()
        {
            return;
        }
        let now = Instant::now();
        if let Some(wait) = self
            .receipts
            .sidebar
            .next
            .and_then(|t| t.checked_duration_since(now))
        {
            self.ctx.request_repaint_after(wait);
            return;
        }
        let c = &self.chat;
        let b = &self.receipts;
        let plugin = b.dm.ready()
            && !matches!(
                b.dm.support,
                Support::Denied | Support::Route | Support::Unsupported
            )
            && !self.running("receipt-dm");
        let mut next = None;
        // All visible outstanding DM previews have the same freshness target.
        let choice = rows
            .iter()
            .filter_map(|&i| {
                let ch = c.channels.get(i)?;
                if ch.id == c.current && !c.parked_chat || !c.members.contains_key(&ch.id) {
                    return None;
                }
                let who = ch.peer(&c.me.id).filter(|id| valid(id) && *id != c.me.id)?;
                let p = c.preview_post(ch)?;
                if !p.root_id.is_empty() || b.preview_mark(c, ch, p) != Some(Mark::Sent) {
                    return None;
                }
                let previous = b
                    .sidebar
                    .checked
                    .get(&ch.id)
                    .filter(|(id, _)| id == &p.id)
                    .map(|(_, t)| *t);
                let delay = 10;
                let standard = b.progress.cache.get(&ch.id).is_none_or(|d| {
                    !matches!(d.gate.support, Support::Denied)
                        && d.gate.ready()
                        && (!d.unavailable || previous.is_none())
                });
                if !plugin && !standard {
                    if let Some(t) = b
                        .progress
                        .cache
                        .get(&ch.id)
                        .and_then(|d| d.gate.retry)
                        .filter(|t| *t > now)
                    {
                        next = Some(next.map_or(t, |v: Instant| v.min(t)));
                    }
                    return None;
                }
                if let Some(t) = previous
                    .map(|t| t + Duration::from_secs(delay))
                    .filter(|t| *t > now)
                {
                    next = Some(next.map_or(t, |v: Instant| v.min(t)));
                    return None;
                }
                Some((previous, ch, who, p, standard))
            })
            .min_by_key(|(previous, _, _, p, _)| (*previous, std::cmp::Reverse(p.create_at)));
        let Some((_, ch, who, p, standard)) = choice else {
            // Short scan cooldown also covers many identical frames while typing.
            self.receipts.sidebar.next = Some(next.map_or(now + Duration::from_millis(500), |t| t.min(now + Duration::from_millis(500))));
            if let Some(t) = next {
                self.ctx
                    .request_repaint_after(t.saturating_duration_since(now))
            }
            return;
        };
        let api = self.api.clone().unwrap();
        let b = &mut self.receipts;
        let probe = if standard && b.progress.ensure_dialog(c, ch, &api.base, who).is_some() {
            let d = b.progress.cache.get_mut(&ch.id).unwrap();
            d.used = now;
            d.tracker.begin([message(p)])
        } else {
            None
        };
        let id = ch.id.clone();
        let post = p.id.clone();
        let at = p.create_at;
        let who = who.to_owned();
        let epoch = self.serial_session;
        let me = c.me.id.clone();
        b.sidebar
            .checked
            .retain(|_, (_, t)| now.duration_since(*t) < Duration::from_secs(1800));
        b.sidebar.checked.insert(id.clone(), (post.clone(), now));
        // Spread requests across the interval. One active job per account,
        // never start a burst when a folder full of old chats is shown.
        let delay = Duration::from_millis((10_000 / rows.len().max(1) as u64).clamp(750, 2000));
        b.sidebar.next = Some(now + delay);
        self.ctx.request_repaint_after(delay);
        if probe.is_none() && !plugin {
            return;
        }
        self.run("receipt-sidebar", async move {
            let plugin = if plugin {
                Some(api.dm_receipt(&id, false).await)
            } else {
                None
            };
            let confirmed = matches!(&plugin,Some(Ok(Some((reader,t)))) if reader==&who && *t>=at);
            let blocked = matches!(
                plugin,
                Some(Err(Error::Rate(_)
                    | Error::Unauthorized
                    | Error::Expired
                    | Error::Network))
            );
            let standard = match probe {
                Some(q) if !confirmed && !blocked => Some(api.peer_progress(&me, q).await),
                _ => None,
            };
            Ok(Reply::Receipts(Response::Sidebar(Box::new(
                SidebarResult {
                    epoch,
                    channel: id,
                    post,
                    plugin,
                    standard,
                },
            ))))
        });
    }

    fn apply_sidebar(&mut self, result: SidebarResult) {
        let SidebarResult {
            epoch,
            channel,
            post,
            plugin,
            standard,
        } = result;
        let c = &self.chat;
        if epoch != self.serial_session
            || (channel == c.current && !c.parked_chat)
            || !c.members.contains_key(&channel)
        {
            return;
        }
        let Some(ch) = c.channels.iter().find(|ch| ch.id == channel) else {
            return;
        };
        let Some(who) = ch.peer(&c.me.id) else { return };
        if !c.preview_post(ch).is_some_and(|p| {
            p.id == post
                && p.user_id == c.me.id
                && p.root_id.is_empty()
                && regular(p)
                && !c.removals.contains(&p.id)
        }) {
            return;
        }
        let b = &mut self.receipts;
        if let Some(r) = plugin {
            if let Err(Error::Rate(wait)) = &r {
                b.sidebar.next = Some(Instant::now() + Duration::from_secs((*wait).max(60)))
            }
            if let Some(Some((reader, at))) = b.dm.update(r)
                && reader == who
            {
                b.boundary(c, &channel, &reader, at);
            }
        }
        if let Some(r) = standard
            && let Some(d) = b.progress.cache.get_mut(&channel)
            && d.tracker.same_peer(who)
        {
            if let Err(Error::Rate(wait)) = &r {
                b.sidebar.next = Some(Instant::now() + Duration::from_secs((*wait).max(60)))
            }
            if matches!(
                r,
                Err(Error::Forbidden | Error::Unauthorized | Error::Expired | Error::Missing)
            ) {
                d.tracker.clear();
                b.progress.journal.remove(&channel);
                if self.saved_ok && !self.isolated {
                    self.history_writer
                        .schedule(self.slot, &c.dm_scope, &b.progress.journal);
                }
            }
            match d.gate.update(r) {
                Some(Some(v)) => {
                    d.unavailable = !v.fields_available;
                    d.tracker.apply(v);
                }
                Some(None) => {
                    d.tracker.leave();
                    d.unavailable = true;
                }
                None => d.tracker.leave(),
            }
        }
    }
}
