use std::time::Duration;

use frankenstein::{
    AsyncTelegramApi, Error as TelegramError,
    client_reqwest::Bot,
    methods::SendMessageParams,
    types::{ChatId as TelegramChatId, LinkPreviewOptions},
};
use futures_util::future::{Either, select};
use kiskadee_core::{
    config::{ChatId, Config, Email, Telegram},
    message::Message,
};
use resend_rs::{ConfigBuilder, Resend, types::CreateEmailBaseOptions};
use worker::{Date, Delay, Env};

const TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Channel {
    Telegram,
    Email,
}

impl Channel {
    pub fn enabled(config: &Config) -> Vec<Self> {
        let telegram = config.telegram.as_ref().map(|_| Self::Telegram);
        let email = config.email.as_ref().map(|_| Self::Email);
        telegram.into_iter().chain(email).collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Email => "email",
        }
    }

    pub async fn send(
        self,
        env: &Env,
        config: &Config,
        message: &Message,
        key: &str,
    ) -> Result<(), String> {
        let sending = Box::pin(async {
            match (self, &config.telegram, &config.email) {
                (Self::Telegram, Some(telegram), _) => send_telegram(env, telegram, message).await,
                (Self::Email, _, Some(email)) => send_email(env, email, message, key).await,
                _ => Err("not configured".to_owned()),
            }
        });
        match select(sending, Delay::from(TIMEOUT)).await {
            Either::Left((result, _)) => result,
            Either::Right(_) => Err("timed out".to_owned()),
        }
    }
}

pub struct TestResult {
    pub channel: Channel,
    pub error: Option<String>,
}

pub async fn send_test(env: &Env, config: &Config) -> Vec<TestResult> {
    let message = Message {
        subject: "Kiskadee test alert".to_owned(),
        body: "Kiskadee test alert\nIf you can read this, alerts work.".to_owned(),
    };
    let key = format!("kiskadee-test-{}", Date::now().as_millis());
    let mut results = Vec::new();
    for channel in Channel::enabled(config) {
        let result = channel.send(env, config, &message, &key).await;
        results.push(TestResult {
            channel,
            error: result.err(),
        });
    }
    results
}

async fn send_telegram(env: &Env, telegram: &Telegram, message: &Message) -> Result<(), String> {
    let token = secret(env, "TELEGRAM_BOT_TOKEN")?;
    let base = var(env, "TELEGRAM_API_URL", "https://api.telegram.org");
    let chat_id = match &telegram.chat_id {
        ChatId::Id(id) => TelegramChatId::Integer(*id),
        ChatId::Channel(name) => TelegramChatId::String(name.clone()),
    };
    let params = SendMessageParams::builder()
        .chat_id(chat_id)
        .text(message.body.as_str())
        .link_preview_options(LinkPreviewOptions::builder().is_disabled(true).build())
        .build();
    Bot::new_url(format!("{base}/bot{token}"))
        .send_message(&params)
        .await
        .map(|_| ())
        .map_err(|e| match e {
            TelegramError::Api(api) => format!("{} {}", api.error_code, api.description),
            other => other.to_string(),
        })
}

async fn send_email(env: &Env, email: &Email, message: &Message, key: &str) -> Result<(), String> {
    let base = var(env, "RESEND_API_URL", "https://api.resend.com")
        .parse()
        .map_err(|e| format!("RESEND_API_URL: {e}"))?;
    let resend = Resend::with_config(
        ConfigBuilder::new(secret(env, "RESEND_API_KEY")?)
            .base_url(base)
            .rate_limit(None)
            .build(),
    );
    let mail = CreateEmailBaseOptions::new(&email.from, &email.to, &message.subject)
        .with_text(&message.body)
        .with_idempotency_key(key);
    resend
        .emails
        .send(mail)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn secret(env: &Env, name: &str) -> Result<String, String> {
    env.secret(name)
        .map(|value| value.to_string())
        .map_err(|_| format!("the {name} secret isn't set"))
}

fn var(env: &Env, name: &str, default: &str) -> String {
    env.var(name)
        .map_or_else(|_| default.to_owned(), |value| value.to_string())
}
