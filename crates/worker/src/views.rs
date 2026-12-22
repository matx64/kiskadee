use std::collections::HashMap;

use kiskadee_core::{
    config::{ChatId, Config, StatusPage},
    domain::{Domain, time_left, warning},
    history::{Period, periods, uptime},
    message::{clock, day, span},
};
use maud::{DOCTYPE, Html, html};

use crate::{
    channels::TestResult,
    overview::{DAY, Kind, Monitor, Overview, State},
    store::{IncidentRow, Pending},
};

const HALF_HOUR: i64 = 1800;
const REFRESH: u32 = 60;
const MUTES: [(&str, &str); 6] = [
    ("30m", "30 minutes"),
    ("2h", "2 hours"),
    ("8h", "8 hours"),
    ("1d", "1 day"),
    ("7d", "7 days"),
    ("30d", "30 days"),
];

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Monitors,
    Incidents,
    Alerts,
    None,
}

impl State {
    fn status(self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::Checking | Self::Late => "slow",
            Self::Down => "down",
            Self::Waiting => "paused",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Up => "Up",
            Self::Checking => "Checking",
            Self::Late => "Late",
            Self::Down => "Down",
            Self::Waiting => "Waiting",
        }
    }
}

fn document(title: &str, down: bool, refresh: bool, installable: bool, body: Html) -> Html {
    let icon = if down {
        "/favicon/favicon-down.svg"
    } else {
        "/favicon/favicon.svg"
    };
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                @if refresh { meta http-equiv="refresh" content=(REFRESH); }
                title { (title) }
                link rel="icon" href=(icon) type="image/svg+xml";
                link rel="apple-touch-icon" href="/favicon/apple-touch-icon.png";
                @if installable {
                    link rel="manifest" href="/favicon/site.webmanifest";
                    script src="/js/app.js" defer {}
                }
                meta name="theme-color" content="#FFCB05" media="(prefers-color-scheme: light)";
                meta name="theme-color" content="#211F18" media="(prefers-color-scheme: dark)";
                link rel="stylesheet" href="/css/fonts.css";
                link rel="stylesheet" href="/css/tokens.css";
                link rel="stylesheet" href="/css/kiskadee.css";
                link rel="stylesheet" href="/css/app.css";
            }
            body { (body) }
        }
    }
}

fn app(title: &str, tab: Tab, overview: &Overview, body: Html) -> Html {
    let down = !overview.down().is_empty();
    let link = |target: Tab, href: &str, label: &str| {
        html! { a href=(href) aria-current=[(tab == target).then_some("page")] { (label) } }
    };
    let page = html! {
        header.kk-header.app-header {
            a href="/" aria-label="Kiskadee, all monitors" {
                picture {
                    source media="(prefers-color-scheme: dark)" srcset="/logo/kiskadee-logo-dark.svg";
                    img src="/logo/kiskadee-logo-on-yellow.svg" alt="";
                }
            }
            nav.kk-nav aria-label="Main" {
                (link(Tab::Monitors, "/", "Monitors"))
                (link(Tab::Incidents, "/incidents", "Incidents"))
                (link(Tab::Alerts, "/alerts", "Alerts"))
            }
            form method="post" action="/logout" {
                button.kk-button data-kind="quiet" { "Sign out" }
            }
        }
        main.kk-page { (body) }
    };
    let refresh = matches!(tab, Tab::Monitors | Tab::Incidents);
    document(&format!("{title} | Kiskadee"), down, refresh, true, page)
}

fn status(state: State) -> Html {
    html! { span.kk-status data-status=(state.status()) { (state.label()) } }
}

fn bars(monitor: &Monitor, length: i64, count: i64, now: i64, label: &str) -> Html {
    let periods = periods(&monitor.outages, monitor.watched_since, length, count, now);
    html! {
        div.kk-bars role="img" aria-label=(label) {
            @for period in periods {
                @match period {
                    Period::Up => i {},
                    Period::Down => i data-status="down" {},
                    Period::Unknown => i data-status="paused" {},
                }
            }
        }
    }
}

