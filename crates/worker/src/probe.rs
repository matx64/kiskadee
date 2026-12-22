use futures_util::StreamExt;
use kiskadee_core::config::Site;
use memchr::memmem;
use worker::{
    AbortSignal, ByteStream, CacheMode, Fetch, Headers, Method, Request, RequestInit,
    RequestRedirect, Response, Result,
};

const MAX_BODY: usize = 1024 * 1024;
const USER_AGENT: &str = concat!(
    "kiskadee/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/matx64/kiskadee)"
);

pub async fn probe(site: &Site) -> std::result::Result<(), String> {
    let milliseconds = u32::try_from(site.timeout * 1000).unwrap_or(u32::MAX);
    let signal = AbortSignal::from(web_sys::AbortSignal::timeout_with_u32(milliseconds));
    let result = attempt(site, &signal).await;
    if signal.aborted() && result.is_err() {
        return Err(format!("didn't respond within {}s", site.timeout));
    }
    result
}

async fn attempt(site: &Site, signal: &AbortSignal) -> std::result::Result<(), String> {
    let unreachable = |e: worker::Error| format!("couldn't connect: {e}");
    let request = request(site).map_err(unreachable)?;
    let mut response = Fetch::Request(request)
        .send_with_signal(signal)
        .await
        .map_err(unreachable)?;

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

fn request(site: &Site) -> Result<Request> {
    let headers = Headers::new();
    headers.set("user-agent", USER_AGENT)?;
    let mut init = RequestInit::new();
    init.with_method(Method::Get)
        .with_headers(headers)
        .with_redirect(RequestRedirect::Manual);
    init.cache = Some(CacheMode::NoStore);
    Request::new_with_init(site.url.as_str(), &init)
}

fn explain(status: u16, response: &Response) -> String {
    match status {
        300..400 => match response.headers().get("location").ok().flatten() {
            Some(location) => format!("returned {status}, a redirect to {location}"),
            None => format!("returned {status}"),
        },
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
