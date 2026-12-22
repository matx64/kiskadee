use worker::{Request, Result};

use crate::settings::Key;

const COOKIE: &str = "__Host-kiskadee";
const LENGTH: i64 = 30 * 86400;

pub fn start(key: &Key, now: i64) -> String {
    let expires = now + LENGTH;
    let token = key.sign(&format!("session:{expires}"));
    format!("{COOKIE}={expires}.{token}; Path=/; Max-Age={LENGTH}; HttpOnly; Secure; SameSite=Lax")
}

pub fn end() -> String {
    format!("{COOKIE}=; Path=/; Max-Age=0; HttpOnly; Secure; SameSite=Lax")
}

pub fn is_valid(req: &Request, key: &Key, now: i64) -> Result<bool> {
    let cookies = req.headers().get("cookie")?.unwrap_or_default();
    Ok(cookies
        .split(';')
        .filter_map(|cookie| cookie.trim().strip_prefix(COOKIE)?.strip_prefix('='))
        .filter_map(|value| value.split_once('.'))
        .any(|(expires, token)| {
            expires.parse::<i64>().is_ok_and(|expires| now < expires)
                && key.verify(&format!("session:{expires}"), token)
        }))
}
