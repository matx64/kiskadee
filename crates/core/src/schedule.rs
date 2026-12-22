use std::str::FromStr;

use croner::Cron;
use jiff::{Timestamp, tz::TimeZone};

const EARLY: i64 = 60;

#[derive(Debug, Clone)]
pub enum Schedule {
    Every(i64),
    Cron { cron: Box<Cron>, timezone: TimeZone },
}

impl Schedule {
    pub fn cron(expression: &str, timezone: TimeZone) -> Result<Self, String> {
        let cron = Cron::from_str(expression).map_err(|e| e.to_string())?;
        let schedule = Self::Cron {
            cron: Box::new(cron),
            timezone,
        };
        schedule
            .next_after(0)
            .map(|_| schedule)
            .ok_or_else(|| "never runs".to_owned())
    }

    pub fn next_after(&self, after: i64) -> Option<i64> {
        match self {
            Self::Every(seconds) => Some(after + seconds),
            Self::Cron { cron, timezone } => {
                let after = Timestamp::from_second(after)
                    .ok()?
                    .to_zoned_datetime(timezone.clone());
                cron.find_next_occurrence(&after, false)
                    .ok()
                    .map(|next| next.timestamp().as_second())
            }
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Pings {
    pub created_at: i64,
    pub last_ok_at: Option<i64>,
    pub started_at: Option<i64>,
    pub failed_at: Option<i64>,
    pub failure: Option<String>,
}

#[derive(Debug, Clone)]
pub struct JobRules {
    pub schedule: Schedule,
    pub grace: i64,
    pub max_runtime: Option<i64>,
}

impl JobRules {
    pub fn due(&self, pings: &Pings) -> Option<i64> {
        let last_ok = pings.last_ok_at.unwrap_or(pings.created_at);
        self.schedule.next_after(match self.schedule {
            Schedule::Every(_) => last_ok,
            Schedule::Cron { .. } => last_ok + EARLY,
        })
    }

    fn unfinished(&self, pings: &Pings) -> Option<(i64, i64)> {
        let started_at = pings.started_at?;
        let max_runtime = self.max_runtime?;
        pings
            .last_ok_at
            .is_none_or(|finished_at| started_at > finished_at)
            .then_some((started_at, max_runtime))
    }

    pub fn is_late(&self, pings: &Pings, now: i64) -> bool {
        let running = self
            .unfinished(pings)
            .is_some_and(|(started_at, max_runtime)| now <= started_at + max_runtime);
        !running && self.due(pings).is_some_and(|due| now > due)
    }

    pub fn check(&self, pings: &Pings, now: i64) -> Option<Result<(), String>> {
        let last_ok = pings.last_ok_at.unwrap_or(pings.created_at);

        let deadline = self.due(pings).map_or(i64::MAX, |due| due + self.grace);
        let late = || Err("didn't report on time".to_owned());

        if let Some(failed_at) = pings.failed_at
            && failed_at >= last_ok
        {
            return Some(Err(match pings.failure.as_deref() {
                Some(message) if !message.is_empty() => format!("reported a failure: {message}"),
                _ => "reported a failure".to_owned(),
            }));
        }

        if let Some((started_at, max_runtime)) = self.unfinished(pings) {
            if now > started_at + max_runtime {
                return Some(Err("started but didn't finish in time".to_owned()));
            }
            return (now > deadline.saturating_add(max_runtime)).then(late);
        }

        Some(if now > deadline { late() } else { Ok(()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(time: &str) -> i64 {
        time.parse::<Timestamp>().unwrap().as_second()
    }

    #[test]
    fn job_deadlines() {
        let every = JobRules {
            schedule: Schedule::Every(3600),
            grace: 600,
            max_runtime: Some(300),
        };
        let nightly = JobRules {
            schedule: Schedule::cron("0 3 * * *", TimeZone::get("America/Sao_Paulo").unwrap())
                .unwrap(),
            grace: 1800,
            max_runtime: None,
        };
        let spring = JobRules {
            schedule: Schedule::cron("30 2 * * *", TimeZone::get("Europe/Berlin").unwrap())
                .unwrap(),
            grace: 0,
            max_runtime: None,
        };
        let pings = |last_ok_at, started_at, failed_at| Pings {
            created_at: 0,
            last_ok_at,
            started_at,
            failed_at,
            failure: failed_at.map(|_| "disk full".to_owned()),
        };
        let ok = at("2026-12-22T06:05:00Z");

        let late = Some(Err("didn't report on time".to_owned()));
        let hung = Some(Err("started but didn't finish in time".to_owned()));
        let failed = Some(Err("reported a failure: disk full".to_owned()));

        for (name, rules, pings, now, expected) in [
            (
                "never pinged, within grace",
                &every,
                pings(None, None, None),
                4200,
                Some(Ok(())),
            ),
            (
                "never pinged, late",
                &every,
                pings(None, None, None),
                4201,
                late.clone(),
            ),
            (
                "on time",
                &every,
                pings(Some(5000), None, None),
                9200,
                Some(Ok(())),
            ),
            (
                "late",
                &every,
                pings(Some(5000), None, None),
                9201,
                late.clone(),
            ),
            (
                "running",
                &every,
                pings(Some(5000), Some(6000), None),
                6300,
                None,
            ),
            (
                "hung",
                &every,
                pings(Some(5000), Some(6000), None),
                6301,
                hung,
            ),
            (
                "finished",
                &every,
                pings(Some(6100), Some(6000), None),
                6301,
                Some(Ok(())),
            ),
            (
                "failed",
                &every,
                pings(Some(5000), None, Some(5100)),
                5200,
                failed.clone(),
            ),
            (
                "fixed",
                &every,
                pings(Some(5200), None, Some(5100)),
                5300,
                Some(Ok(())),
            ),
            (
                "running past the deadline",
                &every,
                pings(Some(2000), Some(6000), None),
                6300,
                None,
            ),
            (
                "restarting without ever finishing",
                &every,
                pings(Some(2000), Some(8000), None),
                8100,
                late.clone(),
            ),
            (
                "restarted after a failure",
                &every,
                pings(Some(5000), Some(5200), Some(5100)),
                5300,
                failed,
            ),
            (
                "nightly finished just before its slot",
                &nightly,
                pings(Some(at("2026-12-23T05:59:59Z")), None, None),
                at("2026-12-23T06:31:00Z"),
                Some(Ok(())),
            ),
            (
                "nightly before deadline",
                &nightly,
                pings(Some(ok), None, None),
                at("2026-12-23T06:30:00Z"),
                Some(Ok(())),
            ),
            (
                "nightly late",
                &nightly,
                pings(Some(ok), None, None),
                at("2026-12-23T06:30:01Z"),
                late.clone(),
            ),
            (
                "skipped by daylight saving",
                &spring,
                pings(Some(at("2026-03-28T01:31:00Z")), None, None),
                at("2026-03-29T00:59:00Z"),
                Some(Ok(())),
            ),
            (
                "late after daylight saving",
                &spring,
                pings(Some(at("2026-03-28T01:31:00Z")), None, None),
                at("2026-03-30T00:31:00Z"),
                late,
            ),
        ] {
            assert_eq!(rules.check(&pings, now), expected, "{name}");
        }
    }
}
