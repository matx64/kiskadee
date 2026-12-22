#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outage {
    pub started_at: i64,
    pub ended_at: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Period {
    Up,
    Down,
    Unknown,
}

pub fn uptime(outages: &[Outage], watched_since: i64, from: i64, now: i64) -> Option<f64> {
    let from = from.max(watched_since);
    if now <= from {
        return None;
    }
    let down: i64 = outages
        .iter()
        .map(|outage| {
            let end = outage.ended_at.unwrap_or(now).min(now);
            (end - outage.started_at.max(from)).max(0)
        })
        .sum();
    Some((1.0 - down as f64 / (now - from) as f64).clamp(0.0, 1.0))
}

pub fn periods(
    outages: &[Outage],
    watched_since: i64,
    length: i64,
    count: i64,
    now: i64,
) -> Vec<Period> {
    (0..count)
        .map(|index| {
            let start = now - (count - index) * length;
            let end = start + length;
            let down = outages.iter().any(|outage| {
                outage.started_at < end && outage.ended_at.is_none_or(|at| at > start)
            });
            if down {
                Period::Down
            } else if end <= watched_since {
                Period::Unknown
            } else {
                Period::Up
            }
        })
        .collect()
}
