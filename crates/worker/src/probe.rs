use futures_util::StreamExt;
use kiskadee_core::config::{Site, fill_secrets};
use memchr::memmem;
use worker::{
    AbortSignal, ByteStream, CacheMode, Date, Env, Fetch, Headers, Method, Request, RequestInit,
    RequestRedirect, Response, Result,
};

use crate::channels::secret;

const MAX_BODY: usize = 1024 * 1024;
pub const USER_AGENT: &str = concat!(
    "kiskadee/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/matx64/kiskadee)"
);

pub struct Check {
    pub result: std::result::Result<(), String>,
    pub response: Option<i64>,
}

pub async fn probe(env: &Env, site: &Site) -> Check {
    let request = match request(env, site) {
        Ok(request) => request,
        Err(reason) => {
            return Check {
                result: Err(reason),
                response: None,
            };
        }
    };
    let milliseconds = u32::try_from(site.timeout * 1000).unwrap_or(u32::MAX);
    let signal = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(milliseconds));
    let started = Date::now().as_millis();
    let (result, response) = match Fetch::Request(request).send_with_signal(&signal).await {
        Ok(response) => {
            let elapsed = Date::now().as_millis().saturating_sub(started);
            (verify(site, response).await, Some(elapsed as i64))
        }
        Err(e) => (Err(format!("couldn't connect: {e}")), None),
    };
    Check {
        result: if signal.aborted() && result.is_err() {
            Err(format!("didn't respond within {}s", site.timeout))
        } else {
            result
        },
        response,
    }
}

async fn verify(site: &Site, mut response: Response) -> std::result::Result<(), String> {
    let status = response.status_code();
    let accepted = match &site.status {
        Some(codes) => codes.contains(&status),
        None => (200..300).contains(&status),
    };
    let body = response.stream();
    if !accepted {
        return Err(explain(status, &response));
    }
    let Some(expected) = &site.contains else {
        return Ok(());
    };
    let bytes = match body {
        Ok(stream) => read_up_to(stream, MAX_BODY)
            .await
            .map_err(|e| format!("couldn't read the response: {e}"))?,
        Err(_) => Vec::new(),
    };
    if memmem::find(&bytes, expected.as_bytes()).is_some() {
        Ok(())
    } else {
        Err(format!("the response doesn't contain \"{expected}\""))
    }
}

fn request(env: &Env, site: &Site) -> std::result::Result<Request, String> {
    let headers = Headers::new();
    headers
        .set("user-agent", USER_AGENT)
        .map_err(|e| e.to_string())?;
    for (name, value) in &site.headers {
        let value = fill_secrets(value, |name| secret(env, name).ok())
            .map_err(|e| format!("couldn't check: the {name} header {e}"))?;
        headers
            .set(name, value.trim())
            .map_err(|_| format!("couldn't check: the {name} header has a value it can't send"))?;
    }
    let mut init = RequestInit::new();
    init.with_method(Method::Get)
        .with_headers(headers)
        .with_redirect(RequestRedirect::Manual);
    init.cache = Some(CacheMode::NoStore);
    Request::new_with_init(site.url.as_str(), &init).map_err(|e| format!("couldn't check: {e}"))
}

fn explain(status: u16, response: &Response) -> String {
    match status {
        300..400 => match response.headers().get("location").ok().flatten() {
            Some(location) => format!("returned {status}, a redirect to {location}"),
            None => format!("returned {status}"),
        },
        526 => format!("returned {status}, the TLS certificate isn't valid"),
        520..=530 => format!("returned {status}, Cloudflare couldn't reach the server"),
        _ => format!("returned {status}"),
    }
}

pub async fn read_up_to(mut stream: ByteStream, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = stream.next().await {
        bytes.extend_from_slice(&chunk?);
        if bytes.len() >= limit {
            bytes.truncate(limit);
            break;
        }
    }
    Ok(bytes)
}
