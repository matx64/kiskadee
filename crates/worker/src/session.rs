use worker::{Env, Request, Result};

use crate::settings::Key;

const SECURE_COOKIE: &str = "__Host-kiskadee";
const PLAIN_COOKIE: &str = "kiskadee";
const LENGTH: i64 = 30 * 86400;

fn is_secure(req: &Request, env: &Env) -> Result<bool> {
    Ok(env.var("OWN_SERVER").is_err() || req.url()?.scheme() == "https")
}

fn cookie(req: &Request, env: &Env, value: &str, age: i64) -> Result<String> {
    let (name, secure) = if is_secure(req, env)? {
        (SECURE_COOKIE, "; Secure")
    } else {
        (PLAIN_COOKIE, "")
    };
    Ok(format!(
        "{name}={value}; Path=/; Max-Age={age}; HttpOnly; SameSite=Lax{secure}"
    ))
}

pub fn start(req: &Request, env: &Env, key: &Key, now: i64) -> Result<String> {
    let expires = now + LENGTH;
    let token = key.sign(&format!("session:{expires}"));
    cookie(req, env, &format!("{expires}.{token}"), LENGTH)
}

pub fn end(req: &Request, env: &Env) -> Result<String> {
    cookie(req, env, "", 0)
}

pub fn is_valid(req: &Request, env: &Env, key: &Key, now: i64) -> Result<bool> {
    let name = if is_secure(req, env)? {
        SECURE_COOKIE
    } else {
        PLAIN_COOKIE
    };
    let cookies = req.headers().get("cookie")?.unwrap_or_default();
    Ok(cookies
        .split(';')
        .filter_map(|cookie| cookie.trim().strip_prefix(name)?.strip_prefix('='))
        .filter_map(|value| value.split_once('.'))
        .any(|(expires, token)| {
            expires.parse::<i64>().is_ok_and(|expires| now < expires)
                && key.verify(&format!("session:{expires}"), token)
        }))
}
