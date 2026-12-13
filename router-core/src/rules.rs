//! Usage rules: "if a device uses more than X for Y seconds, block or limit it
//! for Z minutes". The engine is pure (time is passed in), so it is easy to test.

use crate::router::Device;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

/// What a rule measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// Live download speed, bytes per second.
    DownRate,
    /// Total data (down + up) reported by the router, bytes.
    TotalBytes,
}

/// What a rule does to a device that goes over its threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleAction {
    /// Put it on the router's block list.
    Block,
    /// Cap its speed.
    Limit {
        /// Speed cap in kilobits per second.
        kbps: u32,
    },
}

/// "If `metric` stays at or above `threshold` for `for_secs`, apply `action`
/// for `duration_mins`."
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    /// Unique within the rule list.
    pub id: u32,
    /// Shown in the UI and the activity log.
    pub name: String,
    /// Disabled rules are kept but never fire.
    pub enabled: bool,
    /// What is measured.
    pub metric: Metric,
    /// In the metric's unit: bytes per second or bytes.
    pub threshold: u64,
    /// How long the device must stay over the threshold before the rule fires.
    pub for_secs: u64,
    /// What happens when the rule fires.
    pub action: RuleAction,
    /// How long the block or limit lasts before it is lifted automatically.
    pub duration_mins: u64,
}

/// A change the caller should make on the router.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "kbps", rename_all = "snake_case")]
pub enum Command {
    /// Block the device.
    Block,
    /// Lift a block this engine applied.
    Unblock,
    /// Cap the device's speed, in kilobits per second.
    Limit(u32),
    /// Lift a speed cap this engine applied.
    Unlimit,
}

/// One [`Command`] for one device, with a reason for the activity log.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Decision {
    /// The device to change.
    pub mac: String,
    /// What to do.
    pub command: Command,
    /// Human-readable explanation.
    pub reason: String,
}

struct Penalty {
    until: Instant,
    action: RuleAction,
}

/// Evaluates [`Rule`]s against device usage over time and remembers the
/// blocks and limits it applied, so it can lift them when their time is up.
#[derive(Default)]
pub struct RuleEngine {
    /// The rules, in the order they are checked.
    pub rules: Vec<Rule>,
    /// MAC addresses that rules never touch (your own devices).
    pub whitelist: HashSet<String>,
    over_since: HashMap<(u32, String), Instant>,
    active: HashMap<String, Penalty>,
}

impl RuleEngine {
    /// A starter rule, disabled until the user turns it on.
    pub fn with_defaults() -> Self {
        Self {
            rules: vec![Rule {
                id: 1,
                name: "Heavy downloader".into(),
                enabled: false,
                metric: Metric::DownRate,
                threshold: 5 * 125_000, // 5 Mbps
                for_secs: 60,
                action: RuleAction::Block,
                duration_mins: 10,
            }],
            ..Self::default()
        }
    }

    /// Forget any rule state for a device, e.g. after the user blocks or
    /// unblocks it by hand.
    pub fn clear(&mut self, mac: &str) {
        self.active.remove(mac);
        self.over_since.retain(|(_, m), _| m != mac);
    }

    /// Blocks and limits the engine applied that are still in force, with the
    /// time left, so they can be saved across restarts.
    pub fn penalties(&self, now: Instant) -> Vec<(String, RuleAction, Duration)> {
        self.active
            .iter()
            .map(|(mac, p)| {
                (
                    mac.clone(),
                    p.action,
                    p.until.saturating_duration_since(now),
                )
            })
            .collect()
    }

    /// Bring back a saved penalty. One with no time left is lifted on the next
    /// `evaluate`, which is how blocks left over from a crash get cleaned up.
    pub fn restore_penalty(
        &mut self,
        mac: String,
        action: RuleAction,
        remaining: Duration,
        now: Instant,
    ) {
        self.active.insert(
            mac,
            Penalty {
                until: now + remaining,
                action,
            },
        );
    }

    /// Hand over every active penalty, e.g. to lift them all before quitting.
    pub fn take_penalties(&mut self) -> Vec<(String, RuleAction)> {
        self.active
            .drain()
            .map(|(mac, p)| (mac, p.action))
            .collect()
    }

