//! Synthetic events enter the same reply and socket dispatchers as the UI.
use super::*;
fn state(rooms: &[(&str, &str)]) -> Controller {
    let mut s = Controller::new(Default::default(), false);
    s.isolated = true;
    s.chat.me.id = "me".into();
    for &(id, k) in rooms {
        s.chat.channels.push(Channel {
            id: id.into(),
            kind: k.into(),
            name: "me__peer".into(),
            ..Default::default()
        });
        s.chat.members.insert(id.into(), Default::default());
    }
    s.chat.extra.categories = vec![Category {
        id: "custom".into(),
        kind: "custom".into(),
        channel_ids: rooms.iter().map(|(id, _)| id.to_string()).collect(),
        ..Default::default()
    }];
    s
}
const BASE: i64 = 1_700_000_000_000;
fn msg(ch: &str, id: &str, time: i64, root: &str) -> Post {
    Post {
        id: id.into(),
        message: id.into(),
        channel_id: ch.into(),
        user_id: "peer".into(),
        create_at: BASE + time * 1000,
        root_id: root.into(),
        ..Default::default()
    }
}
struct Snapshot {
    ids: Vec<String>,
    preview: String,
    time: i64,
    mode: &'static str,
}
fn read(s: &Controller, p: &Prefs, key: &str, target: &str) -> Snapshot {
    let f = views(&s.chat, Lang(true), p)
        .into_iter()
        .find(|f| f.key == key)
        .unwrap();
    let mut items = f.items.clone();
    sort(&f, &s.chat, p, &mut items);
    let channels: Vec<_> = items.iter().map(|&i| &s.chat.channels[i]).collect();
    let ch = channels.iter().find(|c| c.id == target).unwrap();
    let post = s.chat.preview_post(ch).unwrap();
    Snapshot {
        ids: channels.iter().map(|c| c.id.clone()).collect(),
        preview: post_snippet(s, post, Lang(true), true),
        time: (s.chat.row_time(ch) - BASE) / 1000,
        mode: p.mode(&f.key),
    }
}
#[test]
fn activity_delivery_grid() {
    let mut report = String::from(
        "id,all_order,folder_order,all_preview_X,folder_preview_X,all_time_X,folder_time_X,unique_rows_all,unique_rows_folder,all_rows,folder_rows,mode_all,mode_folder\n",
    );
    let mut n = 0;
    for k in ["D", "G", "O", "P"] {
        for reply in [false, true] {
            for delivery in 0..3 {
                for inline in [true, false] {
                    for reconnect in [false, true] {
                        n += 1;
                        let mut s = state(&[("X", k), ("Y", "O")]);
                        let prefs = Prefs::default();
                        s.chat.inline_dm = inline;
                        s.chat.current = "X".into();
                        let old = msg("X", "old-X", 100, "");
                        s.qa_post(&old, false);
                        s.qa_post(&msg("Y", "old-Y", 120, ""), false);
                        for key in ["all", "custom"] {
                            assert_eq!(read(&s, &prefs, key, "X").ids, ["Y", "X"]);
                        }
                        let mut p = msg("X", "new-X", 130, if reply { "old-X" } else { "" });
                        if delivery != 0 {
                            p.user_id = "me".into();
                            p.pending_post_id = "wire".into();
                        }
                        if delivery == 1 {
                            s.qa_post(&p, true);
                        }
                        s.qa_post(&p, false);
                        if delivery == 2 {
                            s.qa_post(&p, true);
                        }
                        if reconnect {
                            s.qa_reconnect(&p, old);
                        }
                        let a = read(&s, &prefs, "all", "X");
                        let f = read(&s, &prefs, "custom", "X");
                        report.push_str(&format!(
                            "ACT{n:03},\"{}\",\"{}\",{},{},{},{},{},{},{},{},{},{}\n",
                            a.ids.join(","),
                            f.ids.join(","),
                            a.preview,
                            f.preview,
                            a.time,
                            f.time,
                            a.ids.iter().collect::<HashSet<_>>().len(),
                            f.ids.iter().collect::<HashSet<_>>().len(),
                            a.ids.len(),
                            f.ids.len(),
                            a.mode,
                            f.mode
                        ));
                        for r in [a, f] {
                            let current = k == "D" || !reply;
                            assert_eq!(
                                r.ids,
                                if current { ["X", "Y"] } else { ["Y", "X"] },
                                "ACT{n:03}"
                            );
                            assert_eq!(r.preview, if current { "new-X" } else { "old-X" });
                            assert_eq!(r.time, if current { 130 } else { 100 });
                            assert_eq!(r.mode, "recent");
                        }
                    }
                }
            }
        }
    }
    assert_eq!(n, 96);
    if let Some(path) = std::env::var_os("FLOW_TEST_ACTIVITY") {
        std::fs::write(path, report).unwrap();
    }
}
#[test]
fn four_rooms() {
    let mut s = state(&[("A", "P"), ("B", "O"), ("C", "G"), ("D", "D")]);
    let mut prefs = Prefs::default();
    for (ch, t) in [("A", 738 - 4 * 1440), ("B", 932), ("C", 965), ("D", 724)] {
        s.qa_post(&msg(ch, ch, t, ""), false);
    }
    let d = msg("D", "dr", 970, "D");
    s.qa_post(&d, false);
    s.qa_post(&msg("B", "br", 995, "B"), false);
    let mut notice = msg("A", "left", 996, "");
    notice.kind = "system_leave_channel".into();
    s.qa_post(&notice, false);
    for step in 0..4 {
        match step {
            1 => prefs.move_rows("custom", &s.chat, &[3, 2, 1, 0], &["A".into()], "D", false),
            2 => {
                prefs = serde_json::from_slice(&serde_json::to_vec(&prefs).unwrap()).unwrap();
                prefs.migrate(&s.chat);
            }
            3 => {
                s.chat.current = "D".into();
                s.qa_reconnect(&d, msg("D", "D", 724, ""));
            }
            _ => {}
        }
        for key in ["all", "custom"] {
            let r = read(&s, &prefs, key, "D");
            assert_eq!(r.ids, ["D", "C", "B", "A"]);
            assert_eq!(r.mode, "recent");
            assert_eq!((r.preview.as_str(), r.time), ("dr", 970));
        }
    }
    for (ch, id, t, root, expected) in [
        ("B", "bn", 997, "", "BDCA"),
        ("A", "ar", 998, "A", "BDCA"),
        ("C", "cn", 999, "", "CBDA"),
    ] {
        s.qa_post(&msg(ch, id, t, root), false);
        for key in ["all", "custom"] {
            let r = read(&s, &prefs, key, ch);
            assert_eq!(r.ids.join(""), expected);
            assert_eq!(
                (r.preview.as_str(), r.time),
                if ch == "A" {
                    ("A", 738 - 4 * 1440)
                } else {
                    (id, t)
                }
            );
        }
    }
}
#[test]
fn stable_ties_after_reordering_input() {
    let mut s = state(&[("Y", "P"), ("X", "P")]);
    for ch in ["Y", "X"] {
        s.qa_post(&msg(ch, ch, 1, ""), false);
    }
    let p = Prefs::default();
    let before = read(&s, &p, "all", "X").ids;
    s.chat.channels.reverse();
    assert_eq!(before, read(&s, &p, "all", "X").ids);
}
