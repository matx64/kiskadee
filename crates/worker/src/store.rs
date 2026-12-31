use std::collections::HashMap;

use kiskadee_core::{domain::Domain, message::Message, schedule::Pings, status::Status};
use serde::{Deserialize, Serialize};
use wasm_bindgen::JsValue;
use worker::{D1Database, D1PreparedStatement, Env, Result};

use crate::overview::{STALE_RUN, now as wall_clock};

const DELIVERIES_PER_CHANNEL: i64 = 4;
const DELIVERIES_PER_RUN: i64 = 8;
const RETRY_FOR: i64 = 24 * 3600;
const MAX_RETRY_DELAY: i64 = 600;

pub struct Store(D1Database);

#[derive(Debug, Deserialize)]
pub struct Row {
    pub id: String,
    pub created_at: i64,
    down: u8,
    since: i64,
    failures: u32,
    passes: u32,
    first_failed_at: Option<i64>,
    reason: Option<String>,
    notified_at: Option<i64>,
    pub last_ok_at: Option<i64>,
    started_at: Option<i64>,
    failed_at: Option<i64>,
    failure: Option<String>,
    pub muted_until: Option<i64>,
}

impl Row {
    pub fn status(&self) -> Status {
        Status {
            down: self.down != 0,
            since: self.since,
            failures: self.failures,
            passes: self.passes,
            first_failed_at: self.first_failed_at,
            reason: self.reason.clone(),
            notified_at: self.notified_at,
        }
    }

