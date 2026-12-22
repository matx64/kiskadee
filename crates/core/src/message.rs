use std::{fmt::Write, time::Duration};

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

fn span(seconds: i64) -> String {
    let seconds = u64::try_from(seconds).unwrap_or(0);
    let rounded = if seconds >= 60 {
        seconds - seconds % 60
    } else {
        seconds
    };
    humantime::format_duration(Duration::from_secs(rounded)).to_string()
}

fn clock(at: i64, timezone: &TimeZone) -> String {
    Timestamp::from_second(at)
        .map(|at| {
            at.to_zoned_datetime(timezone.clone())
                .strftime("%Y-%m-%d %H:%M %Z")
                .to_string()
        })
        .unwrap_or_default()
}
