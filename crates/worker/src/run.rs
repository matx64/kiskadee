use std::collections::{HashMap, HashSet};

use futures_util::{StreamExt, stream};
use kiskadee_core::{
    config::Config,
    message::{Alert, Message, shorten},
    schedule::Pings,
    status::Status,
};
use worker::{Env, Result, console_error, console_warn};

use crate::{
    channels::Channel,
    probe::{Check, probe},
    rdap::{self, LOOKUP_TIME},
    settings::config,
    store::{Changes, Incident, Row, Store, Update},
};

const CONNECTIONS: usize = 6;
const DELIVERY_TIME: i64 = 180;
const MAX_REASON: usize = 300;

pub async fn run(env: &Env, now: i64) -> Result<()> {
    let config = config()?;
    let store = Store::open(env)?;
    let slowest = config.sites.iter().map(|site| site.timeout).max();
    let rounds = config.sites.len().div_ceil(CONNECTIONS) as i64;
    let lease_until = now + rounds * slowest.unwrap_or(0) + LOOKUP_TIME + DELIVERY_TIME;
    if !store.start_run(now, lease_until).await? {
        console_warn!("skipped: another run is going or already checked this minute");
        return Ok(());
    }
    let result = check_and_alert(env, &config, &store, now).await;
    match &result {
        Ok(responses) => store.finish_run(lease_until, now, responses).await?,
        Err(_) => store.abandon_run(lease_until).await?,
    }
    result.map(|_| ())
}

async fn check_and_alert(
    env: &Env,
    config: &Config,
    store: &Store,
    now: i64,
) -> Result<HashMap<String, i64>> {
    let rows = store.monitors().await?;
    let checks: Vec<_> = stream::iter(&config.sites)
        .map(|site| probe(env, site))
        .buffered(CONNECTIONS)
        .collect()
        .await;
    let responses = config
        .sites
        .iter()
        .zip(&checks)
        .filter_map(|(site, check)| Some((site.id.clone(), check.response?)))
        .collect();
    let changes = evaluate(config, &rows, checks, now);
    store.apply(&changes, now).await?;
    deliver(env, config, store, now).await?;
    if let Err(e) = check_domain(env, config, store, now).await {
        console_error!("domain check failed: {e}");
    }
    Ok(responses)
}

fn evaluate(config: &Config, rows: &HashMap<String, Row>, checks: Vec<Check>, now: i64) -> Changes {
    let mut changes = Changes::default();
    let mut alerts = Vec::new();
    let mut advance =
        |id: &str, name: &str, url, check: std::result::Result<(), String>, failures, successes| {
            let check = check.map_err(|reason| shorten(&reason, MAX_REASON));
            let row = rows.get(id);
            let status = row.map_or_else(|| Status::up(now), Row::status);
            let muted_until = row.and_then(|row| row.muted_until);
            let (next, change) = status.advance(
                check,
                failures,
                successes,
                config.remind_every,
                muted_until,
                now,
            );
            match (status.down, next.down) {
                (false, true) => changes.opened.push(Incident {
                    id: id.to_owned(),
                    since: next.since,
                    reason: next.reason.clone().unwrap_or_default(),
                }),
                (true, false) => changes.closed.push(id.to_owned()),
                _ => {}
            }
            if row.is_none() || next != status {
                changes.updates.push(Update::new(id, next));
            }
            let Some(change) = change else { return };
            alerts.push(Alert {
                name: name.to_owned(),
                url,
                change,
            });
        };

    for (site, check) in config.sites.iter().zip(checks) {
        let url = Some(site.url.to_string());
        advance(
            &site.id,
            &site.name,
            url,
            check.result,
            site.failures,
            site.successes,
        );
    }
    for job in &config.jobs {
        let pings = rows.get(&job.id).map_or_else(
            || Pings {
                created_at: now,
                ..Pings::default()
            },
            Row::pings,
        );
        let while_running = || {
            let status = rows.get(&job.id)?.status();
            status.check_while_running(pings.last_ok_at)
        };
        if let Some(check) = job.rules.check(&pings, now).or_else(while_running) {
            advance(&job.id, &job.name, None, check, 1, 1);
        }
    }

    let known: HashSet<_> = config.ids().collect();
    changes.removed = rows
        .keys()
        .filter(|id| !known.contains(id.as_str()))
        .cloned()
        .collect();
    if let Some(message) = Message::new(&alerts, &config.timezone) {
        changes.messages = Channel::enabled(config)
            .into_iter()
            .map(|channel| (channel.name(), message.clone()))
            .collect();
    }
    changes
}

async fn check_domain(env: &Env, config: &Config, store: &Store, now: i64) -> Result<()> {
    let mut rows = store.domains().await?;
    let next = config
        .domains
        .iter()
        .map(|name| (name, rows.remove(name).unwrap_or_default()))
        .filter(|(_, domain)| domain.next_check_at <= now)
        .min_by_key(|(_, domain)| domain.next_check_at);
    let mut changes = Changes {
        removed_domains: rows.into_keys().collect(),
        ..Changes::default()
    };
    let Some((name, domain)) = next else {
        return store.apply(&changes, now).await;
    };
    let (domain, notices) = domain.advance(rdap::expiry(env, name).await, now);
    for notice in notices {
        let message = notice.message(name, &config.timezone, now);
        for channel in Channel::enabled(config) {
            changes.messages.push((channel.name(), message.clone()));
        }
    }
    changes.domain = Some((name.clone(), domain));
    store.apply(&changes, now).await
}

async fn deliver(env: &Env, config: &Config, store: &Store, now: i64) -> Result<()> {
    let channels = Channel::enabled(config);
    let mut failing = Vec::new();
    for delivery in store.due_deliveries(now).await? {
        let Some(channel) = channels
            .iter()
            .find(|channel| channel.name() == delivery.channel)
        else {
            store.delivered(delivery.id).await?;
            continue;
        };
        if failing.contains(&delivery.channel) {
            continue;
        }
        let message = Message {
            subject: delivery.subject.clone(),
            body: delivery.body.clone(),
        };
        let key = format!("kiskadee-{}-{}", delivery.created_at, delivery.id);
        match channel.send(env, config, &message, &key).await {
            Ok(()) => store.delivered(delivery.id).await?,
            Err(error) => {
                console_error!("{} alert failed: {error}", delivery.channel);
                store.retry_later(&delivery, &error, now).await?;
                failing.push(delivery.channel);
            }
        }
    }
    Ok(())
}
