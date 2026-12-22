use kiskadee_core::{config::Job, message::Message};
use serde_json::json;
use worker::{Date, Env, Method, Request, Response, Result};

use crate::{
    channels::Channel,
    probe::read_up_to,
    settings::{Key, config},
    store::{Ping, Row, Store},
};

const STALE_RUN: i64 = 300;
const STALE_ALERT: i64 = 900;
const MAX_FAILURE: usize = 1024;

pub async fn handle(req: Request, env: &Env) -> Result<Response> {
    let path = req.path();
    let segments: Vec<_> = path.trim_matches('/').split('/').collect();
    match (req.method(), segments.as_slice()) {
        (Method::Get | Method::Head, ["health"]) => health(env).await,
        (Method::Get | Method::Post, ["ping", id, token]) => ping(req, env, id, token, "0").await,
        (Method::Get | Method::Post, ["ping", id, token, event]) => {
            ping(req, env, id, token, event).await
        }
        (Method::Get, ["api", "status"]) => match authorize(&req, env)? {
            Ok(key) => status(&req, env, &key).await,
            Err(response) => Ok(response),
        },
        (Method::Post, ["api", "test"]) => match authorize(&req, env)? {
            Ok(_) => test(env).await,
            Err(response) => Ok(response),
        },
        _ => Response::error("Not found", 404),
    }
}

fn now() -> i64 {
    (Date::now().as_millis() / 1000) as i64
}

fn key_missing() -> Result<Response> {
    Response::error("Set the KISKADEE_KEY secret to at least 32 characters", 500)
}

fn authorize(req: &Request, env: &Env) -> Result<std::result::Result<Key, Response>> {
    let Some(key) = Key::load(env) else {
        return key_missing().map(Err);
    };
    let header = req.headers().get("authorization")?.unwrap_or_default();
    match header.strip_prefix("Bearer ") {
        Some(token) if key.matches(token) => Ok(Ok(key)),
        _ => Response::error("Unauthorized", 401).map(Err),
    }
}

async fn health(env: &Env) -> Result<Response> {
    let store = Store::open(env)?;
    let now = now();
    match store.last_run().await? {
        None => return Response::error("Waiting for the first run", 503),
        Some(at) if now - at > STALE_RUN => {
            return Response::error("Checks stopped running", 503);
        }
        Some(_) => {}
    }
    let stuck = store
        .pending()
        .await?
        .iter()
        .any(|alert| now - alert.created_at > STALE_ALERT);
    if stuck {
        return Response::error("Alerts can't be delivered", 503);
    }
    Response::ok("ok")
}

async fn ping(mut req: Request, env: &Env, id: &str, token: &str, event: &str) -> Result<Response> {
    let Some(key) = Key::load(env) else {
        return key_missing();
    };
    let config = config()?;
    let known = config.jobs.iter().any(|job| job.id == id);
    if !key.job_token_matches(id, token) || !known {
        return Response::error("Not found", 404);
    }
    let store = Store::open(env)?;
    match event {
        "0" => store.ping(id, Ping::Ok, now()).await?,
        "start" => store.ping(id, Ping::Start, now()).await?,
        _ => {
            let code = match event {
                "fail" => None,
                code => match code.parse::<i64>() {
                    Ok(code) => Some(code),
                    Err(_) => return Response::error("Not found", 404),
                },
            };
            let body = match req.stream() {
                Ok(stream) => read_up_to(stream, MAX_FAILURE).await?,
                Err(_) => Vec::new(),
            };
            let body = String::from_utf8_lossy(&body);
            let message = match (code, body.trim()) {
                (None, body) => body.to_owned(),
                (Some(code), "") => format!("exit code {code}"),
                (Some(code), body) => format!("exit code {code}: {body}"),
            };
            store.ping(id, Ping::Fail(&message), now()).await?;
        }
    }
    Response::ok("ok")
}

async fn status(req: &Request, env: &Env, key: &Key) -> Result<Response> {
    let config = config()?;
    let store = Store::open(env)?;
    let rows = store.monitors().await?;
    let origin = req.url()?.origin().ascii_serialization();

    let state = |id: &str, name: &str| {
        let status = rows.get(id).map(Row::status);
        json!({
            "id": id,
            "name": name,
            "state": match &status {
                None => "new",
                Some(status) if status.down => "down",
                Some(_) => "up",
            },
            "since": status.as_ref().map(|status| status.since),
            "reason": status.and_then(|status| status.reason),
        })
    };
    let sites: Vec<_> = config
        .sites
        .iter()
        .map(|site| {
            let mut value = state(&site.id, &site.name);
            value["url"] = json!(site.url.as_str());
            value
        })
        .collect();
    let jobs: Vec<_> = config
        .jobs
        .iter()
        .map(|Job { id, name, .. }| {
            let mut value = state(id, name);
            value["last_ok_at"] = json!(rows.get(id).and_then(|row| row.last_ok_at));
            value["ping_url"] = json!(format!("{origin}/ping/{id}/{}", key.job_token(id)));
            value
        })
        .collect();
    Response::from_json(&json!({
        "last_run_at": store.last_run().await?,
        "sites": sites,
        "jobs": jobs,
        "undelivered_alerts": store.pending().await?,
    }))
}

async fn test(env: &Env) -> Result<Response> {
    let config = config()?;
    let message = Message {
        subject: "🐦 Kiskadee test alert".to_owned(),
        body: "🐦 Kiskadee test alert\nIf you can read this, alerts work.".to_owned(),
    };
    let key = format!("kiskadee-test-{}", Date::now().as_millis());
    let mut results = serde_json::Map::new();
    let mut failed = false;
    for channel in Channel::enabled(&config) {
        let result = channel.send(env, &config, &message, &key).await;
        failed |= result.is_err();
        let outcome = result.err().unwrap_or_else(|| "sent".to_owned());
        results.insert(channel.name().to_owned(), outcome.into());
    }
    let response = Response::from_json(&results)?;
    Ok(response.with_status(if failed { 502 } else { 200 }))
}
