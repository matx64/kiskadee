use std::str::FromStr;

use croner::Cron;
use jiff::{Timestamp, tz::TimeZone};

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
    pub fn check(&self, pings: &Pings, now: i64) -> Result<(), String> {
        let last_ok = pings.last_ok_at.unwrap_or(pings.created_at);

        if let Some(failed_at) = pings.failed_at
            && failed_at >= last_ok
        {
            return Err(match pings.failure.as_deref() {
                Some(message) if !message.is_empty() => format!("reported a failure: {message}"),
                _ => "reported a failure".to_owned(),
            });
        }

        let finished_at = pings.last_ok_at.max(pings.failed_at).unwrap_or(i64::MIN);
        if let (Some(started_at), Some(max_runtime)) = (pings.started_at, self.max_runtime)
            && started_at > finished_at
            && now > started_at + max_runtime
        {
            return Err("started but didn't finish in time".to_owned());
        }

        match self.schedule.next_after(last_ok) {
            Some(due) if now > due + self.grace => Err("didn't report on time".to_owned()),
            _ => Ok(()),
        }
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

        let late = Err("didn't report on time".to_owned());
        let hung = Err("started but didn't finish in time".to_owned());
        let failed = Err("reported a failure: disk full".to_owned());

        for (name, rules, pings, now, expected) in [
            (
                "never pinged, within grace",
                &every,
                pings(None, None, None),
                4200,
                Ok(()),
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
                Ok(()),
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
                Ok(()),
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
                Ok(()),
            ),
            (
                "failed",
                &every,
                pings(Some(5000), None, Some(5100)),
                5200,
                failed,
            ),
            (
                "fixed",
                &every,
                pings(Some(5200), None, Some(5100)),
                5300,
                Ok(()),
            ),
            (
                "nightly before deadline",
                &nightly,
                pings(Some(ok), None, None),
                at("2026-12-23T06:30:00Z"),
                Ok(()),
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
                Ok(()),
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
