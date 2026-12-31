use serde_json::json;
use worker::{Env, Method, Request, Response, Result};

use crate::{
    channels::send_test,
    mute,
    overview::{Kind, Overview, STALE_RUN, State, now},
    pages,
    probe::read_up_to,
    settings::{Key, config},
    store::{Ping, Store},
};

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
        (Method::Post, ["api", action @ ("mute" | "unmute")]) => match authorize(&req, env)? {
            Ok(_) => mute(&req, env, action).await,
            Err(response) => Ok(response),
        },
        (_, ["api" | "ping" | "health", ..]) => Response::error("Not found", 404),
        _ => pages::handle(req, env, &segments).await,
    }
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
        Some(run) if (now - run.finished_at).abs() > STALE_RUN => {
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
    let store = Store::open(env)?;
    let overview = Overview::load(&*config()?, &store).await?;
    let origin = req.url()?.origin().ascii_serialization();
    let monitors: Vec<_> = overview
        .monitors
        .iter()
        .map(|monitor| {
            let id = &monitor.id;
            let mut value = json!({
                "id": id,
                "name": monitor.name,
                "state": match monitor.state {
                    State::Down => "down",
                    State::Waiting => "waiting",
                    State::Up | State::Checking | State::Late => "up",
                },
                "since": monitor.since,
                "reason": monitor.reason,
                "muted_until": monitor.muted_until,
            });
            match &monitor.kind {
                Kind::Site { url, response } => {
                    value["url"] = json!(url);
                    value["response_ms"] = json!(response);
                }
                Kind::Job { last_ok_at, .. } => {
                    value["last_ok_at"] = json!(last_ok_at);
                    value["ping_url"] = json!(format!("{origin}/ping/{id}/{}", key.job_token(id)));
                }
            }
            value
        })
        .collect();
    let known = store.domains().await?;
    let domains: Vec<_> = config()?
        .domains
        .iter()
        .map(|name| {
            let domain = known.get(name);
            json!({
                "name": name,
                "expires_at": domain.and_then(|domain| domain.expires_at),
                "error": domain.and_then(|domain| domain.error.as_deref()),
            })
        })
        .collect();
    Response::from_json(&json!({
        "last_run_at": overview.last_run,
        "monitors": monitors,
        "domains": domains,
        "undelivered_alerts": store.pending().await?,
    }))
}

async fn mute(req: &Request, env: &Env, action: &str) -> Result<Response> {
    let url = req.url()?;
    if let Some((name, _)) = url
        .query_pairs()
        .find(|(name, _)| !matches!(name.as_ref(), "for" | "monitor"))
    {
        return Response::error(format!("unknown parameter \"{name}\""), 400);
    }
    let value = |wanted: &str| {
        url.query_pairs()
            .find(|(name, _)| name == wanted)
            .map(|(_, value)| value.into_owned())
    };
    let (config, store, monitor) = (config()?, Store::open(env)?, value("monitor"));
    let result = if action == "mute" {
        mute::mute(&config, &store, monitor.as_deref(), value("for").as_deref())
            .await?
            .map(Some)
    } else {
        mute::unmute(&config, &store, monitor.as_deref())
            .await?
            .map(|()| None)
    };
    match result {
        Ok(until) => Response::from_json(&json!({ "muted_until": until })),
        Err(refused) => Response::error(refused.reason, refused.status),
    }
}

async fn test(env: &Env) -> Result<Response> {
    let results = send_test(env, &*config()?).await;
    let failed = results.iter().any(|result| result.error.is_some());
    let outcomes: serde_json::Map<_, _> = results
        .into_iter()
        .map(|result| {
            let outcome = result.error.unwrap_or_else(|| "sent".to_owned());
            (result.channel.name().to_owned(), outcome.into())
        })
        .collect();
    let response = Response::from_json(&outcomes)?;
    Ok(response.with_status(if failed { 502 } else { 200 }))
}
