#[derive(Debug, Clone, PartialEq)]
pub struct Status {
    pub down: bool,
    pub since: i64,
    pub failures: u32,
    pub passes: u32,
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
            passes: 0,
            first_failed_at: None,
            reason: None,
            notified_at: None,
        }
    }

    pub fn check_while_running(&self, last_ok_at: Option<i64>) -> Option<Result<(), String>> {
        if !self.down {
            return None;
        }
        if last_ok_at.is_some_and(|at| at >= self.since) {
            return Some(Ok(()));
        }
        let unannounced = self.notified_at.is_none();
        unannounced.then(|| Err(self.reason.clone().unwrap_or_default()))
    }

    pub fn advance(
        &self,
        check: Result<(), String>,
        failures_to_alert: u32,
        successes_to_recover: u32,
        remind_every: Option<i64>,
        muted_until: Option<i64>,
        now: i64,
    ) -> (Self, Option<Change>) {
        let muted = muted_until.is_some_and(|until| now < until);
        match (self.down, check) {
            (false, Ok(())) => (Self::up(self.since), None),
            (true, Ok(())) if self.passes + 1 < successes_to_recover => {
                let next = Self {
                    passes: self.passes + 1,
                    ..self.clone()
                };
                (next, None)
            }
            (true, Ok(())) => (
                Self::up(now),
                self.notified_at.map(|_| Change::Recovered {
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
                    passes: 0,
                    first_failed_at: Some(since),
                    reason: Some(reason.clone()),
                    notified_at: (!muted).then_some(now),
                };
                (next, (!muted).then_some(Change::Down { reason, since }))
            }
            (true, Err(reason)) => {
                let mut next = Self {
                    passes: 0,
                    reason: Some(reason.clone()),
                    ..self.clone()
                };
                let due = self.notified_at.is_none_or(|last| {
                    remind_every.is_some_and(|every| now - last >= every)
                        || muted_until.is_some_and(|until| last < until)
                });
                if muted || !due {
                    return (next, None);
                }
                next.notified_at = Some(now);
                let since = self.since;
                let change = match self.notified_at {
                    None => Change::Down { reason, since },
                    Some(_) => Change::StillDown {
                        reason,
                        down_for: now - since,
                    },
                };
                (next, Some(change))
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
            (960, Ok(()), None),
            (1020, fail(), None),
            (1080, Ok(()), None),
            (1140, Ok(()), Some(Change::Recovered { down_for: 900 })),
            (1200, Ok(()), None),
        ];
        let mut status = Status::up(0);
        for (now, check, expected) in steps {
            let (next, change) = status.advance(check, 2, 2, Some(600), None, now);
            assert_eq!(change, expected, "at {now}");
            status = next;
        }
        assert_eq!(status, Status::up(1140));
    }

    #[test]
    fn a_running_job_settles_its_last_outage() {
        let late = || Err("late".to_owned());
        let up = Status::up(0);
        let (announced, _) = up.advance(late(), 1, 1, None, None, 100);
        let (muted, _) = up.advance(late(), 1, 1, None, Some(500), 100);
        for (name, status, last_ok_at, expected) in [
            ("up", &up, Some(50), None),
            (
                "a muted outage still needs its alert",
                &muted,
                Some(50),
                Some(late()),
            ),
            (
                "a success ended the muted outage",
                &muted,
                Some(150),
                Some(Ok(())),
            ),
            (
                "an announced outage waits for the job",
                &announced,
                Some(50),
                None,
            ),
            (
                "a success ended the announced outage",
                &announced,
                Some(150),
                Some(Ok(())),
            ),
        ] {
            assert_eq!(status.check_while_running(last_ok_at), expected, "{name}");
        }
    }

    #[test]
    fn a_mute_delays_alerts_without_losing_them() {
        let reason = || "returned 503".to_owned();
        let fail = || Err(reason());
        let down = |since| {
            Some(Change::Down {
                reason: reason(),
                since,
            })
        };
        let still_down = |down_for| {
            Some(Change::StillDown {
                reason: reason(),
                down_for,
            })
        };
        let recovered = |down_for| Some(Change::Recovered { down_for });
        for (name, already_down, muted_until, steps) in [
            (
                "an outage that outlasts the mute is reported when it ends",
                false,
                180,
                vec![
                    (60, fail(), None),
                    (120, fail(), None),
                    (180, fail(), down(60)),
                    (240, fail(), None),
                    (300, Ok(()), recovered(240)),
                ],
            ),
            (
                "an outage inside the mute stays silent",
                false,
                180,
                vec![
                    (60, fail(), None),
                    (120, Ok(()), None),
                    (180, Ok(()), None),
                    (240, fail(), down(240)),
                ],
            ),
            (
                "a known outage is repeated once when the mute ends, even without reminders",
                true,
                300,
                vec![
                    (0, fail(), None),
                    (300, fail(), still_down(400)),
                    (360, fail(), None),
                ],
            ),
            (
                "the recovery of a known outage is reported during the mute",
                true,
                300,
                vec![
                    (60, Ok(()), recovered(160)),
                    (120, fail(), None),
                    (300, fail(), down(120)),
                ],
            ),
        ] {
            let mut status = Status::up(-200);
            if already_down {
                (status, _) = status.advance(fail(), 1, 1, None, None, -100);
            }
            for (now, check, expected) in steps {
                let (next, change) = status.advance(check, 1, 1, None, Some(muted_until), now);
                assert_eq!(change, expected, "{name}, at {now}");
                status = next;
            }
        }
    }
}
