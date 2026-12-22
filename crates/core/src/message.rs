use std::fmt::Write;

use jiff::{Timestamp, tz::TimeZone};

use crate::status::Change;

const MAX_BODY: usize = 3500;
const MAX_URL: usize = 500;

#[derive(Debug, Clone, PartialEq)]
pub struct Alert {
    pub name: String,
    pub url: Option<String>,
    pub change: Change,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    pub subject: String,
    pub body: String,
}

impl Message {
    pub fn new(alerts: &[Alert], timezone: &TimeZone) -> Option<Self> {
        let subject = match alerts {
            [] => return None,
            [alert] => headline(alert),
            _ => summary(alerts),
        };
        let mut body = String::new();
        for (index, alert) in alerts.iter().enumerate() {
            let entry = entry(alert, timezone);
            if index > 0 && body.len() + entry.len() > MAX_BODY {
                let _ = write!(body, "\n\n…and {} more", alerts.len() - index);
                break;
            }
            if index > 0 {
                body.push_str("\n\n");
            }
            body.push_str(&entry);
        }
        Some(Self { subject, body })
    }
}

pub fn fit(message: &Message, max: usize) -> String {
    let body = &message.body;
    let text = if body.starts_with(&message.subject) {
        body.clone()
    } else {
        format!("{}\n\n{body}", message.subject)
    };
    if text.chars().count() <= max {
        return text;
    }
    let more = "\n\n…and more. The dashboard has the full list.";
    let start = shorten(&text, max.saturating_sub(more.chars().count() + 1));
    match start.rsplit_once("\n\n") {
        Some((whole, _)) => format!("{whole}{more}"),
        None => start,
    }
}

pub fn shorten(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text.to_owned(),
    }
}

fn headline(alert: &Alert) -> String {
    let name = &alert.name;
    match &alert.change {
        Change::Down { .. } => format!("🔴 {name} is down"),
        Change::StillDown { down_for, .. } => {
            format!("🔴 {name} is still down after {}", span(*down_for))
        }
        Change::Recovered { down_for } => format!("🟢 {name} is back up after {}", span(*down_for)),
    }
}

fn entry(alert: &Alert, timezone: &TimeZone) -> String {
    let mut lines = vec![headline(alert)];
    match &alert.change {
        Change::Down { reason, since } => {
            lines.push(format!("Reason: {reason}"));
            lines.push(format!("Since: {}", clock(*since, timezone)));
        }
        Change::StillDown { reason, .. } => lines.push(format!("Reason: {reason}")),
        Change::Recovered { .. } => {}
    }
    lines.extend(alert.url.as_deref().map(|url| shorten(url, MAX_URL)));
    lines.join("\n")
}

fn summary(alerts: &[Alert]) -> String {
    let mut counts = [(0, "down"), (0, "still down"), (0, "back up")];
    for alert in alerts {
        let index = match alert.change {
            Change::Down { .. } => 0,
            Change::StillDown { .. } => 1,
            Change::Recovered { .. } => 2,
        };
        counts[index].0 += 1;
    }
    let icon = if counts[0].0 + counts[1].0 > 0 {
        "🔴"
    } else {
        "🟢"
    };
    let parts: Vec<_> = counts
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, label)| format!("{count} {label}"))
        .collect();
    format!("{icon} {}", parts.join(", "))
}

pub fn span(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (days, hours, minutes) = (seconds / 86400, seconds / 3600 % 24, seconds / 60 % 60);
    match (days, hours, minutes) {
        (0, 0, 0) => format!("{seconds} s"),
        (0, 0, _) => format!("{minutes} min"),
        (0, _, 0) => format!("{hours} h"),
        (0, _, _) => format!("{hours} h {minutes} min"),
        (_, 0, _) => format!("{days} d"),
        _ => format!("{days} d {hours} h"),
    }
}

pub fn day(at: i64, timezone: &TimeZone) -> String {
    Timestamp::from_second(at).map_or_else(
        |_| String::new(),
        |at| {
            let at = at.to_zoned_datetime(timezone.clone());
            at.strftime("%-d %b %Y").to_string()
        },
    )
}

pub fn clock(at: i64, timezone: &TimeZone) -> String {
    let Ok(at) = Timestamp::from_second(at) else {
        return String::new();
    };
    let at = at.to_zoned_datetime(timezone.clone());
    let zone = at.strftime("%Z").to_string();
    let time = at.strftime("%-d %b %Y, %H:%M").to_string();
    if zone.starts_with(|first: char| first.is_ascii_alphabetic()) {
        format!("{time} {zone}")
    } else {
        time
    }
}
