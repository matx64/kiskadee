use std::collections::HashMap;

use futures_util::future::try_join3;
use kiskadee_core::{config::Config, history::Outage, schedule::Pings};
use worker::{Date, Result};

use crate::store::{Row, Store};

pub const DAY: i64 = 86400;
pub const STALE_RUN: i64 = 300;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum State {
    Up,
    Checking,
    Late,
    Down,
    Waiting,
}

pub enum Kind {
    Site {
        url: String,
        response: Option<i64>,
    },
    Job {
        schedule: String,
        last_ok_at: Option<i64>,
        due: Option<i64>,
    },
}

pub struct Monitor {
    pub id: String,
    pub name: String,
    pub public: bool,
    pub kind: Kind,
    pub state: State,
    pub since: Option<i64>,
    pub failing_since: i64,
    pub reason: Option<String>,
    pub muted_until: Option<i64>,
    pub watched_since: i64,
    pub outages: Vec<Outage>,
}

pub struct Overview {
    pub now: i64,
    pub last_run: Option<i64>,
    pub monitors: Vec<Monitor>,
}

pub fn now() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

impl Overview {
    pub async fn load(config: &Config, store: &Store) -> Result<Self> {
        let now = now();
        let (mut rows, last_run, incidents) = try_join3(
            store.monitors(),
            store.last_run(),
            store.incidents_since(now - 30 * DAY),
        )
        .await?;
        let mut outages: HashMap<String, Vec<Outage>> = HashMap::new();
        for incident in incidents {
            outages
                .entry(incident.monitor_id.clone())
                .or_default()
                .push(Outage {
                    started_at: incident.started_at,
                    ended_at: incident.ended_at,
                });
        }
        let responses = last_run
            .as_ref()
            .map(|run| run.responses.clone())
            .unwrap_or_default();

        let checked_at = last_run.as_ref().map(|run| run.finished_at);

        let mut monitors = Vec::new();
        let mut add = |id: &str, name: &str, public, kind, row: Option<Row>, state| {
            let status = row.as_ref().map(Row::status);
            monitors.push(Monitor {
                id: id.to_owned(),
                name: name.to_owned(),
                public,
                kind,
                state,
                since: status.as_ref().map(|status| status.since),
                failing_since: status
                    .as_ref()
                    .and_then(|status| status.first_failed_at)
                    .unwrap_or(now),
                reason: status.and_then(|status| status.reason),
                muted_until: row
                    .as_ref()
                    .and_then(|row| row.muted_until)
                    .filter(|until| now < *until),
                watched_since: row
                    .filter(|_| state != State::Waiting)
                    .map_or(now, |row| row.created_at),
                outages: outages.remove(id).unwrap_or_default(),
            });
        };
        for site in &config.sites {
            let row = rows.remove(&site.id);
            let checked = |row: &&Row| checked_at.is_some_and(|at| at >= row.created_at);
            let state = match row.as_ref().filter(checked).map(Row::status) {
                None => State::Waiting,
                Some(status) if status.down => State::Down,
                Some(status) if status.failures > 0 => State::Checking,
                Some(_) => State::Up,
            };
            let kind = Kind::Site {
                url: site.url.to_string(),
                response: responses.get(&site.id).copied(),
            };
            add(&site.id, &site.name, site.public, kind, row, state);
        }
        for job in &config.jobs {
            let row = rows.remove(&job.id);
            let pings = row.as_ref().map_or_else(Pings::default, Row::pings);
            let due = row.as_ref().and_then(|_| job.rules.due(&pings));
            let state = match row.as_ref().map(Row::status) {
                None => State::Waiting,
                Some(status) if status.down => State::Down,
                Some(_) if pings.last_ok_at.is_none() => State::Waiting,
                Some(_) if job.rules.is_late(&pings, now) => State::Late,
                Some(_) => State::Up,
            };
            let kind = Kind::Job {
                schedule: job.description.clone(),
                last_ok_at: pings.last_ok_at,
                due,
            };
            add(&job.id, &job.name, job.public, kind, row, state);
        }
        Ok(Self {
            now,
            last_run: last_run.map(|run| run.finished_at),
            monitors,
        })
    }

    pub fn stopped(&self) -> bool {
        self.last_run
            .is_some_and(|at| (self.now - at).abs() > STALE_RUN)
    }

    pub fn down(&self) -> Vec<&Monitor> {
        self.monitors
            .iter()
            .filter(|monitor| monitor.state == State::Down)
            .collect()
    }
}
