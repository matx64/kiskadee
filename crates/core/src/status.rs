#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub down: bool,
    pub since: i64,
    pub failures: u32,
    pub first_failed_at: Option<i64>,
    pub reason: Option<String>,
    pub notified_at: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Down { reason: String, since: i64 },
    StillDown { reason: String, down_for: i64 },
    Recovered { down_for: i64 },
}

impl Status {
    pub fn up(since: i64) -> Self {
        Self {
            down: false,
            since,
            failures: 0,
            first_failed_at: None,
            reason: None,
            notified_at: None,
        }
    }

    pub fn advance(
        &self,
        check: Result<(), String>,
        failures_to_alert: u32,
        remind_every: Option<i64>,
        now: i64,
    ) -> (Self, Option<Change>) {
        match (self.down, check) {
            (false, Ok(())) => (Self::up(self.since), None),
            (true, Ok(())) => (
                Self::up(now),
                Some(Change::Recovered {
                    down_for: now - self.since,
                }),
            ),
            (false, Err(reason)) => {
                let failures = self.failures + 1;
                let since = self.first_failed_at.unwrap_or(now);
                if failures < failures_to_alert {
                    let next = Self {
                        failures,
                        first_failed_at: Some(since),
                        reason: Some(reason),
                        ..self.clone()
                    };
                    return (next, None);
                }
                let next = Self {
                    down: true,
                    since,
                    failures,
                    first_failed_at: Some(since),
                    reason: Some(reason.clone()),
                    notified_at: Some(now),
                };
                (next, Some(Change::Down { reason, since }))
            }
            (true, Err(reason)) => {
                let mut next = Self {
                    reason: Some(reason.clone()),
                    ..self.clone()
                };
                let last = self.notified_at.unwrap_or(self.since);
                if !remind_every.is_some_and(|every| now - last >= every) {
                    return (next, None);
                }
                next.notified_at = Some(now);
                let down_for = now - self.since;
                (next, Some(Change::StillDown { reason, down_for }))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alerts_once_per_outage_then_reminds_and_recovers() {
        let fail = || Err("returned 503".to_owned());
        let reason = || "returned 503".to_owned();
        let steps = [
            (60, Ok(()), None),
            (120, fail(), None),
            (180, Ok(()), None),
            (240, fail(), None),
            (
                300,
                fail(),
                Some(Change::Down {
                    reason: reason(),
                    since: 240,
                }),
            ),
            (360, fail(), None),
            (899, fail(), None),
            (
                900,
                fail(),
                Some(Change::StillDown {
                    reason: reason(),
                    down_for: 660,
                }),
            ),
            (960, fail(), None),
            (1020, Ok(()), Some(Change::Recovered { down_for: 780 })),
            (1080, Ok(()), None),
        ];
        let mut status = Status::up(0);
        for (now, check, expected) in steps {
            let (next, change) = status.advance(check, 2, Some(600), now);
            assert_eq!(change, expected, "at {now}");
            status = next;
        }
        assert_eq!(status, Status::up(1020));
    }
}
