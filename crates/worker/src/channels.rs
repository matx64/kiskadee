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
    message::{Message, fit},
};
use resend_rs::{ConfigBuilder, Resend, types::CreateEmailBaseOptions};
use serde_json::{Value, json};
use url::Url;
use worker::{Date, Delay, Env, Fetch, Headers, Method, Request, RequestInit, RequestRedirect};

use crate::probe::{USER_AGENT, read_up_to};

const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_DISCORD: usize = 1900;
const DISCORD_NO_PREVIEWS: u32 = 1 << 2;
const MAX_ANSWER: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Channel {
    Telegram,
    Email,
    Discord,
    Slack,
    Webhook,
}

impl Channel {
    pub fn enabled(config: &Config) -> Vec<Self> {
        [
            (Self::Telegram, config.telegram.is_some()),
            (Self::Email, config.email.is_some()),
            (Self::Discord, config.discord.is_some()),
            (Self::Slack, config.slack.is_some()),
            (Self::Webhook, config.webhook.is_some()),
        ]
        .into_iter()
        .filter_map(|(channel, enabled)| enabled.then_some(channel))
        .collect()
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Telegram => "telegram",
            Self::Email => "email",
            Self::Discord => "discord",
            Self::Slack => "slack",
            Self::Webhook => "webhook",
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
                (Self::Discord, ..) => send_discord(env, message, key).await,
                (Self::Slack, ..) => send_slack(env, message, key).await,
                (Self::Webhook, ..) => send_webhook(env, message, key).await,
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

async fn send_discord(env: &Env, message: &Message, key: &str) -> Result<(), String> {
    let mut url = webhook_url(env, "DISCORD_WEBHOOK_URL")?;
    url.query_pairs_mut().append_pair("wait", "true");
    let escaped = Message {
        subject: escape_markdown(&message.subject),
        body: escape_markdown(&message.body),
    };
    let payload = json!({
        "content": fit(&escaped, MAX_DISCORD),
        "allowed_mentions": { "parse": [] },
        "flags": DISCORD_NO_PREVIEWS,
    });
    post(&url, &payload, key).await.map_err(Failure::explain)
}

async fn send_slack(env: &Env, message: &Message, key: &str) -> Result<(), String> {
    let text = message
        .body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let payload = json!({
        "text": text,
        "mrkdwn": false,
        "unfurl_links": false,
        "unfurl_media": false,
    });
    let url = webhook_url(env, "SLACK_WEBHOOK_URL")?;
    post(&url, &payload, key).await.map_err(Failure::explain)
}

async fn send_webhook(env: &Env, message: &Message, key: &str) -> Result<(), String> {
    let payload = json!({ "title": message.subject, "message": message.body });
    let url = webhook_url(env, "WEBHOOK_URL")?;
    post(&url, &payload, key)
        .await
        .map_err(|failure| failure.reason)
}

fn escape_markdown(text: &str) -> String {
    let lines = text.split('\n').map(|line| {
        if line.starts_with("http") {
            return line.to_owned();
        }
        let mut escaped = String::with_capacity(line.len());
        for letter in line.chars() {
            if matches!(letter, '\\' | '*' | '_' | '~' | '`' | '|') {
                escaped.push('\\');
            }
            escaped.push(letter);
        }
        escaped
    });
    lines.collect::<Vec<_>>().join("\n")
}

struct Failure {
    reason: String,
    answer: String,
}

impl Failure {
    fn new(reason: String) -> Self {
        Self {
            reason,
            answer: String::new(),
        }
    }

    fn explain(self) -> String {
        match self.answer.trim() {
            "" => self.reason,
            answer => format!("{}: {answer}", self.reason),
        }
    }
}

fn webhook_url(env: &Env, name: &str) -> Result<Url, String> {
    Url::parse(secret(env, name)?.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| format!("{name} isn't a URL"))
}

async fn post(url: &Url, payload: &Value, key: &str) -> Result<(), Failure> {
    let request = || {
        let headers = Headers::new();
        headers.set("content-type", "application/json")?;
        headers.set("user-agent", USER_AGENT)?;
        headers.set("idempotency-key", key)?;
        let mut init = RequestInit::new();
        init.with_method(Method::Post)
            .with_headers(headers)
            .with_redirect(RequestRedirect::Manual)
            .with_body(Some(payload.to_string().into()));
        Request::new_with_init(url.as_str(), &init)
    };
    let request = request().map_err(|_| Failure::new("the webhook URL isn't valid".to_owned()))?;
    let mut response = Fetch::Request(request)
        .send()
        .await
        .map_err(|_| Failure::new("couldn't connect to the webhook".to_owned()))?;
    let status = response.status_code();
    if (200..300).contains(&status) {
        return Ok(());
    }
    let answer = match response.stream() {
        Ok(stream) => read_up_to(stream, MAX_ANSWER).await.unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    Err(Failure {
        reason: format!("returned {status}"),
        answer: String::from_utf8_lossy(&answer).into_owned(),
    })
}

fn secret(env: &Env, name: &str) -> Result<String, String> {
    env.secret(name)
        .map(|value| value.to_string())
        .map_err(|_| format!("the {name} secret isn't set"))
}

pub fn var(env: &Env, name: &str, default: &str) -> String {
    env.var(name)
        .map_or_else(|_| default.to_owned(), |value| value.to_string())
}
