use kiskadee_core::config::{Config, duration};
use worker::Result;

use crate::{
    overview::{DAY, now},
    store::Store,
};

const LONGEST: i64 = 30 * DAY;

pub struct Refused {
    pub status: u16,
    pub reason: String,
}

pub async fn mute(
    config: &Config,
    store: &Store,
    monitor: Option<&str>,
    length: Option<&str>,
) -> Result<std::result::Result<i64, Refused>> {
    let ids = match select(config, monitor) {
        Ok(ids) => ids,
        Err(refused) => return Ok(Err(refused)),
    };
    let length = match length.map(duration) {
        Some(Ok(seconds)) if seconds <= LONGEST => seconds,
        Some(Ok(_)) => return Ok(Err(invalid("for: use at most 30d"))),
        Some(Err(reason)) => return Ok(Err(invalid(&format!("for: {reason}")))),
        None => return Ok(Err(invalid("add the length, such as for=30m"))),
    };
    let until = now() + length;
    store.mute(&ids, now(), until, monitor.is_none()).await?;
    Ok(Ok(until))
}

pub async fn unmute(
    config: &Config,
    store: &Store,
    monitor: Option<&str>,
) -> Result<std::result::Result<(), Refused>> {
    match select(config, monitor) {
        Ok(ids) => store.unmute(&ids).await.map(Ok),
        Err(refused) => Ok(Err(refused)),
    }
}

fn select<'a>(
    config: &'a Config,
    monitor: Option<&str>,
) -> std::result::Result<Vec<&'a str>, Refused> {
    let ids: Vec<_> = config
        .ids()
        .filter(|id| monitor.is_none_or(|wanted| wanted == *id))
        .collect();
    if ids.is_empty() {
        return Err(Refused {
            status: 404,
            reason: format!("no monitor has the id \"{}\"", monitor.unwrap_or_default()),
        });
    }
    Ok(ids)
}

fn invalid(reason: &str) -> Refused {
    Refused {
        status: 400,
        reason: reason.to_owned(),
    }
}
