mod channels;
mod mute;
mod overview;
mod pages;
mod probe;
mod rdap;
mod routes;
mod run;
mod session;
mod settings;
mod store;
mod views;

use wasm_bindgen::prelude::*;
use worker::*;

#[wasm_bindgen]
pub fn check(config: &str) -> std::result::Result<(), JsError> {
    kiskadee_core::config::Config::parse(config)
        .map(|_| ())
        .map_err(|e| JsError::new(&format!("kiskadee.toml: {e}")))
}

#[event(scheduled)]
async fn scheduled(event: ScheduledEvent, env: Env, _ctx: ScheduleContext) {
    let now = (event.schedule() / 1000.0) as i64;
    if let Err(e) = run::run(&env, now).await {
        console_error!("run failed: {e}");
    }
}

#[event(fetch)]
async fn fetch(req: Request, env: Env, _ctx: Context) -> Result<Response> {
    routes::handle(req, &env).await.or_else(|e| {
        console_error!("request failed: {e}");
        Response::error("Internal error", 500)
    })
}
