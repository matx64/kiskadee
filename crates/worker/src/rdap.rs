use jiff::{Timestamp, civil::Date, tz::TimeZone};
use serde::{Deserialize, de::DeserializeOwned};
use url::Url;
use worker::{AbortSignal, Env, Fetch, Headers, Request, RequestInit};

use crate::{
    channels::var,
    probe::{USER_AGENT, read_up_to},
};

pub const LOOKUP_TIME: i64 = 2 * TIMEOUT as i64;
const TIMEOUT: u32 = 10;
const LIST_AGE: i32 = 86400;
const MAX_ANSWER: usize = 1024 * 1024;

#[derive(Deserialize)]
struct Registries {
    services: Vec<(Vec<String>, Vec<String>)>,
}

#[derive(Deserialize)]
struct Registration {
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    #[serde(rename = "eventAction")]
    action: String,
    #[serde(rename = "eventDate")]
    date: Option<String>,
}

pub async fn expiry(env: &Env, name: &str) -> Result<i64, String> {
    let encoded = Url::parse(&format!("https://{name}"))
        .ok()
        .and_then(|url| url.domain().map(str::to_owned))
        .ok_or_else(|| format!("{name} isn't a domain"))?;
    let list = var(
        env,
        "RDAP_REGISTRIES_URL",
        "https://data.iana.org/rdap/dns.json",
    );
    let registries: Registries = get(&list, Some(LIST_AGE))
        .await
        .map_err(|e| format!("the list of registries {e}"))?;
    let ending = encoded.rsplit('.').next().unwrap_or(&encoded);
    let server = registries
        .services
        .into_iter()
        .find(|(endings, _)| {
            endings
                .iter()
                .any(|known| known.eq_ignore_ascii_case(ending))
        })
        .and_then(|(_, servers)| {
            let secure = servers.iter().find(|server| server.starts_with("https://"));
            secure.or(servers.first()).cloned()
        })
        .ok_or_else(|| format!("the .{ending} registry doesn't publish expiry dates"))?;
    let registration: Registration = get(&format!("{}/domain/{encoded}", server.trim_end_matches('/')), None)
        .await
        .map_err(|e| match e.as_str() {
            "returned 404" => format!("the .{ending} registry doesn't know {name}. Use the domain you registered, without a subdomain"),
            _ => format!("the .{ending} registry {e}"),
        })?;
    registration
        .events
        .iter()
        .find(|event| event.action == "expiration")
        .and_then(|event| timestamp(event.date.as_deref()?))
        .ok_or_else(|| format!("the .{ending} registry doesn't publish the expiry date of {name}"))
}

fn timestamp(text: &str) -> Option<i64> {
    let time = text.parse::<Timestamp>().ok();
    let midnight = || {
        let date = text.parse::<Date>().ok()?;
        TimeZone::UTC.to_timestamp(date.at(0, 0, 0, 0)).ok()
    };
    time.or_else(midnight).map(Timestamp::as_second)
}

async fn get<T: DeserializeOwned>(url: &str, cache: Option<i32>) -> Result<T, String> {
    let request = || {
        let headers = Headers::new();
        headers.set("accept", "application/rdap+json, application/json")?;
        headers.set("user-agent", USER_AGENT)?;
        let mut init = RequestInit::new();
        init.with_headers(headers);
        if let Some(seconds) = cache {
            init.cf.cache_everything = Some(true);
            init.cf.cache_ttl = Some(seconds);
        }
        Request::new_with_init(url, &init)
    };
    let request = request().map_err(|_| "has a wrong address".to_owned())?;
    let signal = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(TIMEOUT * 1000));
    let mut response = Fetch::Request(request)
        .send_with_signal(&signal)
        .await
        .map_err(|_| "didn't answer".to_owned())?;
    let status = response.status_code();
    if status != 200 {
        return Err(format!("returned {status}"));
    }
    let body = match response.stream() {
        Ok(stream) => read_up_to(stream, MAX_ANSWER)
            .await
            .map_err(|_| "didn't finish its answer".to_owned())?,
        Err(_) => Vec::new(),
    };
    serde_json::from_slice(&body).map_err(|_| "sent an answer Kiskadee can't read".to_owned())
}
