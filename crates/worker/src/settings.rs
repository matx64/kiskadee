use std::{cell::OnceCell, rc::Rc};

use hmac::{Hmac, KeyInit, Mac};
use kiskadee_core::config::Config;
use sha2::Sha256;
use subtle::ConstantTimeEq;
use wasm_bindgen::JsValue;
use worker::{Env, Error, Result};

const MIN_KEY_LENGTH: usize = 32;
const TOKEN_BYTES: usize = 16;

thread_local! {
    static CONFIG: OnceCell<Rc<Config>> = const { OnceCell::new() };
}

pub fn config() -> Result<Rc<Config>> {
    CONFIG.with(|cell| {
        if let Some(config) = cell.get() {
            return Ok(config.clone());
        }
        let text =
            js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("__kiskadee_config"))?
                .as_string()
                .ok_or_else(|| {
                    Error::RustError("start the Worker with kiskadee(config)".to_owned())
                })?;
        let config = Config::parse(&text).map_err(|e| Error::RustError(e.to_string()))?;
        Ok(cell.get_or_init(|| Rc::new(config)).clone())
    })
}

pub struct Key(String);

impl Key {
    pub fn load(env: &Env) -> Option<Self> {
        let key = env.secret("KISKADEE_KEY").ok()?.to_string();
        (key.len() >= MIN_KEY_LENGTH).then_some(Self(key))
    }

    pub fn matches(&self, candidate: &str) -> bool {
        self.0.as_bytes().ct_eq(candidate.as_bytes()).into()
    }

    pub fn sign(&self, text: &str) -> String {
        let mut mac = Hmac::<Sha256>::new_from_slice(self.0.as_bytes())
            .expect("HMAC accepts keys of any length");
        mac.update(text.as_bytes());
        mac.finalize().into_bytes()[..TOKEN_BYTES]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    pub fn verify(&self, text: &str, token: &str) -> bool {
        self.sign(text).as_bytes().ct_eq(token.as_bytes()).into()
    }

    pub fn job_token(&self, id: &str) -> String {
        self.sign(&format!("ping:{id}"))
    }

    pub fn job_token_matches(&self, id: &str, token: &str) -> bool {
        self.verify(&format!("ping:{id}"), token)
    }
}