    /// Decide what to do given the latest device list. Call on every poll.
    pub fn evaluate(&mut self, devices: &[Device], now: Instant) -> Vec<Decision> {
        let mut out = Vec::new();

        let expired: Vec<String> = self
            .active
            .iter()
            .filter(|(_, p)| now >= p.until)
            .map(|(mac, _)| mac.clone())
            .collect();
        for mac in expired {
            if let Some(p) = self.active.remove(&mac) {
                let command = match p.action {
                    RuleAction::Block => Command::Unblock,
                    RuleAction::Limit { .. } => Command::Unlimit,
                };
                out.push(Decision {
                    mac,
                    command,
                    reason: "penalty time is up".into(),
                });
            }
        }

        for rule in self.rules.iter().filter(|r| r.enabled) {
            for d in devices {
                let key = (rule.id, d.mac.clone());
                let exempt = self.whitelist.contains(&d.mac)
                    || self.active.contains_key(&d.mac)
                    || d.blocked;
                let value = match rule.metric {
                    Metric::DownRate => d.down_bytes_per_sec,
                    Metric::TotalBytes => d.down_total_bytes + d.up_total_bytes,
                };
                if exempt || value < rule.threshold {
                    self.over_since.remove(&key);
                    continue;
                }
                let since = *self.over_since.entry(key.clone()).or_insert(now);
                if now.duration_since(since).as_secs() < rule.for_secs {
                    continue;
                }
                self.over_since.remove(&key);
                self.active.insert(
                    d.mac.clone(),
                    Penalty {
                        until: now + Duration::from_secs(rule.duration_mins * 60),
                        action: rule.action,
                    },
                );
                let command = match rule.action {
                    RuleAction::Block => Command::Block,
                    RuleAction::Limit { kbps } => Command::Limit(kbps),
                };
                out.push(Decision {
                    mac: d.mac.clone(),
                    command,
                    reason: format!("rule \"{}\" for {} min", rule.name, rule.duration_mins),
                });
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::router::Link;

    fn dev(mac: &str, down: u64) -> Device {
        Device {
            mac: mac.into(),
            ip: None,
            name: mac.into(),
            link: Link::Unknown,
            online: true,
            reachable: None,
            down_bytes_per_sec: down,
            up_bytes_per_sec: 0,
            down_total_bytes: 0,
            up_total_bytes: 0,
            blocked: false,
            speed_limit_kbps: None,
        }
    }

    fn engine() -> RuleEngine {
        let mut e = RuleEngine::with_defaults();
        e.rules[0].enabled = true;
        e
    }

    #[test]
    fn fires_only_after_sustained_usage_then_expires() {
        let mut e = engine();
        let t0 = Instant::now();
        let heavy = [dev("aa", 1_000_000)];

        assert!(e.evaluate(&heavy, t0).is_empty());
        assert!(e.evaluate(&heavy, t0 + Duration::from_secs(30)).is_empty());

        let d = e.evaluate(&heavy, t0 + Duration::from_secs(61));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].command, Command::Block);

        let d = e.evaluate(&heavy, t0 + Duration::from_secs(61 + 600));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].command, Command::Unblock);
    }

    #[test]
    fn dropping_below_threshold_resets_timer() {
        let mut e = engine();
        let t0 = Instant::now();
        e.evaluate(&[dev("aa", 1_000_000)], t0);
        e.evaluate(&[dev("aa", 10)], t0 + Duration::from_secs(40));
        assert!(e
            .evaluate(&[dev("aa", 1_000_000)], t0 + Duration::from_secs(70))
            .is_empty());
    }

    #[test]
    fn restored_expired_penalty_is_lifted() {
        let mut e = engine();
        let now = Instant::now();
        e.restore_penalty("aa".into(), RuleAction::Block, Duration::ZERO, now);
        let d = e.evaluate(&[], now);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].command, Command::Unblock);
        assert!(e.penalties(now).is_empty());
    }

    #[test]
    fn whitelist_is_never_blocked() {
        let mut e = engine();
        e.whitelist.insert("aa".into());
        let t0 = Instant::now();
        e.evaluate(&[dev("aa", 1_000_000)], t0);
        assert!(e
            .evaluate(&[dev("aa", 1_000_000)], t0 + Duration::from_secs(120))
            .is_empty());
    }
}
