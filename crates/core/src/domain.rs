use jiff::tz::TimeZone;

use crate::message::{Message, day, span};

const DAY: i64 = 86400;
const WARN_DAYS: [i64; 3] = [0, 7, 30];
const CHECK_EVERY: i64 = DAY;
const RETRY_EVERY: i64 = 3600;
const REPORT_FAILURE_AFTER: i64 = 3 * DAY;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Domain {
    pub expires_at: Option<i64>,
    pub warned_days: Option<i64>,
    pub failing_since: Option<i64>,
    pub failure_reported: bool,
    pub error: Option<String>,
    pub next_check_at: i64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Notice {
    Expires { at: i64 },
    Unknown { reason: String, known: Option<i64> },
}

pub fn warning(expires_at: i64, now: i64) -> Option<i64> {
    WARN_DAYS
        .into_iter()
        .find(|days| expires_at - now <= days * DAY)
}

pub fn time_left(expires_at: i64, now: i64) -> String {
    match expires_at - now {
        left if left <= 0 => "has expired".to_owned(),
        left if left <= DAY => format!("expires in {}", span(left)),
        left => format!("expires in {} days", (left + DAY - 1) / DAY),
    }
}

impl Domain {
    pub fn advance(&self, lookup: Result<i64, String>, now: i64) -> (Self, Vec<Notice>) {
        let mut notices = Vec::new();
        let mut next = match lookup {
            Ok(expires_at) => Self {
                expires_at: Some(expires_at),
                warned_days: self.warned_days,
                next_check_at: now + CHECK_EVERY,
                ..Self::default()
            },
            Err(reason) => {
                let since = self.failing_since.unwrap_or(now);
                let report = !self.failure_reported && now - since >= REPORT_FAILURE_AFTER;
                if report {
                    notices.push(Notice::Unknown {
                        reason: reason.clone(),
                        known: self.expires_at,
                    });
                }
                Self {
                    failing_since: Some(since),
                    failure_reported: self.failure_reported || report,
                    error: Some(reason),
                    next_check_at: now + RETRY_EVERY,
                    ..self.clone()
                }
            }
        };
        if let Some(at) = next.expires_at {
            let days = warning(at, now);
            if days.is_some_and(|days| self.warned_days.is_none_or(|warned| days < warned)) {
                notices.push(Notice::Expires { at });
            }
            next.warned_days = days;
        }
        (next, notices)
    }
}

impl Notice {
    pub fn message(&self, name: &str, timezone: &TimeZone, now: i64) -> Message {
        let (subject, detail) = match self {
            Self::Expires { at } => (
                format!("🟠 {name} {}", time_left(*at, now)),
                format!(
                    "Expiry date: {}\nRenew it, or check that it renews automatically.",
                    day(*at, timezone)
                ),
            ),
            Self::Unknown { reason, known } => (
                format!("🟠 Kiskadee can't read when {name} expires"),
                match known {
                    Some(at) => format!(
                        "Reason: {reason}\nWarnings use the last known date, {}.",
                        day(*at, timezone)
                    ),
                    None => {
                        format!("Reason: {reason}\nYou won't get a warning before it expires.")
                    }
                },
            ),
        };
        Message {
            body: format!("{subject}\n{detail}"),
            subject,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warns_once_per_threshold_and_never_fails_silently() {
        let expires = |day: i64| Notice::Expires { at: day * DAY };
        let unknown = || Notice::Unknown {
            reason: "returned 500".to_owned(),
            known: Some(100 * DAY),
        };
        let fail = || Err("returned 500".to_owned());
        let ok = |day: i64| Ok(day * DAY);
        let mut domain = Domain::default();
        for (day, lookup, expected) in [
            (0, ok(100), vec![]),
            (69, ok(100), vec![]),
            (70, ok(100), vec![expires(100)]),
            (71, ok(100), vec![]),
            (92, fail(), vec![]),
            (93, fail(), vec![expires(100)]),
            (94, fail(), vec![]),
            (95, fail(), vec![unknown()]),
            (96, fail(), vec![]),
            (97, ok(100), vec![]),
            (100, ok(100), vec![expires(100)]),
            (101, ok(465), vec![]),
            (436, ok(465), vec![expires(465)]),
            (440, ok(446), vec![expires(446)]),
        ] {
            let (next, notices) = domain.advance(lookup, day * DAY);
            assert_eq!(notices, expected, "on day {day}");
            domain = next;
        }
    }
}
