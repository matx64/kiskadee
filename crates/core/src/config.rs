use std::{
    collections::{BTreeMap, HashSet},
    time::Duration,
};

use jiff::tz::TimeZone;
use serde::Deserialize;
use url::Url;

use crate::schedule::{JobRules, Schedule};

const DEFAULT_MAX_SITES: usize = 40;
const MAX_TIMEOUT: i64 = 20;
const MAX_NAME: usize = 100;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("{0}")]
    Syntax(#[from] toml::de::Error),
    #[error("{0}")]
    Invalid(String),
}

#[derive(Debug, Clone)]
pub struct Config {
    pub timezone: TimeZone,
    pub remind_every: Option<i64>,
    pub telegram: Option<Telegram>,
    pub email: Option<Email>,
    pub discord: Option<Webhook>,
    pub slack: Option<Webhook>,
    pub webhook: Option<Webhook>,
    pub status_page: Option<StatusPage>,
    pub sites: Vec<Site>,
    pub jobs: Vec<Job>,
    pub domains: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Telegram {
    pub chat_id: ChatId,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum ChatId {
    Id(i64),
    Channel(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Email {
    pub from: String,
    pub to: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Webhook {}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusPage {
    #[serde(default = "default_title")]
    pub title: String,
}

fn default_title() -> String {
    "Status".to_owned()
}

#[derive(Debug, Clone)]
pub struct Site {
    pub id: String,
    pub name: String,
    pub url: Url,
    pub status: Option<Vec<u16>>,
    pub contains: Option<String>,
    pub headers: BTreeMap<String, String>,
    pub timeout: i64,
    pub failures: u32,
    pub successes: u32,
    pub public: bool,
}

#[derive(Debug, Clone)]
pub struct Job {
    pub id: String,
    pub name: String,
    pub description: String,
    pub rules: JobRules,
    pub public: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    timezone: Option<String>,
    remind_every: Option<Remind>,
    max_sites: Option<usize>,
    telegram: Option<Telegram>,
    email: Option<Email>,
    discord: Option<Webhook>,
    slack: Option<Webhook>,
    webhook: Option<Webhook>,
    status_page: Option<StatusPage>,
    #[serde(default)]
    domains: Vec<String>,
    #[serde(default)]
    site: Vec<RawSite>,
    #[serde(default)]
    job: Vec<RawJob>,
}

#[derive(Deserialize)]
#[serde(untagged, expecting = "expected a duration like \"6h\", or false")]
enum Remind {
    Every(String),
    Enabled(bool),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSite {
    id: String,
    name: Option<String>,
    url: String,
    status: Option<Vec<u16>>,
    contains: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    timeout: Option<String>,
    failures: Option<u32>,
    successes: Option<u32>,
    #[serde(default)]
    public: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawJob {
    id: String,
    name: Option<String>,
    every: Option<String>,
    cron: Option<String>,
    timezone: Option<String>,
    grace: Option<String>,
    max_runtime: Option<String>,
    #[serde(default)]
    public: bool,
}

impl Config {
    pub fn parse(text: &str) -> Result<Self, ConfigError> {
        let raw: RawConfig = toml::from_str(text)?;
        raw.validate().map_err(ConfigError::Invalid)
    }

    pub fn ids(&self) -> impl Iterator<Item = &str> {
        let sites = self.sites.iter().map(|site| site.id.as_str());
        sites.chain(self.jobs.iter().map(|job| job.id.as_str()))
    }
}

impl RawConfig {
    fn validate(self) -> Result<Config, String> {
        let webhooks = [&self.discord, &self.slack, &self.webhook];
        if self.telegram.is_none()
            && self.email.is_none()
            && webhooks.iter().all(|webhook| webhook.is_none())
        {
            return Err(
                "add a [telegram], [email], [discord], [slack] or [webhook] section to receive alerts"
                    .to_owned(),
            );
        }
        if self.email.as_ref().is_some_and(|email| email.to.is_empty()) {
            return Err("email: `to` needs at least one address".to_owned());
        }
        if self.site.is_empty() && self.job.is_empty() {
            return Err("add at least one [[site]] or [[job]]".to_owned());
        }
        let any_public =
            self.site.iter().any(|site| site.public) || self.job.iter().any(|job| job.public);
        if any_public != self.status_page.is_some() {
            return Err("a status page needs a [status_page] section and `public = true` on each site or job it shows".to_owned());
        }
        let max_sites = self.max_sites.unwrap_or(DEFAULT_MAX_SITES);
        if self.site.len() > max_sites {
            return Err(format!(
                "{} sites is over the limit of {max_sites}. It keeps runs inside the Cloudflare free plan. On a paid plan or your own server, raise `max_sites`",
                self.site.len()
            ));
        }

        let mut ids = HashSet::new();
        for id in self
            .site
            .iter()
            .map(|site| &site.id)
            .chain(self.job.iter().map(|job| &job.id))
        {
            let valid = (1..=64).contains(&id.len())
                && id.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_'
                });
            if !valid {
                return Err(format!(
                    "id \"{id}\": use 1 to 64 lowercase letters, digits, `-` or `_`"
                ));
            }
            if !ids.insert(id) {
                return Err(format!("id \"{id}\" is used twice"));
            }
        }

        let timezone = timezone(self.timezone.as_deref().unwrap_or("UTC"))?;
        let remind_every = match self.remind_every {
            None => Some(6 * 3600),
            Some(Remind::Enabled(false)) => None,
            Some(Remind::Enabled(true)) => {
                return Err("remind_every: use a duration like \"6h\", or false".to_owned());
            }
            Some(Remind::Every(text)) => {
                Some(duration(&text).map_err(|e| format!("remind_every: {e}"))?)
            }
        };

        let mut domains = Vec::new();
        let mut encoded = HashSet::new();
        for text in &self.domains {
            let name = domain(text).ok_or_else(|| {
                format!("domains: \"{text}\" is not a domain like \"example.com\"")
            })?;
            if !encoded.insert(name) {
                return Err(format!("domains: \"{text}\" is listed twice"));
            }
            domains.push(text.to_lowercase());
        }

        Ok(Config {
            domains,
            remind_every,
            telegram: self.telegram,
            email: self.email,
            discord: self.discord,
            slack: self.slack,
            webhook: self.webhook,
            status_page: self.status_page,
            sites: self
                .site
                .into_iter()
                .map(|site| in_context("site", &site.id.clone(), site.validate()))
                .collect::<Result<_, _>>()?,
            jobs: self
                .job
                .into_iter()
                .map(|job| in_context("job", &job.id.clone(), job.validate(&timezone)))
                .collect::<Result<_, _>>()?,
            timezone,
        })
    }
}

impl RawSite {
    fn validate(self) -> Result<Site, String> {
        let url = Url::parse(&self.url).map_err(|e| format!("url: {e}"))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err("url: use http:// or https://".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("url: remove the username and password".to_owned());
        }
        if self.status.as_ref().is_some_and(Vec::is_empty) {
            return Err(
                "status: list at least one code, or remove it to accept any 2xx".to_owned(),
            );
        }
        let mut names = HashSet::new();
        for (name, value) in &self.headers {
            if !names.insert(name.to_lowercase()) {
                return Err(format!("headers: \"{name}\" is listed twice"));
            }
            check_header(name, value).map_err(|e| format!("headers: \"{name}\" {e}"))?;
        }
        let timeout = match self.timeout {
            Some(text) => duration(&text).map_err(|e| format!("timeout: {e}"))?,
            None => 10,
        };
        if timeout > MAX_TIMEOUT {
            return Err(format!("timeout: use at most {MAX_TIMEOUT}s"));
        }
        let failures = self.failures.unwrap_or(2);
        if failures == 0 {
            return Err("failures: use 1 or more".to_owned());
        }
        let successes = self.successes.unwrap_or(2);
        if successes == 0 {
            return Err("successes: use 1 or more".to_owned());
        }
        Ok(Site {
            name: name(self.name, &self.id)?,
            id: self.id,
            url,
            status: self.status,
            contains: self.contains,
            headers: self.headers,
            timeout,
            failures,
            successes,
            public: self.public,
        })
    }
}

impl RawJob {
    fn validate(self, default_timezone: &TimeZone) -> Result<Job, String> {
        let description = match (&self.every, &self.cron) {
            (Some(every), _) => format!("Job, every {every}"),
            (_, Some(cron)) => format!("Job, cron {cron}"),
            _ => String::new(),
        };
        let schedule = match (self.every, self.cron) {
            (Some(every), None) => {
                if self.timezone.is_some() {
                    return Err("timezone: only used with `cron`".to_owned());
                }
                Schedule::Every(duration(&every).map_err(|e| format!("every: {e}"))?)
            }
            (None, Some(cron)) => {
                let timezone = match self.timezone {
                    Some(name) => timezone(&name)?,
                    None => default_timezone.clone(),
                };
                Schedule::cron(&cron, timezone).map_err(|e| format!("cron: {e}"))?
            }
            _ => return Err("set either `every` or `cron`".to_owned()),
        };
        let grace = match self.grace {
            Some(text) => duration(&text).map_err(|e| format!("grace: {e}"))?,
            None => 600,
        };
        let max_runtime = self
            .max_runtime
            .map(|text| duration(&text).map_err(|e| format!("max_runtime: {e}")))
            .transpose()?;
        Ok(Job {
            name: name(self.name, &self.id)?,
            id: self.id,
            rules: JobRules {
                schedule,
                grace,
                max_runtime,
            },
            description,
            public: self.public,
        })
    }
}

fn in_context<T>(kind: &str, id: &str, result: Result<T, String>) -> Result<T, String> {
    result.map_err(|e| format!("{kind} \"{id}\": {e}"))
}

fn name(name: Option<String>, id: &str) -> Result<String, String> {
    match name {
        Some(name) if name.chars().count() > MAX_NAME => {
            Err(format!("name: use at most {MAX_NAME} characters"))
        }
        Some(name) => Ok(name),
        None => Ok(id.to_owned()),
    }
}

fn check_header(name: &str, value: &str) -> Result<(), String> {
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b);
    if name.is_empty() || !name.bytes().all(allowed) {
        return Err("is not a header name".to_owned());
    }
    if name.eq_ignore_ascii_case("host") {
        return Err("can't be changed. Kiskadee takes it from the url".to_owned());
    }
    if !value.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return Err("has a character that a header can't send".to_owned());
    }
    if value.contains("${KISKADEE_KEY}") {
        return Err("can't use KISKADEE_KEY, the key of your dashboard".to_owned());
    }
    fill_secrets(value, |_| Some(String::new())).map(|_| ())
}

pub fn fill_secrets(text: &str, secret: impl Fn(&str) -> Option<String>) -> Result<String, String> {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("${") {
        let (name, after) = after
            .split_once('}')
            .filter(|(name, _)| {
                name.starts_with(|c: char| c.is_ascii_uppercase())
                    && name
                        .bytes()
                        .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
            })
            .ok_or("needs a secret name in capitals, such as ${API_TOKEN}")?;
        filled.push_str(before);
        filled.push_str(&secret(name).ok_or_else(|| format!("needs the {name} secret"))?);
        rest = after;
    }
    filled.push_str(rest);
    Ok(filled)
}

fn domain(text: &str) -> Option<String> {
    let url = Url::parse(&format!("https://{text}/")).ok()?;
    let name = url.domain()?.to_owned();
    let odd = |letter: char| letter.is_whitespace() || matches!(letter, ':' | '@');
    let bare = !text.contains(odd) && url.as_str() == format!("https://{name}/");
    let parts = name.split('.').collect::<Vec<_>>();
    let valid = parts.len() >= 2 && !parts.contains(&"") && !(parts.len() > 2 && parts[0] == "www");
    (bare && valid).then_some(name)
}

fn timezone(name: &str) -> Result<TimeZone, String> {
    TimeZone::get(name).map_err(|_| format!("timezone: unknown name \"{name}\""))
}

pub fn duration(text: &str) -> Result<i64, String> {
    let parsed: Duration = humantime::parse_duration(text).map_err(|_| {
        format!("\"{text}\" is not a duration like \"30s\", \"5m\", \"1h\" or \"1d\"")
    })?;
    match i64::try_from(parsed.as_secs()) {
        Ok(seconds) if (1..=366 * 86400).contains(&seconds) => Ok(seconds),
        _ => Err(format!("\"{text}\" must be between 1s and 1 year")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TELEGRAM: &str = "[telegram]\nchat_id = 42\n";
    const SITE: &str = "[[site]]\nid = \"api\"\nurl = \"https://example.com\"\n";

    #[test]
    fn rejects_configs_that_would_fail_silently() {
        for (body, expected) in [
            (SITE.to_owned(), "add a [telegram], [email]"),
            (TELEGRAM.to_owned(), "at least one [[site]] or [[job]]"),
            (
                format!("{TELEGRAM}{SITE}expected = 200"),
                "unknown field `expected`",
            ),
            (
                format!("[discord]\nurl = \"https://discord.com\"\n{SITE}"),
                "unknown field `url`",
            ),
            (
                format!("{TELEGRAM}{SITE}{SITE}"),
                "id \"api\" is used twice",
            ),
            (
                format!("{TELEGRAM}{SITE}timeout = \"45s\""),
                "site \"api\": timeout",
            ),
            (
                format!("{TELEGRAM}{SITE}headers = {{ Authorization = \"Bearer ${{token}}\" }}"),
                "site \"api\": headers: \"Authorization\" needs a secret name",
            ),
            (
                format!("{TELEGRAM}{SITE}headers = {{ \"X Token\" = \"a\" }}"),
                "\"X Token\" is not a header name",
            ),
            (
                format!("{TELEGRAM}{SITE}headers = {{ X-Key = \"${{KISKADEE_KEY}}\" }}"),
                "can't use KISKADEE_KEY",
            ),
            (
                format!(
                    "{TELEGRAM}{SITE}headers = {{ Authorization = \"a\", authorization = \"b\" }}"
                ),
                "is listed twice",
            ),
            (
                format!("{TELEGRAM}[[site]]\nid = \"a\"\nurl = \"example.com\""),
                "site \"a\": url",
            ),
            (
                format!("{TELEGRAM}[[job]]\nid = \"b\""),
                "set either `every` or `cron`",
            ),
            (
                format!("{TELEGRAM}[[job]]\nid = \"b\"\nevery = \"soon\""),
                "job \"b\": every",
            ),
            (
                format!("{TELEGRAM}[[job]]\nid = \"b\"\ncron = \"0 25 * * *\""),
                "job \"b\": cron",
            ),
            (
                format!("timezone = \"Mars\"\n{TELEGRAM}{SITE}"),
                "unknown name \"Mars\"",
            ),
            (
                format!("domains = [\"https://example.com\"]\n{TELEGRAM}{SITE}"),
                "is not a domain like",
            ),
            (
                format!("domains = [\"example.com/page\"]\n{TELEGRAM}{SITE}"),
                "is not a domain like",
            ),
            (
                format!("{TELEGRAM}{SITE}public = true\n"),
                "needs a [status_page] section",
            ),
            (
                TELEGRAM.to_owned()
                    + &(0..41)
                        .map(|i| SITE.replace("api", &format!("s{i}")))
                        .collect::<String>(),
                "41 sites is over the limit of 40",
            ),
        ] {
            let error = Config::parse(&body).expect_err(expected).to_string();
            assert!(
                error.contains(expected),
                "{error}\nshould contain {expected}"
            );
        }
        Config::parse(&format!("{TELEGRAM}{SITE}")).unwrap();
    }
}
