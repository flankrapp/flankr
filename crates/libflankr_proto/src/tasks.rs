//! The Active tasks order, shared by the app and the daemon
//! (docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md, 2.2 and
//! 2.3): a project's score is the newest of its signals, a waiting
//! question or a task counting a day fresher, and a score within three
//! days is active. `tasks.list`, on the harness protocol, gives the rows
//! [`TasksList`] carries, which `flankr tasks` prints.

use serde::{Deserialize, Serialize};

/// What a waiting question, a confirmation or a task adds to its signal's
/// time, in seconds: a day.
pub const PRIORITY_BOOST_SECS: f64 = 86_400.0;

/// How long a score stays active, in seconds: three days.
pub const PLAN_FRESH_SECS: f64 = 3.0 * 24.0 * 60.0 * 60.0;

/// What a signal is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[non_exhaustive]
pub enum SignalKind {
    /// An agent in the project working now.
    Working,
    /// An agent's last activity.
    LastActivity,
    /// A plan's `updated_at`.
    PlanUpdated,
    /// A waiting question or confirmation, at its asked time.
    Asked,
    /// A task or actionable policy decision, at its newest event.
    Task,
}

/// One thing that happened in a project, as the score reads it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub kind: SignalKind,
    /// Seconds since 1970.
    pub at: f64,
    /// Whether [`PRIORITY_BOOST_SECS`] is added.
    pub boosted: bool,
}

impl Signal {
    /// Its time with the boost, in seconds since 1970.
    pub fn score(&self) -> f64 {
        if self.boosted {
            self.at + PRIORITY_BOOST_SECS
        } else {
            self.at
        }
    }
}

/// The newest of `signals`, with the boost, and the index of the signal
/// that gave it (the first, when two give the same); `None` for none. A
/// signal whose time isn't a number is skipped.
pub fn score(signals: &[Signal]) -> Option<(f64, usize)> {
    signals
        .iter()
        .enumerate()
        .map(|(i, s)| (s.score(), i))
        .filter(|(score, _)| !score.is_nan())
        .fold(None, |best, (score, i)| match best {
            Some((b, _)) if b >= score => best,
            _ => Some((score, i)),
        })
}

/// Whether a score is on the active side of the line at `now`: no more
/// than [`PLAN_FRESH_SECS`] old.
pub fn active(score: f64, now: f64) -> bool {
    now - score <= PLAN_FRESH_SECS
}

/// `tasks.list`'s params.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TasksListParams {
    /// Also the projects that aren't active, and the folders where an
    /// agent runs with no plan (`listed: false`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

/// `tasks.list`'s result: the projects in the Active tasks order.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TasksList {
    /// When it was computed, RFC 3339.
    pub at: String,
    /// Newest score first; rows with no score last, by name.
    pub rows: Vec<TaskRow>,
}

/// One project, as `tasks.list` gives it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TaskRow {
    /// The root's folder name.
    pub project: String,
    pub root: String,
    /// The score, RFC 3339; `None` with no signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<String>,
    /// Within [`PLAN_FRESH_SECS`] of [`TasksList::at`].
    pub active: bool,
    /// False for a folder only `all` added.
    pub listed: bool,
    /// The signal that set the score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decided_by: Option<SignalRow>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub signals: Vec<SignalRow>,
    pub agents: u32,
    pub plans: u32,
    pub waiting: u32,
}

/// A signal, as `tasks.list` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalRow {
    pub kind: SignalKind,
    /// RFC 3339, before the boost.
    pub at: String,
    pub boosted: bool,
    /// What gave it: a pane id, or a plan's path relative to the root.
    pub from: String,
    /// For `LastActivity`, the agent's
    /// [`activity_source`](crate::common::AgentInfo::activity_source).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(kind: SignalKind, at: f64, boosted: bool) -> Signal {
        Signal { kind, at, boosted }
    }

    #[test]
    fn the_score_is_the_newest_signal_after_the_boost() {
        assert_eq!(score(&[]), None);
        let day = PRIORITY_BOOST_SECS;
        let signals = [
            signal(SignalKind::LastActivity, 10.0 * day, false),
            // Asked a day and a half earlier, boosted past it.
            signal(SignalKind::Asked, 8.5 * day, true),
            signal(SignalKind::PlanUpdated, 9.0 * day, false),
        ];
        assert_eq!(score(&signals), Some((10.0 * day, 0)));
        let signals = [
            signal(SignalKind::LastActivity, 10.0 * day, false),
            signal(SignalKind::Asked, 9.5 * day, true),
        ];
        assert_eq!(score(&signals), Some((10.5 * day, 1)));
        // A tie keeps the first.
        let signals = [
            signal(SignalKind::PlanUpdated, day, false),
            signal(SignalKind::Working, day, false),
        ];
        assert_eq!(score(&signals), Some((day, 0)));
        // A time that isn't a number is skipped.
        let signals = [
            signal(SignalKind::Task, f64::NAN, true),
            signal(SignalKind::PlanUpdated, day, false),
        ];
        assert_eq!(score(&signals), Some((day, 1)));
    }

    #[test]
    fn active_holds_at_exactly_three_days_and_not_a_second_after() {
        let now = 1_765_000_000.0;
        assert!(active(now, now));
        assert!(active(now - PLAN_FRESH_SECS, now));
        assert!(!active(now - PLAN_FRESH_SECS - 1.0, now));
        assert!(active(now + 60.0, now), "a clock a minute ahead");
    }

    #[test]
    fn tasks_list_round_trips_through_json() {
        let row = TaskRow {
            project: "flankr".into(),
            root: "/Users/me/src/flankr".into(),
            score: Some("2026-12-08T06:00:00Z".into()),
            active: true,
            listed: true,
            decided_by: Some(SignalRow {
                kind: SignalKind::LastActivity,
                at: "2026-12-08T06:00:00Z".into(),
                boosted: false,
                from: "w1-p2".into(),
                source: Some("message".into()),
            }),
            signals: vec![SignalRow {
                kind: SignalKind::Asked,
                at: "2026-12-06T06:00:00Z".into(),
                boosted: true,
                from: "docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md".into(),
                source: None,
            }],
            agents: 7,
            plans: 3,
            waiting: 1,
        };
        let bare = TaskRow {
            project: "old".into(),
            root: "/Users/me/src/old".into(),
            score: None,
            active: false,
            listed: false,
            decided_by: None,
            signals: Vec::new(),
            agents: 1,
            plans: 0,
            waiting: 0,
        };
        let list = TasksList {
            at: "2026-12-08T07:00:00Z".into(),
            rows: vec![row, bare],
        };
        let json = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<TasksList>(&json).unwrap(), list);
        let v = serde_json::to_value(&list).unwrap();
        assert_eq!(v["rows"][0]["decided_by"]["kind"], "last_activity");
        assert!(v["rows"][1].get("score").is_none(), "left off the wire");
        assert!(v["rows"][1].get("signals").is_none());
    }

    #[test]
    fn tasks_list_params_default_to_active_only() {
        let p: TasksListParams = serde_json::from_str("{}").unwrap();
        assert!(!p.all);
        assert_eq!(serde_json::to_string(&p).unwrap(), "{}");
        let p: TasksListParams = serde_json::from_str(r#"{"all":true}"#).unwrap();
        assert!(p.all);
    }
}