fn uptime_text(monitor: &Monitor, length: i64, now: i64) -> String {
    match uptime(&monitor.outages, monitor.watched_since, now - length, now) {
        None => "No data".to_owned(),
        Some(share) if share >= 1.0 => "100%".to_owned(),
        Some(share) => format!("{:.2}%", (share * 10_000.0).floor() / 100.0),
    }
}

fn ago(at: Option<i64>, now: i64) -> String {
    at.map_or_else(
        || "Never".to_owned(),
        |at| format!("{} ago", span(now - at)),
    )
}

fn mute_form(monitor: Option<&Monitor>, any_muted: bool) -> Html {
    let target = html! {
        @if let Some(monitor) = monitor { input type="hidden" name="monitor" value=(monitor.id); }
    };
    let all = if monitor.is_none() { " all" } else { "" };
    html! {
        div.app-mute {
            form method="post" action="/mute" {
                (target)
                span.app-select {
                    select.kk-input name="for" aria-label="Mute for" {
                        @for (value, label) in MUTES { option value=(value) { (label) } }
                    }
                }
                button.kk-button data-kind="quiet" { "Mute" (all) }
            }
            @if any_muted {
                form method="post" action="/unmute" {
                    (target)
                    button.kk-button data-kind="quiet" { "Unmute" (all) }
                }
            }
        }
    }
}

fn incident_strip(overview: &Overview) -> Html {
    let down = overview.down();
    let detail = |monitor: &Monitor| {
        let reason = monitor.reason.as_deref().unwrap_or("not responding");
        let length = span(overview.now - monitor.since.unwrap_or(overview.now));
        format!("{} for {length}", capitalize(reason))
    };
    html! {
        @match down.as_slice() {
            [] => {},
            [monitor] => section.kk-incident {
                div {
                    h1 { (monitor.name) " is down" }
                    span { (detail(monitor)) }
                }
                span.kk-actions {
                    a.kk-button href=(format!("/monitors/{}", monitor.id)) { "View monitor" }
                }
            },
            _ => section.kk-incident {
                div {
                    h1 { (down.len()) " monitors are down" }
                    ul.app-incident-list {
                        @for monitor in down {
                            li {
                                a href=(format!("/monitors/{}", monitor.id)) { (monitor.name) }
                                ". " (detail(monitor))
                            }
                        }
                    }
                }
            },
        }
    }
}

fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn stalled(overview: &Overview, pending: &[Pending]) -> Html {
    let failed = pending.iter().filter(|alert| alert.attempts > 0).count();
    html! {
        @if overview.stopped() {
            p.kk-panel.app-notice role="alert" {
                span.kk-status data-status="down" { "Checks stopped" }
                " The last run was " (ago(overview.last_run, overview.now)) ". Look at the Worker logs in Cloudflare."
            }
        }
        @if failed > 0 {
            p.kk-panel.app-notice role="alert" {
                span.kk-status data-status="down" { "Alerts not delivered" }
                " " (failed) " waiting to be sent again. " a href="/alerts" { "See why" }
            }
        }
    }
}