    pub fn pings(&self) -> Pings {
        Pings {
            created_at: self.created_at,
            last_ok_at: self.last_ok_at,
            started_at: self.started_at,
            failed_at: self.failed_at,
            failure: self.failure.clone(),
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Update {
    pub id: String,
    pub down: bool,
    pub since: i64,
    pub failures: u32,
    pub passes: u32,
    pub first_failed_at: Option<i64>,
    pub reason: Option<String>,
    pub notified_at: Option<i64>,
}

impl Update {
    pub fn new(id: &str, status: Status) -> Self {
        Self {
            id: id.to_owned(),
            down: status.down,
            since: status.since,
            failures: status.failures,
            passes: status.passes,
            first_failed_at: status.first_failed_at,
            reason: status.reason,
            notified_at: status.notified_at,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct Incident {
    pub id: String,
    pub since: i64,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct Changes {
    pub updates: Vec<Update>,
    pub removed: Vec<String>,
    pub opened: Vec<Incident>,
    pub closed: Vec<String>,
    pub messages: Vec<(&'static str, Message)>,
    pub domain: Option<(String, Domain)>,
    pub removed_domains: Vec<String>,
}

#[derive(Debug, Deserialize)]
pub struct Delivery {
    pub id: i64,
    pub channel: String,
    pub subject: String,
    pub body: String,
    pub created_at: i64,
    pub attempts: i64,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Pending {
    pub channel: String,
    pub subject: String,
    pub created_at: i64,
    pub attempts: i64,
    pub error: Option<String>,
}

#[derive(Deserialize)]
pub struct OutageRow {
    pub monitor_id: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

#[derive(Debug, Deserialize)]
pub struct IncidentRow {
    pub monitor_id: String,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub reason: String,
}

#[derive(Deserialize)]
struct DomainRow {
    name: String,
    expires_at: Option<i64>,
    warned_days: Option<i64>,
    failing_since: Option<i64>,
    failure_reported: u8,
    error: Option<String>,
    next_check_at: i64,
}

pub struct LastRun {
    pub finished_at: i64,
    pub responses: HashMap<String, i64>,
}

pub enum Ping<'a> {
    Ok,
    Start,
    Fail(&'a str),
}

impl Store {
    pub fn open(env: &Env) -> Result<Self> {
        env.d1("DB").map(Self)
    }

    fn statement(&self, sql: &str, values: &[JsValue]) -> Result<D1PreparedStatement> {
        self.0.prepare(sql).bind(values)
    }

    pub async fn start_run(&self, now: i64, lease_until: i64) -> Result<bool> {
        let started = self
            .statement(
                "UPDATE runs SET lease_until = ?1
                 WHERE id = 1 AND lease_until <= ?2
                   AND (coalesce(finished_at, 0) < ?2 OR finished_at > ?3) RETURNING id",
                &[
                    int(lease_until),
                    int(now),
                    int(now.max(wall_clock()) + STALE_RUN),
                ],
            )?
            .first::<i64>(Some("id"))
            .await?;
        Ok(started.is_some())
    }

    pub async fn finish_run(
        &self,
        lease_until: i64,
        now: i64,
        responses: &HashMap<String, i64>,
    ) -> Result<()> {
        self.statement(
            "UPDATE runs SET lease_until = 0, finished_at = ?1, responses = ?2
             WHERE id = 1 AND lease_until = ?3",
            &[int(now), json(responses)?, int(lease_until)],
        )?
        .run()
        .await?;
        Ok(())
    }

    pub async fn abandon_run(&self, lease_until: i64) -> Result<()> {
        self.statement(
            "UPDATE runs SET lease_until = 0 WHERE id = 1 AND lease_until = ?1",
            &[int(lease_until)],
        )?
        .run()
        .await?;
        Ok(())
    }

    pub async fn last_run(&self) -> Result<Option<LastRun>> {
        #[derive(Deserialize)]
        struct RunRow {
            finished_at: Option<i64>,
            responses: Option<String>,
        }
        let row = self
            .0
            .prepare("SELECT finished_at, responses FROM runs WHERE id = 1")
            .first::<RunRow>(None)
            .await?;
        Ok(row.and_then(|row| {
            let responses = row.responses.as_deref().unwrap_or("{}");
            Some(LastRun {
                finished_at: row.finished_at?,
                responses: serde_json::from_str(responses).unwrap_or_default(),
            })
        }))
    }

    pub async fn incidents_since(&self, from: i64) -> Result<Vec<OutageRow>> {
        self.statement(
            "SELECT monitor_id, started_at, ended_at FROM incidents WHERE ended_at IS NULL
             UNION ALL
             SELECT monitor_id, started_at, ended_at FROM incidents WHERE ended_at > ?1",
            &[int(from)],
        )?
        .all()
        .await?
        .results()
    }

    pub async fn latest_incidents(&self, monitor: Option<&str>) -> Result<Vec<IncidentRow>> {
        const COLUMNS: &str = "SELECT monitor_id, started_at, ended_at, reason FROM incidents";
        let query = match monitor {
            Some(id) => self.statement(
                &format!("{COLUMNS} WHERE monitor_id = ?1 ORDER BY started_at DESC LIMIT 100"),
                &[text(id)],
            )?,
            None => self
                .0
                .prepare(format!("{COLUMNS} ORDER BY id DESC LIMIT 100")),
        };
        query.all().await?.results()
    }

    pub async fn monitors(&self) -> Result<HashMap<String, Row>> {
        let rows: Vec<Row> = self
            .0
            .prepare("SELECT * FROM monitors")
            .all()
            .await?
            .results()?;
        Ok(rows.into_iter().map(|row| (row.id.clone(), row)).collect())
    }

    pub async fn domains(&self) -> Result<HashMap<String, Domain>> {
        let rows: Vec<DomainRow> = self
            .0
            .prepare("SELECT * FROM domains")
            .all()
            .await?
            .results()?;
        let domains = rows.into_iter().map(|row| {
            let domain = Domain {
                expires_at: row.expires_at,
                warned_days: row.warned_days,
                failing_since: row.failing_since,
                failure_reported: row.failure_reported != 0,
                error: row.error,
                next_check_at: row.next_check_at,
            };
            (row.name, domain)
        });
        Ok(domains.collect())
    }

    pub async fn apply(&self, changes: &Changes, now: i64) -> Result<()> {
        let mut batch = Vec::new();
        if !changes.updates.is_empty() {
            batch.push(self.statement(
                "INSERT INTO monitors (id, created_at, down, since, failures, passes, first_failed_at, reason, notified_at)
                 SELECT value ->> 'id', ?2, value ->> 'down', value ->> 'since', value ->> 'failures',
                        value ->> 'passes', value ->> 'first_failed_at', value ->> 'reason', value ->> 'notified_at'
                 FROM json_each(?1) WHERE true
                 ON CONFLICT (id) DO UPDATE SET
                   down = excluded.down, since = excluded.since, failures = excluded.failures,
                   passes = excluded.passes, first_failed_at = excluded.first_failed_at, reason = excluded.reason,
                   notified_at = excluded.notified_at",
                &[json(&changes.updates)?, int(now)],
            )?);
        }
        if !changes.removed.is_empty() {
            batch.push(self.statement(
                "DELETE FROM monitors WHERE id IN (SELECT value FROM json_each(?1))",
                &[json(&changes.removed)?],
            )?);
        }
        let ended: Vec<_> = changes.closed.iter().chain(&changes.removed).collect();
        if !ended.is_empty() {
            batch.push(self.statement(
                "UPDATE incidents SET ended_at = ?2
                 WHERE ended_at IS NULL AND monitor_id IN (SELECT value FROM json_each(?1))",
                &[json(&ended)?, int(now)],
            )?);
        }
        if !changes.opened.is_empty() {
            batch.push(self.statement(
                "INSERT INTO incidents (monitor_id, started_at, reason)
                 SELECT value ->> 'id', value ->> 'since', value ->> 'reason' FROM json_each(?1)",
                &[json(&changes.opened)?],
            )?);
        }
        if let Some((name, domain)) = &changes.domain {
            let optional = |value: Option<i64>| value.map_or(JsValue::NULL, int);
            batch.push(self.statement(
                "INSERT OR REPLACE INTO domains
                   (name, expires_at, warned_days, failing_since, failure_reported, error, next_check_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                &[
                    text(name),
                    optional(domain.expires_at),
                    optional(domain.warned_days),
                    optional(domain.failing_since),
                    int(domain.failure_reported.into()),
                    domain.error.as_deref().map_or(JsValue::NULL, text),
                    int(domain.next_check_at),
                ],
            )?);
        }
        if !changes.removed_domains.is_empty() {
            batch.push(self.statement(
                "DELETE FROM domains WHERE name IN (SELECT value FROM json_each(?1))",
                &[json(&changes.removed_domains)?],
            )?);
        }
        for (channel, message) in &changes.messages {
            batch.push(self.statement(
                "INSERT INTO outbox (channel, subject, body, created_at, next_attempt_at)
                 VALUES (?1, ?2, ?3, ?4, ?4)",
                &[
                    text(channel),
                    text(&message.subject),
                    text(&message.body),
                    int(now),
                ],
            )?);
        }
        if !batch.is_empty() {
            self.0.batch(batch).await?;
        }
        Ok(())
    }

    pub async fn due_deliveries(&self, now: i64) -> Result<Vec<Delivery>> {
        self.statement(
            "SELECT id, channel, subject, body, created_at, attempts, (
               SELECT count(*) FROM outbox AS older
               WHERE older.channel = outbox.channel AND older.id < outbox.id
             ) AS position FROM outbox
             WHERE NOT EXISTS (
               SELECT 1 FROM outbox AS older
               WHERE older.channel = outbox.channel AND older.id <= outbox.id
                 AND older.next_attempt_at > ?1 AND older.next_attempt_at <= ?4
             )
             AND position < ?2
             ORDER BY position, id
             LIMIT ?3",
            &[
                int(now),
                int(DELIVERIES_PER_CHANNEL),
                int(DELIVERIES_PER_RUN),
                int(now + MAX_RETRY_DELAY),
            ],
        )?
        .all()
        .await?
        .results()
    }

    pub async fn delivered(&self, id: i64) -> Result<()> {
        self.statement("DELETE FROM outbox WHERE id = ?1", &[int(id)])?
            .run()
            .await?;
        Ok(())
    }

    pub async fn retry_later(&self, delivery: &Delivery, error: &str, now: i64) -> Result<()> {
        if now - delivery.created_at >= RETRY_FOR {
            return self.delivered(delivery.id).await;
        }
        let exponent = u32::try_from(delivery.attempts).unwrap_or(0).min(6);
        let delay = (60 * 2_i64.pow(exponent)).min(MAX_RETRY_DELAY);
        self.statement(
            "UPDATE outbox SET attempts = attempts + 1, next_attempt_at = ?2, error = ?3 WHERE id = ?1",
            &[int(delivery.id), int(now + delay), text(error)],
        )?
        .run()
        .await?;
        Ok(())
    }

    pub async fn pending(&self) -> Result<Vec<Pending>> {
        self.0
            .prepare("SELECT channel, subject, created_at, attempts, error FROM outbox ORDER BY id")
            .all()
            .await?
            .results()
    }

    pub async fn mute(&self, ids: &[&str], now: i64, until: i64, extend: bool) -> Result<()> {
        self.statement(
            "INSERT INTO monitors (id, created_at, since, muted_until)
             SELECT value, ?2, ?2, ?3 FROM json_each(?1) WHERE true
             ON CONFLICT (id) DO UPDATE SET
               muted_until = max(excluded.muted_until, iif(?4, coalesce(muted_until, 0), 0))",
            &[json(&ids)?, int(now), int(until), int(extend.into())],
        )?
        .run()
        .await?;
        Ok(())
    }

    pub async fn unmute(&self, ids: &[&str]) -> Result<()> {
        self.statement(
            "UPDATE monitors SET muted_until = NULL WHERE id IN (SELECT value FROM json_each(?1))",
            &[json(&ids)?],
        )?
        .run()
        .await?;
        Ok(())
    }

    pub async fn ping(&self, id: &str, ping: Ping<'_>, now: i64) -> Result<()> {
        let (column, failure) = match ping {
            Ping::Ok => ("last_ok_at = ?2, failed_at = NULL, failure = NULL", None),
            Ping::Start => ("started_at = ?2", None),
            Ping::Fail(message) => ("failed_at = ?2, failure = ?3", Some(message)),
        };
        let insert = self.statement(
            "INSERT INTO monitors (id, created_at, since) VALUES (?1, ?2, ?2) ON CONFLICT (id) DO NOTHING",
            &[text(id), int(now)],
        )?;
        let mut values = vec![text(id), int(now)];
        values.extend(failure.map(text));
        let update = self.statement(
            &format!("UPDATE monitors SET {column} WHERE id = ?1"),
            &values,
        )?;
        self.0.batch(vec![insert, update]).await?;
        Ok(())
    }
}

fn int(value: i64) -> JsValue {
    JsValue::from_f64(value as f64)
}

fn text(value: &str) -> JsValue {
    JsValue::from_str(value)
}

fn json<T: Serialize>(value: &T) -> Result<JsValue> {
    Ok(JsValue::from_str(&serde_json::to_string(value)?))
}
