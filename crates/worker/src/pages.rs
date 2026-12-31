use std::cell::RefCell;

use kiskadee_core::config::Config;
use maud::Html;
use url::form_urlencoded;
use worker::{Env, Method, Request, Response, Result};

use crate::{
    channels::send_test,
    mute,
    overview::{Overview, now},
    probe::read_up_to,
    session,
    settings::{Key, config},
    store::Store,
    views,
};

const MAX_FORM: usize = 1024;
const PUBLIC_AGE: i64 = 60;
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; font-src 'self'; img-src 'self'; manifest-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'";

thread_local! {
    static PUBLIC: RefCell<Option<(i64, Html)>> = const { RefCell::new(None) };
}

pub async fn handle(mut req: Request, env: &Env, segments: &[&str]) -> Result<Response> {
    let config = config()?;
    let method = match req.method() {
        Method::Head => Method::Get,
        method => method,
    };
    if let (Method::Get, ["status"]) = (&method, segments) {
        return public(env, &config).await;
    }

    let Some(key) = Key::load(env) else {
        return html(views::missing_key(), 500);
    };
    let signed_in = session::is_valid(&req, env, &key, now())?;
    match (&method, segments) {
        (Method::Get, ["login"]) if signed_in => return redirect("/", None),
        (Method::Get, ["login"]) => return html(views::login(false), 200),
        (Method::Post, ["login"]) => {
            let body = form(&mut req).await?;
            let correct = form_urlencoded::parse(&body)
                .any(|(name, value)| name == "key" && key.matches(value.trim()));
            return if correct {
                redirect("/", Some(&session::start(&req, env, &key, now())?))
            } else {
                html(views::login(true), 401)
            };
        }
        (Method::Post, ["logout"]) => {
            let cookie = signed_in.then(|| session::end(&req, env)).transpose()?;
            return redirect("/login", cookie.as_deref());
        }
        _ => {}
    }
    if !signed_in {
        return match method {
            Method::Get => redirect("/login", None),
            _ => Response::error("Unauthorized", 401),
        };
    }
    private(req, env, &config, &key, &method, segments).await
}

async fn form(req: &mut Request) -> Result<Vec<u8>> {
    match req.stream() {
        Ok(stream) => read_up_to(stream, MAX_FORM).await,
        Err(_) => Ok(Vec::new()),
    }
}

async fn public(env: &Env, config: &Config) -> Result<Response> {
    let Some(page) = &config.status_page else {
        return Response::error("Not found", 404);
    };
    let recent = PUBLIC.with_borrow(|page| {
        page.as_ref()
            .filter(|(at, _)| now() - at < PUBLIC_AGE)
            .map(|(_, page)| page.clone())
    });
    if let Some(page) = recent {
        return html(page, 200);
    }
    let overview = Overview::load(config, &Store::open(env)?).await?;
    let page = views::status_page(page, config, &overview);
    PUBLIC.set(Some((overview.now, page.clone())));
    html(page, 200)
}

async fn private(
    mut req: Request,
    env: &Env,
    config: &Config,
    key: &Key,
    method: &Method,
    segments: &[&str],
) -> Result<Response> {
    let store = Store::open(env)?;
    let overview = Overview::load(config, &store).await?;
    match (method, segments) {
        (Method::Get, [""]) => {
            let pending = store.pending().await?;
            let domains = store.domains().await?;
            html(views::monitors(config, &overview, &pending, &domains), 200)
        }
        (Method::Get, ["monitors", id]) => {
            let Some(monitor) = overview.monitors.iter().find(|monitor| monitor.id == *id) else {
                return html(views::not_found(&overview), 404);
            };
            let incidents = store.latest_incidents(Some(id)).await?;
            let origin = req.url()?.origin().ascii_serialization();
            let ping_url = format!("{origin}/ping/{id}/{}", key.job_token(id));
            html(
                views::monitor(config, &overview, monitor, &incidents, &ping_url),
                200,
            )
        }
        (Method::Get, ["incidents"]) => {
            let incidents = store.latest_incidents(None).await?;
            html(views::incidents(config, &overview, &incidents), 200)
        }
        (Method::Get, ["alerts"]) => {
            let pending = store.pending().await?;
            html(views::alerts(config, &overview, &pending, &[]), 200)
        }
        (Method::Post, ["alerts", "test"]) => {
            let results = send_test(env, config).await;
            let pending = store.pending().await?;
            html(views::alerts(config, &overview, &pending, &results), 200)
        }
        (Method::Post, [action @ ("mute" | "unmute")]) => {
            let body = form(&mut req).await?;
            let value = |wanted: &str| {
                form_urlencoded::parse(&body)
                    .find(|(name, _)| name == wanted)
                    .map(|(_, value)| value.into_owned())
            };
            let monitor = value("monitor");
            let result = if *action == "mute" {
                mute::mute(config, &store, monitor.as_deref(), value("for").as_deref())
                    .await?
                    .map(|_| ())
            } else {
                mute::unmute(config, &store, monitor.as_deref()).await?
            };
            match (result, monitor) {
                (Err(refused), _) => Response::error(refused.reason, refused.status),
                (Ok(()), Some(id)) => redirect(&format!("/monitors/{id}"), None),
                (Ok(()), None) => redirect("/", None),
            }
        }
        _ => html(views::not_found(&overview), 404),
    }
}

fn html(markup: Html, status: u16) -> Result<Response> {
    let mut response = Response::from_html(markup.into_string())?.with_status(status);
    let headers = response.headers_mut();
    headers.set("content-security-policy", POLICY)?;
    headers.set("cache-control", "no-store")?;
    headers.set("referrer-policy", "same-origin")?;
    headers.set("x-content-type-options", "nosniff")?;
    Ok(response)
}

fn redirect(location: &str, cookie: Option<&str>) -> Result<Response> {
    let mut response = Response::empty()?.with_status(303);
    let headers = response.headers_mut();
    headers.set("location", location)?;
    headers.set("cache-control", "no-store")?;
    if let Some(cookie) = cookie {
        headers.set("set-cookie", cookie)?;
    }
    Ok(response)
}