fn domain_table(config: &Config, domains: &HashMap<String, Domain>, now: i64) -> Html {
    let expiry = |at: i64| {
        let left = capitalize(&time_left(at, now));
        let state = match warning(at, now) {
            Some(0) => "down",
            Some(_) => "slow",
            None => return html! { (left) },
        };
        html! { span.kk-status data-status=(state) { (left) } }
    };
    let mut rows: Vec<_> = config
        .domains
        .iter()
        .map(|name| (name, domains.get(name)))
        .collect();
    rows.sort_by_key(|(_, domain)| {
        domain
            .and_then(|domain| domain.expires_at)
            .unwrap_or(i64::MAX)
    });
    html! {
        section.app-stack {
            h2 { "Domains" }
            div.kk-table-wrap {
                table.kk-table.app-stacked {
                    thead {
                        tr {
                            th scope="col" { "Domain" }
                            th scope="col" { "Expiry date" }
                            th scope="col" { "Time left" }
                        }
                    }
                    tbody {
                        @for (name, domain) in rows {
                            tr {
                                th scope="row" { (name) }
                                @match domain.and_then(|domain| domain.expires_at) {
                                    Some(at) => {
                                        td { (day(at, &config.timezone)) }
                                        td.app-reason {
                                            (expiry(at))
                                            @if let Some(error) = domain.and_then(|domain| domain.error.as_deref()) {
                                                div.kk-error { (capitalize(error)) }
                                            }
                                        }
                                    },
                                    None => td.app-reason colspan="2" {
                                        @match domain.and_then(|domain| domain.error.as_deref()) {
                                            Some(error) => span.kk-error { (capitalize(error)) },
                                            None => span.kk-muted { "Not checked yet" },
                                        }
                                    },
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub fn monitors(
    config: &Config,
    overview: &Overview,
    pending: &[Pending],
    domains: &HashMap<String, Domain>,
) -> Html {
    let now = overview.now;
    let down = overview.down();
    let title = match down.as_slice() {
        [] => "Monitors".to_owned(),
        [monitor] => format!("{} is down", monitor.name),
        _ => format!("{} monitors are down", down.len()),
    };
    let body = html! {
        (stalled(overview, pending))
        (incident_strip(overview))
        @if down.is_empty() {
            div.app-title {
                h1 { "Monitors" }
                @if config.status_page.is_some() { a href="/status" { "Public status page" } }
            }
        }
        div.kk-table-wrap {
            table.kk-table {
                thead {
                    tr {
                        th scope="col" { "Monitor" }
                        th scope="col" { "Status" }
                        th.kk-wide scope="col" { "Last 24 hours" }
                        th.kk-num.kk-wide scope="col" { "Response" }
                        th.kk-num.kk-wide scope="col" { "30 days" }
                        th.kk-num.kk-wide scope="col" { "Last check" }
                    }
                }
                tbody {
                    @for monitor in &overview.monitors {
                        @let day = uptime_text(monitor, DAY, now);
                        tr {
                            th scope="row" {
                                a href=(format!("/monitors/{}", monitor.id)) { (monitor.name) }
                                div.kk-small.kk-muted.app-wrap { (subtitle(monitor)) }
                            }
                            td {
                                (status(monitor.state))
                                @if let Some(until) = monitor.muted_until {
                                    div.kk-small.kk-muted { "Muted, " (span(until - now)) " left" }
                                }
                            }
                            td.kk-wide.app-bars-cell {
                                (bars(monitor, HALF_HOUR, 48, now, &format!("Uptime in the last 24 hours: {day}")))
                            }
                            td.kk-num.kk-wide { (response(monitor)) }
                            td.kk-num.kk-wide { (uptime_text(monitor, 30 * DAY, now)) }
                            td.kk-num.kk-wide.kk-muted { (last_check(overview, monitor)) }
                        }
                    }
                }
            }
        }
        (mute_form(None, overview.monitors.iter().any(|monitor| monitor.muted_until.is_some())))
        @if !config.domains.is_empty() { (domain_table(config, domains, now)) }
    };
    app(&title, Tab::Monitors, overview, body)
}

fn subtitle(monitor: &Monitor) -> &str {
    match &monitor.kind {
        Kind::Site { url, .. } => url,
        Kind::Job { schedule, .. } => schedule,
    }
}

fn response(monitor: &Monitor) -> String {
    match &monitor.kind {
        Kind::Site {
            response: Some(milliseconds),
            ..
        } if *milliseconds >= 1000 => {
            format!("{},{:03} ms", milliseconds / 1000, milliseconds % 1000)
        }
        Kind::Site {
            response: Some(milliseconds),
            ..
        } => format!("{milliseconds} ms"),
        Kind::Site { .. } => "None".to_owned(),
        Kind::Job { .. } if monitor.state == State::Up => "On time".to_owned(),
        Kind::Job { .. } => String::new(),
    }
}

fn last_check(overview: &Overview, monitor: &Monitor) -> String {
    let at = match &monitor.kind {
        Kind::Site { .. } => overview.last_run,
        Kind::Job { last_ok_at, .. } => *last_ok_at,
    };
    ago(at, overview.now)
}

pub fn monitor(
    config: &Config,
    overview: &Overview,
    monitor: &Monitor,
    incidents: &[IncidentRow],
    ping_url: &str,
) -> Html {
    let now = overview.now;
    let fact = |label: &str, value: String| {
        html! { div { dt { (label) } dd { (value) } } }
    };
    let body = html! {
        div.app-stack {
            div.app-title {
                h1 { (monitor.name) }
                (status(monitor.state))
            }
            @match &monitor.kind {
                Kind::Site { url, .. } => a.kk-muted href=(url) rel="noreferrer" { (url) },
                Kind::Job { schedule, .. } => span.kk-muted { (schedule) },
            }
            @if let Some(reason) = &monitor.reason {
                p.kk-panel.app-notice { (capitalize(reason)) " since " (clock(monitor.failing_since, &config.timezone)) }
            }
        }
        dl.app-facts {
            @match &monitor.kind {
                Kind::Site { .. } => {
                    (fact("Response", response(monitor)))
                    (fact("Last check", ago(overview.last_run, now)))
                },
                Kind::Job { last_ok_at, due, .. } => {
                    (fact("Last success", ago(*last_ok_at, now)))
                    (fact("Next expected", due.map_or_else(|| "Unknown".to_owned(), |at| clock(at, &config.timezone))))
                },
            }
        }
        (history("Last 24 hours", monitor, HALF_HOUR, 48, now))
        (history("Last 30 days", monitor, DAY, 30, now))
        @if let Kind::Job { .. } = &monitor.kind {
            section.kk-panel.app-stack {
                h2 { "Report from this job" }
                span { "Call this URL when the job finishes. Add " code { "/start" } " or " code { "/fail" } " to report a start or a failure. Anyone with the URL can report for this job." }
                pre.app-code { "curl -fsS -m 10 --retry 3 " (ping_url) }
            }
        }
        section.app-stack {
            h2 { "Mute" }
            p.kk-muted {
                @match monitor.muted_until {
                    Some(until) => { "Muted until " (clock(until, &config.timezone)) "." },
                    None => "Checks continue and alerts wait. If it's still down when the mute ends, you get the alert then.",
                }
            }
            (mute_form(Some(monitor), monitor.muted_until.is_some()))
        }
        section.app-stack {
            h2 { "Incidents" }
            (incident_table(config, overview, incidents, false))
        }
    };
    app(&monitor.name, Tab::None, overview, body)
}

fn history(label: &str, monitor: &Monitor, length: i64, count: i64, now: i64) -> Html {
    let up = uptime_text(monitor, length * count, now);
    html! {
        section.app-stack {
            div.app-bar-label { h2 { (label) } span.kk-muted { (if up == "No data" { up.clone() } else { format!("{up} up") }) } }
            (bars(monitor, length, count, now, &format!("Uptime, {}: {up}", label.to_lowercase())))
        }
    }
}

fn incident_table(
    config: &Config,
    overview: &Overview,
    incidents: &[IncidentRow],
    named: bool,
) -> Html {
    if incidents.is_empty() {
        return html! { p.kk-muted { "No incidents yet." } };
    }
    html! {
        div.kk-table-wrap {
            table.kk-table.app-stacked {
                thead {
                    tr {
                        @if named { th scope="col" { "Monitor" } }
                        th scope="col" { "Started" }
                        th scope="col" { "Length" }
                        th scope="col" { "Reason" }
                    }
                }
                tbody {
                    @for incident in incidents {
                        tr {
                            @if named { th scope="row" { (monitor_link(overview, &incident.monitor_id)) } }
                            td { (clock(incident.started_at, &config.timezone)) }
                            td {
                                @match incident.ended_at {
                                    Some(ended_at) => (span(ended_at - incident.started_at)),
                                    None => span.kk-status data-status="down" { "Down for " (span(overview.now - incident.started_at)) },
                                }
                            }
                            td.app-reason { (capitalize(&incident.reason)) }
                        }
                    }
                }
            }
        }
    }
}

fn monitor_link(overview: &Overview, id: &str) -> Html {
    match overview.monitors.iter().find(|monitor| monitor.id == id) {
        Some(monitor) => html! { a href=(format!("/monitors/{id}")) { (monitor.name) } },
        None => html! { (id) " " span.kk-muted { "(removed)" } },
    }
}

pub fn incidents(config: &Config, overview: &Overview, incidents: &[IncidentRow]) -> Html {
    let body = html! {
        h1 { "Incidents" }
        (incident_table(config, overview, incidents, true))
    };
    app("Incidents", Tab::Incidents, overview, body)
}

pub fn alerts(
    config: &Config,
    overview: &Overview,
    pending: &[Pending],
    results: &[TestResult],
) -> Html {
    let result = |name: &str| results.iter().find(|result| result.channel.name() == name);
    let row = |id: &str, name: &str, target: String| {
        html! {
            tr {
                th scope="row" { (name) }
                td.app-reason {
                    (target)
                    @match result(id) {
                        None => {},
                        Some(TestResult { error: None, .. }) => div { span.kk-status data-status="up" { "Test alert sent" } },
                        Some(TestResult { error: Some(error), .. }) => div.kk-error role="alert" { "Test alert failed: " (error) },
                    }
                }
            }
        }
    };
    let body = html! {
        h1 { "Alerts" }
        div.kk-table-wrap {
            table.kk-table {
                thead { tr { th scope="col" { "Channel" } th scope="col" { "Sends to" } } }
                tbody {
                    @if let Some(telegram) = &config.telegram {
                        (row("telegram", "Telegram", match &telegram.chat_id {
                            ChatId::Id(id) => format!("Chat {id}"),
                            ChatId::Channel(name) => name.clone(),
                        }))
                    }
                    @if let Some(email) = &config.email {
                        (row("email", "Email", email.to.join(", ")))
                    }
                    @if config.discord.is_some() { (row("discord", "Discord", "The address in DISCORD_WEBHOOK_URL".to_owned())) }
                    @if config.slack.is_some() { (row("slack", "Slack", "The address in SLACK_WEBHOOK_URL".to_owned())) }
                    @if config.webhook.is_some() { (row("webhook", "Webhook", "The address in WEBHOOK_URL".to_owned())) }
                }
            }
        }
        form method="post" action="/alerts/test" { button.kk-button { "Send test alert" } }
        section.app-stack {
            h2 { "Not delivered yet" }
            @if pending.is_empty() {
                p.kk-muted { "Every alert was delivered." }
            } @else {
                div.kk-table-wrap {
                    table.kk-table.app-stacked {
                        thead {
                            tr {
                                th scope="col" { "Alert" }
                                th scope="col" { "Channel" }
                                th scope="col" { "Created" }
                                th scope="col" { "Last error" }
                            }
                        }
                        tbody {
                            @for alert in pending {
                                tr {
                                    th scope="row" { (alert.subject.trim_start_matches(|first: char| !first.is_ascii() && !first.is_alphanumeric()).trim_start()) }
                                    td { (capitalize(&alert.channel)) }
                                    td { (clock(alert.created_at, &config.timezone)) }
                                    td.app-reason { (alert.error.as_deref().unwrap_or("Not tried yet")) }
                                }
                            }
                        }
                    }
                }
                p.kk-muted { "Kiskadee tries again at least every 10 minutes and gives up after 24 hours." }
            }
        }
    };
    app("Alerts", Tab::Alerts, overview, body)
}

pub fn status_page(page: &StatusPage, config: &Config, overview: &Overview) -> Html {
    let now = overview.now;
    let shown: Vec<_> = overview
        .monitors
        .iter()
        .filter(|monitor| monitor.public)
        .collect();
    let down: Vec<_> = shown
        .iter()
        .filter(|monitor| monitor.state == State::Down)
        .collect();
    let body = html! {
        header.kk-header { span.app-header-title { (page.title) } }
        main.kk-page.app-narrow {
            @if overview.stopped() {
                div {
                    h1 { "Checks stopped" }
                    p { "The page shows the last known state of each service." }
                }
            } @else if overview.last_run.is_none() {
                h1 { "Waiting for the first check" }
            } @else if down.is_empty() {
                h1 {
                    @if shown.iter().all(|monitor| monitor.state == State::Up) { "Everything is up" }
                    @else { "Nothing is down" }
                }
            } @else {
                section.kk-incident {
                    div {
                        h1 {
                            @match down.as_slice() {
                                [monitor] => { (monitor.name) " is down" },
                                _ => { (down.len()) " services are down" },
                            }
                        }
                        ul.app-incident-list {
                            @for monitor in &down {
                                li {
                                    @if down.len() > 1 { (monitor.name) ". " }
                                    "Down since " (clock(monitor.since.unwrap_or(now), &config.timezone))
                                }
                            }
                        }
                    }
                }
            }
            div {
                @for monitor in &shown {
                    @let up = uptime_text(monitor, 30 * DAY, now);
                    section.app-service {
                        div.app-bar-label { h2 { (monitor.name) } (status(monitor.state)) }
                        (bars(monitor, DAY, 30, now, &format!("Uptime in the last 30 days: {up}")))
                        div.app-bar-label.kk-small.kk-muted { span { "30 days ago" } span { @if up == "No data" { (up) } @else { (up) " uptime" } } span { "Today" } }
                    }
                }
            }
        }
        footer.app-footer.kk-small.kk-muted {
            @if overview.last_run.is_some() { "Last check " (ago(overview.last_run, now)) ". " }
            @if let Some(zone) = config.timezone.iana_name() { "Times are in " (zone) ". " }
            "Monitored by "
            a href="https://github.com/matx64/kiskadee" { "Kiskadee" } "."
        }
    };
    document(&page.title, !down.is_empty(), true, false, body)
}

pub fn login(failed: bool) -> Html {
    let body = html! {
        main.kk-page {
            div.app-sign-in {
                form method="post" action="/login" {
                    picture {
                        source media="(prefers-color-scheme: dark)" srcset="/logo/kiskadee-logo-dark.svg";
                        img src="/logo/kiskadee-logo.svg" alt="Kiskadee";
                    }
                    h1 { "Sign in" }
                    div.kk-field {
                        label for="key" { "Access key" }
                        input.kk-input #key name="key" type="password" autocomplete="current-password" required autofocus
                            aria-invalid=[failed.then_some("true")] aria-describedby="key-help";
                        @if failed { span.kk-error role="alert" { "That key is wrong." } }
                        span.kk-small.kk-muted #key-help { "The value of the KISKADEE_KEY secret." }
                    }
                    button.kk-button { "Sign in" }
                }
            }
        }
    };
    document("Sign in | Kiskadee", false, false, true, body)
}

pub fn missing_key() -> Html {
    let body = html! {
        main.kk-page {
            h1 { "Set the access key" }
            p { "Add a KISKADEE_KEY secret of at least 32 characters, then reload this page." }
            pre.app-code { "openssl rand -hex 32 | tee /dev/tty | npx wrangler secret put KISKADEE_KEY" }
        }
    };
    document("Setup | Kiskadee", false, false, false, body)
}

pub fn not_found(overview: &Overview) -> Html {
    let body = html! {
        h1 { "Page not found" }
        p { a href="/" { "Go to monitors" } }
    };
    app("Page not found", Tab::None, overview, body)
}
