//! Custom profile statuses. Presence and notification preferences are independent.
use crate::model::User;
use jiff::{Timestamp, Zoned};
use serde::Deserialize;
use serde_json::{Value, json};

pub const DURATIONS: [&str; 7] = [
    "",
    "thirty_minutes",
    "one_hour",
    "four_hours",
    "today",
    "this_week",
    "date_and_time",
];
pub fn enabled(cfg: &Value) -> bool {
    matches!(&cfg["EnableCustomUserStatuses"], Value::String(s) if s=="true")
        || cfg["EnableCustomUserStatuses"] == true
}
#[derive(Default, Deserialize)]
#[serde(default)]
pub struct Status {
    pub emoji: String,
    pub text: String,
    pub duration: String,
    expires_at: String,
    #[serde(skip)]
    pub end: Option<Timestamp>,
}
impl Status {
    pub fn read(user: &User, now: Timestamp) -> Option<Self> {
        let raw = user.props.get("customStatus")?.as_str()?;
        if raw.len() > 4096 {
            return None;
        }
        let mut s: Self = serde_json::from_str(raw).ok()?;
        if s.emoji.is_empty() {
            if s.text.trim().is_empty() {
                return None;
            }
            s.emoji = "speech_balloon".into()
        }
        if !s.duration.is_empty() {
            let end = s.expires_at.parse::<Timestamp>().ok()?;
            if end <= now {
                return None;
            }
            s.end = Some(end);
        }
        Some(s)
    }
}
pub fn until(end: Timestamp, now: &Zoned, en: bool) -> String {
    let z = end.to_zoned(now.time_zone().clone());
    let time = z.strftime("%H:%M");
    if z.date() == now.date() {
        return format!("{} {time}", if en { "Until" } else { "До" });
    }
    if now.date().tomorrow().ok() == Some(z.date()) {
        return format!(
            "{} {time}",
            if en {
                "Until tomorrow,"
            } else {
                "До завтра,"
            }
        );
    }
    if en {
        return format!("Until {}", z.strftime("%b %-d, %Y"));
    }
    let m = [
        "янв.",
        "февр.",
        "мар.",
        "апр.",
        "мая",
        "июн.",
        "июл.",
        "авг.",
        "сент.",
        "окт.",
        "нояб.",
        "дек.",
    ][z.month() as usize - 1];
    format!("До {} {m} {} г.", z.day(), z.year())
}
#[derive(Default)]
pub struct Editor {
    pub icon: String,
    pub text: String,
    pub duration: usize,
    pub date: String,
    pub time: String,
    pub dirty: bool,
    pub original_end: Option<Timestamp>,
    pub expiry_changed: bool,
}
impl Editor {
    pub fn reset(&mut self, u: &User) {
        let now = Zoned::now();
        let s = Status::read(u, now.timestamp()).unwrap_or_default();
        let at = s
            .end
            .map(|t| t.to_zoned(now.time_zone().clone()))
            .unwrap_or_else(|| now.saturating_add(std::time::Duration::from_secs(3600)));
        *self = Self {
            icon: s.emoji,
            text: s.text,
            duration: DURATIONS.iter().position(|k| *k == s.duration).unwrap_or(0),
            date: at.strftime("%d.%m.%Y").to_string(),
            time: at.strftime("%H:%M").to_string(),
            dirty: false,
            original_end: s.end,
            expiry_changed: false,
        }
    }
    pub fn payload(&self, now: &Zoned, custom: Option<i64>) -> Option<Value> {
        let mut emoji = self.icon.trim().trim_matches(':');
        if emoji.is_empty() {
            if self.text.trim().is_empty() {
                return None;
            }
            emoji = "speech_balloon"
        }
        if let Some(short) = emojis::get(emoji).and_then(|e| e.shortcode()) {
            emoji = short
        }
        if emoji.len() > 128 || self.text.chars().count() > 100 {
            return None;
        }
        let duration = *DURATIONS.get(self.duration)?;
        let mut v = json!({"emoji":emoji,"text":self.text,"duration":duration});
        if self.duration == 0 {
            return Some(v);
        }
        let end = if let Some(at) = self.original_end.filter(|_| !self.expiry_changed) {
            at
        } else {
            match self.duration {
                1..=3 => now
                    .timestamp()
                    .checked_add(std::time::Duration::from_secs(
                        [0, 1800, 3600, 14400][self.duration],
                    ))
                    .ok()?,
                4 | 5 => {
                    let mut day = now.date();
                    if self.duration == 5 {
                        while day.weekday() != jiff::civil::Weekday::Sunday {
                            day = day.tomorrow().ok()?
                        }
                    }
                    day.at(23, 59, 59, 999_000_000)
                        .to_zoned(now.time_zone().clone())
                        .ok()?
                        .timestamp()
                }
                _ => Timestamp::from_millisecond(custom?).ok()?,
            }
        };
        if end <= now.timestamp() {
            return None;
        }
        v["expires_at"] = json!(end.to_string());
        Some(v)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn now() -> Zoned {
        "2026-12-15T12:00:00+03:00[Europe/Moscow]".parse().unwrap()
    }
    fn read(v: Value) -> Option<Status> {
        Status::read(
            &User {
                props: json!({"customStatus":v.to_string()}),
                ..Default::default()
            },
            now().timestamp(),
        )
    }
    #[test]
    fn status_rules() {
        assert!(!enabled(&json!({"EnableCustomUserStatuses":"false"})));
        assert!(enabled(&json!({"EnableCustomUserStatuses":"true"})));
        for raw in ["", "{", "{}", "null"] {
            assert!(
                Status::read(
                    &User {
                        props: json!({"customStatus":raw}),
                        ..Default::default()
                    },
                    now().timestamp()
                )
                .is_none()
            )
        }
        assert!(read(json!({"emoji":"coffee","text":"Перерыв","duration":"","expires_at":"0001-01-01T00:00:00Z"})).unwrap().end.is_none());
        assert!(read(json!({"emoji":"coffee","duration":"one_hour","expires_at":"2026-12-15T12:00:00+03:00"})).is_none());
        for (icon, at, want) in [
            ("calendar", "2026-12-15T12:30:00Z", "До 15:30"),
            ("qa_beach", "2027-04-30T20:59:59Z", "До 30 апр. 2027 г."),
            (
                "coffee",
                "2026-12-16T10:00:00.789+03:00",
                "До завтра, 10:00",
            ),
        ] {
            let s = read(json!({"emoji":icon,"duration":"date_and_time","expires_at":at})).unwrap();
            assert_eq!(until(s.end.unwrap(), &now(), false), want);
        }
    }
    #[test]
    fn expiration_options() {
        for duration in 0..7 {
            let mut edit = Editor {
                text: "я".repeat(100),
                duration,
                ..Default::default()
            };
            let t = now().timestamp().as_millisecond();
            let p = edit.payload(&now(), Some(t + 60_000)).unwrap();
            assert_eq!(p["emoji"], "speech_balloon");
            assert_eq!(read(p).unwrap().end.is_some(), duration != 0);
            if duration == 6 {
                assert!(edit.payload(&now(), Some(t)).is_none())
            }
            edit.text.push('🎉');
            assert!(edit.payload(&now(), None).is_none());
        }
    }
}

#[test]
fn status_text_keeps_exact_deadline() {
    let end = Timestamp::now()
        .checked_add(std::time::Duration::from_secs(1253))
        .unwrap();
    let user = User {
        props: json!({"customStatus":json!({"emoji":"qa_beach","text":"old","duration":"one_hour","expires_at":end.to_string()}).to_string()}),
        ..Default::default()
    };
    let mut edit = Editor::default();
    edit.reset(&user);
    edit.text = "changed".into();
    let p = edit.payload(&Zoned::now(), None).unwrap();
    assert_eq!(p["emoji"], "qa_beach");
    assert_eq!(p["expires_at"], end.to_string());
    edit.reset(&user);
    assert_eq!(edit.text, "old");
}
