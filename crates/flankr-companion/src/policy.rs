//! The plan policy plugin's params and notifications, typed
//! (docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md, 2.2 and 2.6, with
//! the 22:31 EST amendment's task calls). They travel as `plugin.call`'s
//! params and result and `plugin.notify`'s params; these types read and
//! write that JSON. Every field is defaulted when absent, so a daemon that
//! sends fewer still reads.

use libflankr_proto::common::{AgentInfo, ChildInfo, Turn};
use libflankr_proto::companion::PluginNotify;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The plugin's package name.
pub const NS: &str = "dev.flankr.plugins.policy";

/// Its `plugin.call` methods.
pub mod methods {
    pub const STATE: &str = "state";
    pub const PAUSE: &str = "pause";
    pub const STOP: &str = "stop";
    pub const PLANS: &str = "plans";
    pub const BUILD: &str = "build";
    pub const TASK_ENABLE: &str = "task_enable";
    pub const TASK_DISABLE: &str = "task_disable";
    pub const TASK_REMOVE: &str = "task_remove";
    pub const WORKTREE_CREATE: &str = "worktree_create";
    pub const OVERVIEW: &str = "overview";
}

/// Its `plugin.notify` methods.
pub mod notices {
    pub const DECISION: &str = "decision";
    pub const APPROVAL: &str = "approval";
    pub const STATE: &str = "state";
    pub const OVERVIEW: &str = "overview";
}

/// The principal id its confirmations are requested by: a card whose
/// `requested_by` is this reads **Plan policy**.
pub const PRINCIPAL_ID: &str = "plugin:policy";

/// One numbered step of a plan.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyStep {
    #[serde(default)]
    pub n: u32,
    #[serde(default)]
    pub title: String,
}

/// A plan's row: `plans`, `build`, `task_*` and the `approval` notice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPlan {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub base: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub status_allows: bool,
    /// Build was chosen: the plan has an active task.
    #[serde(default)]
    pub armed: bool,
    #[serde(default)]
    pub approved: bool,
    #[serde(default)]
    pub approved_at: Option<String>,
    #[serde(default)]
    pub approved_by: Option<String>,
    #[serde(default)]
    pub changed_since_approval: bool,
    #[serde(default)]
    pub autocontinue: bool,
    #[serde(default)]
    pub started_at: Option<String>,
    #[serde(default)]
    pub pane_id: Option<String>,
    #[serde(default)]
    pub steps: Vec<PolicyStep>,
    #[serde(default)]
    pub continues_used: u32,
    /// A choice question from the agent holds the task.
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub question: Option<String>,
}

/// One decision: the `decision` notice, and a session's last.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyDecision {
    #[serde(default)]
    pub pane_id: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub plan_title: Option<String>,
    #[serde(default)]
    pub step: Option<u32>,
    /// `continue`, `stop` or `ask`.
    #[serde(default)]
    pub decision: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub rule: String,
    /// The Finished card's serial (`Serial::to_u64`).
    #[serde(default)]
    pub summary_serial: u64,
    /// For a `continue`: the confirmation it waits on.
    #[serde(default)]
    pub confirm_id: Option<u64>,
    #[serde(default)]
    pub worktree: Option<String>,
    #[serde(default)]
    pub at: String,
}

impl PolicyDecision {
    /// The Finished card's policy line (2.7 item 2) without the
    /// confirmation's state: "continue, step 4", "stop: <reason>".
    pub fn line(&self) -> String {
        match (self.decision.as_str(), self.step) {
            ("continue", Some(n)) => format!("continue, step {n}"),
            ("continue", None) => "continue".to_string(),
            (word, _) if self.reason.is_empty() => word.to_string(),
            (word, _) => format!("{word}: {}", self.reason),
        }
    }
}

/// One pane the policy has seen a card from.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicySession {
    #[serde(default)]
    pub pane_id: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub project: String,
    #[serde(default)]
    pub plan: Option<String>,
    #[serde(default)]
    pub last_decision: Option<PolicyDecision>,
    #[serde(default)]
    pub blocked: bool,
    #[serde(default)]
    pub question: Option<String>,
}

/// `state`'s result and the `state` notice.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyState {
    #[serde(default)]
    pub paused: bool,
    #[serde(default)]
    pub sessions: Vec<PolicySession>,
}

/// `plans`' result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPlans {
    #[serde(default)]
    pub plans: Vec<PolicyPlan>,
}

/// `worktree_create`'s result.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyWorktree {
    #[serde(default)]
    pub worktree_path: String,
    #[serde(default)]
    pub branch: String,
}

/// A pane's worktree, as `overview` gives it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyWorktreeRef {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub branch: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
}

/// One pane linked to a plan in `overview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyAgentLink {
    #[serde(default)]
    pub pane_id: String,
    /// How it was linked: `pinned`, `reply_path`, `summary_title`,
    /// `worktree_branch`, `gemini`, or a word a newer daemon adds.
    #[serde(default)]
    pub linked_by: String,
    #[serde(default)]
    pub worktree: Option<PolicyWorktreeRef>,
    #[serde(default)]
    pub last_decision: Option<PolicyDecision>,
}

/// One plan's group in `overview`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyPlanGroup {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    #[serde(default)]
    pub armed: bool,
    #[serde(default)]
    pub approved: bool,
    /// Build was chosen on it: an active task.
    #[serde(default)]
    pub task: bool,
    #[serde(default)]
    pub autocontinue: bool,
    #[serde(default)]
    pub steps_total: Option<u32>,
    #[serde(default)]
    pub current_step: Option<u32>,
    #[serde(default)]
    pub agents: Vec<PolicyAgentLink>,
    /// The project the plan lives in (the policy plugin 0.1.3; the plan's
    /// 2026-11-13 01:52 EST amendment). Added in 0.8.15.
    #[serde(default)]
    pub project: Option<PolicyProject>,
    /// Its open questions no amendment answered (plan 20261113_02).
    /// Added in 0.8.15.
    #[serde(default)]
    pub open_questions: Option<u32>,
    /// When the plan last changed, RFC 3339: its newest amendment's time,
    /// else its date (docs/design/20261116_02_ACTIVE_TASKS_CARDS_AND_PROJECT_HISTORY_PLAN.md,
    /// 2.3 item 1). `None` from an older daemon, and read as oldest.
    #[serde(default)]
    pub updated_at: Option<String>,
    /// Its first unanswered open questions, in order, at most 12
    /// (docs/design/20261206_03_ACTIVE_SPECS_AND_SUBAGENTS_PLAN.md, 3.2 A;
    /// the policy plugin 0.1.6). Empty from an older daemon, and when it
    /// has none. Added in 0.8.20.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<PlanQuestion>,
}

/// One unanswered open question of a plan, as the overview's plan row
/// carries it (plan 20261206_03, 3.2 A). Added in 0.8.20.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanQuestion {
    /// Its number in the plan's Open questions section.
    #[serde(default)]
    pub n: u32,
    /// The bold words it opens with, when it has them.
    #[serde(default)]
    pub lead: Option<String>,
    /// Its text without the lead, on one line, at most 240 characters.
    #[serde(default)]
    pub text: String,
    /// Whether it carries a recommendation.
    #[serde(default)]
    pub recommended: bool,
}

impl PolicyPlanGroup {
    /// [`Self::updated_at`] in seconds since 1970; `None` when absent or
    /// unreadable, which the selection reads as oldest.
    pub fn updated_secs(&self) -> Option<f64> {
        self.updated_at
            .as_deref()
            .and_then(crate::cross::rfc3339_secs)
    }

    /// The base of its status: "Superseded" of "Superseded (by x.md)".
    pub fn status_base(&self) -> &str {
        status_base(self.status.as_deref().unwrap_or(""))
    }
}

/// A plan's project in `overview`: its root and its folder's name. Added
/// in 0.8.15.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyProject {
    #[serde(default)]
    pub root: String,
    #[serde(default)]
    pub name: String,
}

/// A project's group for the Active tasks view (plan 20261112_03, the
/// 2026-11-13 01:52 EST amendment): its plans, each joined to its agents.
/// `project` is `None` for **Not on a plan**, whose one group has no
/// plan. Added in 0.8.15.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectGroup {
    pub project: Option<PolicyProject>,
    pub plans: Vec<PlanGroup>,
}

impl ProjectGroup {
    /// The key a view keeps it by: the project's root, or empty for
    /// **Not on a plan**.
    pub fn key(&self) -> &str {
        self.project.as_ref().map_or("", |p| p.root.as_str())
    }

    /// How long since anything of it moved: the least `idle_ms` of its
    /// plans' agents; `None` with no agent.
    pub fn idle_ms(&self) -> Option<u64> {
        self.plans
            .iter()
            .flat_map(|g| g.agents.iter())
            .filter_map(|(a, _)| a.idle_ms)
            .min()
    }

    /// The project's main agent (docs/design/20261114_01_ACTIVE_TASKS_OVERVIEW_PLAN.md,
    /// 2.5 item 3): of its plans' agents and every agent of `agents`
    /// whose directory lies in its root, shells left out, the one with
    /// the newest `last_activity`, else (from an older daemon) the least
    /// `idle_ms`. `None` for **Not on a plan** and for a project with no
    /// agent. Added in 0.8.16.
    pub fn main_agent<'a>(&'a self, agents: &'a [AgentInfo]) -> Option<&'a AgentInfo> {
        let root = self.project.as_ref().map(|p| p.root.as_str())?;
        let mut found: Vec<&AgentInfo> = Vec::new();
        let linked = self
            .plans
            .iter()
            .flat_map(|g| g.agents.iter().map(|(a, _)| a));
        let here = agents
            .iter()
            .filter(|a| !root.is_empty() && in_project(a, root));
        for a in linked.chain(here) {
            if a.agent != "shell" && !found.iter().any(|f| f.pane_id == a.pane_id) {
                found.push(a);
            }
        }
        found.into_iter().min_by(
            |a, b| match (last_activity_secs(a), last_activity_secs(b)) {
                (Some(x), Some(y)) => y.total_cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => match (a.idle_ms, b.idle_ms) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                },
            },
        )
    }
}

/// When `a` last produced, in seconds since 1970: its `last_activity`
/// (plan 20261114_01, 2.2 item 4), `None` when absent or unreadable.
/// Added in 0.8.16.
pub fn last_activity_secs(a: &AgentInfo) -> Option<f64> {
    a.last_activity
        .as_deref()
        .and_then(crate::cross::rfc3339_secs)
}

/// Whether `a`'s directory is `root` or lies under it (a worktree inside
/// the repository counts). Added in 0.8.16.
pub fn in_project(a: &AgentInfo, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    a.cwd.as_deref().is_some_and(|cwd| {
        cwd == root
            || cwd
                .strip_prefix(root)
                .is_some_and(|rest| rest.starts_with('/'))
    })
}

/// `overview`'s result and notice (plan 20261112_03, 2.2 item 1).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicyOverview {
    #[serde(default)]
    pub plans: Vec<PolicyPlanGroup>,
    #[serde(default)]
    pub unlinked: Vec<String>,
    #[serde(default)]
    pub paused: bool,
}

/// A plan group joined to the agents the phone lists; `plan` is `None`
/// for **Not on a plan**.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlanGroup {
    pub plan: Option<PolicyPlanGroup>,
    /// Each linked pane's agent and its link (none under **Not on a
    /// plan**).
    pub agents: Vec<(AgentInfo, Option<PolicyAgentLink>)>,
}

impl PolicyOverview {
    /// The groups for `agents` (`agents.list`): each plan's linked panes
    /// that the phone lists, in the daemon's order, and last **Not on a
    /// plan**: `unlinked` and every agent pane the daemon did not
    /// mention, shells left out.
    pub fn join(&self, agents: &[AgentInfo]) -> Vec<PlanGroup> {
        let mut named = std::collections::HashSet::new();
        let mut out: Vec<PlanGroup> = Vec::new();
        for plan in &self.plans {
            let mut linked = Vec::new();
            for link in &plan.agents {
                if let Some(a) = agents.iter().find(|a| a.pane_id == link.pane_id) {
                    named.insert(a.pane_id.clone());
                    linked.push((a.clone(), Some(link.clone())));
                }
            }
            out.push(PlanGroup {
                plan: Some(plan.clone()),
                agents: linked,
            });
        }
        let rest: Vec<(AgentInfo, Option<PolicyAgentLink>)> = agents
            .iter()
            .filter(|a| a.agent != "shell" && !named.contains(&a.pane_id))
            .map(|a| (a.clone(), None))
            .collect();
        out.push(PlanGroup {
            plan: None,
            agents: rest,
        });
        out
    }

    /// [`Self::join`] grouped by project (plan 20261112_03, the
    /// 2026-11-13 01:52 EST amendment, items 1 and 2): one group per
    /// project, in `order` (the projects' roots, as a view keeps them)
    /// and then the rest by most recent activity (least `idle_ms`)
    /// first, those with no agent after by name; within a project, plans
    /// with agents first by their activity, then the rest newest path
    /// first; **Not on a plan** last. A plan with no project goes under
    /// one with an empty root. Added in 0.8.15.
    pub fn by_project(&self, agents: &[AgentInfo], order: &[String]) -> Vec<ProjectGroup> {
        let mut groups = self.join(agents);
        let rest = groups.pop().filter(|g| g.plan.is_none());
        let idle = |g: &PlanGroup| g.agents.iter().filter_map(|(a, _)| a.idle_ms).min();
        let mut projects: Vec<ProjectGroup> = Vec::new();
        for g in groups {
            let project = g
                .plan
                .as_ref()
                .and_then(|p| p.project.clone())
                .unwrap_or_default();
            match projects
                .iter_mut()
                .find(|p| p.project.as_ref() == Some(&project))
            {
                Some(p) => p.plans.push(g),
                None => projects.push(ProjectGroup {
                    project: Some(project),
                    plans: vec![g],
                }),
            }
        }
        for p in &mut projects {
            p.plans.sort_by(|a, b| {
                let (ia, ib) = (idle(a), idle(b));
                match (ia, ib) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => {
                        let path = |g: &PlanGroup| g.plan.as_ref().map(|p| p.path.clone());
                        path(b).cmp(&path(a))
                    }
                }
            });
        }
        projects.sort_by(|a, b| {
            let pos = |g: &ProjectGroup| order.iter().position(|k| k == g.key());
            match (pos(a), pos(b)) {
                (Some(x), Some(y)) => x.cmp(&y),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => match (a.idle_ms(), b.idle_ms()) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => {
                        let name = |g: &ProjectGroup| g.project.as_ref().map(|p| p.name.clone());
                        name(a).cmp(&name(b))
                    }
                },
            }
        });
        if let Some(rest) = rest {
            projects.push(ProjectGroup {
                project: None,
                plans: vec![rest],
            });
        }
        projects
    }
}

// The Active tasks cards' selection and placement rules
// (docs/design/20261116_02_ACTIVE_TASKS_CARDS_AND_PROJECT_HISTORY_PLAN.md,
// 2.2 to 2.4): pure, so the app's cards and its tests read the same rules.

/// The most plans kept for one project (2.3 item 2).
pub const PLANS_PER_PROJECT: usize = 5;

/// How long a kept plan stays shown with no change, no task and not In
/// implementation (2.3 item 3): three days, in seconds. The shared
/// constant (docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md,
/// 2.2 item 2), its path here unchanged.
pub use libflankr_proto::tasks::PLAN_FRESH_SECS;

/// The status bases whose plans are never kept (2.3 item 2).
pub const HISTORY_EXCLUDED: [&str; 2] = ["Superseded", "Consolidated"];

/// The base of `status`: what comes before a trailing " (by …)",
/// trimmed, as the daemon's planning reader splits it.
pub fn status_base(status: &str) -> &str {
    match status.find(" (by ") {
        Some(at) if status.ends_with(')') => status[..at].trim(),
        _ => status.trim(),
    }
}

/// Where the selection puts one plan of the overview (2.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanPlacement {
    /// Kept and shown as a card.
    Shown,
    /// Kept among its project's latest, but older than
    /// [`PLAN_FRESH_SECS`], not In implementation and with no task.
    Stale,
    /// Past its project's [`PLANS_PER_PROJECT`] latest.
    BeyondLimit,
    /// Its status base is one of [`HISTORY_EXCLUDED`].
    Excluded,
}

/// Where each of `plans` goes at `now` (seconds since 1970), in their
/// order (2.3 items 2 and 3, as the 2026-12-06 20:50 EST amendment
/// replaces them). Per project root (a plan with no project under the
/// empty root), the excluded statuses out:
///
/// 1. every plan In implementation or with its `task` flag on is shown,
///    however many and however old;
/// 2. the places left of [`PLANS_PER_PROJECT`] go to the other plans,
///    newest [`PolicyPlanGroup::updated_at`] first (a missing one sorts
///    oldest), ties by path descending; each is
///    [`PlanPlacement::Stale`] when its update is more than
///    [`PLAN_FRESH_SECS`] before `now`, and shown otherwise, a plan with
///    no `updated_at` (an older daemon) among the shown;
/// 3. the rest are [`PlanPlacement::BeyondLimit`].
pub fn place_plans(plans: &[PolicyPlanGroup], now: f64) -> Vec<PlanPlacement> {
    fn root(p: &PolicyPlanGroup) -> &str {
        p.project.as_ref().map_or("", |p| p.root.as_str())
    }
    fn always(p: &PolicyPlanGroup) -> bool {
        p.task || p.status_base() == "In implementation"
    }
    let mut out = vec![PlanPlacement::Excluded; plans.len()];
    let mut roots: Vec<&str> = Vec::new();
    for p in plans {
        if !roots.contains(&root(p)) {
            roots.push(root(p));
        }
    }
    for r in roots {
        let kept: Vec<usize> = (0..plans.len())
            .filter(|&i| {
                root(&plans[i]) == r && !HISTORY_EXCLUDED.contains(&plans[i].status_base())
            })
            .collect();
        let mut first = 0;
        let mut others: Vec<usize> = Vec::new();
        for &i in &kept {
            if always(&plans[i]) {
                out[i] = PlanPlacement::Shown;
                first += 1;
            } else {
                others.push(i);
            }
        }
        others.sort_by(|&a, &b| {
            let (pa, pb) = (&plans[a], &plans[b]);
            let by_time = match (pa.updated_secs(), pb.updated_secs()) {
                (Some(x), Some(y)) => y.total_cmp(&x),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, Some(_)) => std::cmp::Ordering::Greater,
                (None, None) => std::cmp::Ordering::Equal,
            };
            by_time.then_with(|| pb.path.cmp(&pa.path))
        });
        let places = PLANS_PER_PROJECT.saturating_sub(first);
        for (n, &i) in others.iter().enumerate() {
            out[i] = if n >= places {
                PlanPlacement::BeyondLimit
            } else {
                match plans[i].updated_secs() {
                    Some(t) if now - t > PLAN_FRESH_SECS => PlanPlacement::Stale,
                    _ => PlanPlacement::Shown,
                }
            };
        }
    }
    out
}

/// The plans of `plans` [`place_plans`] shows, in their order.
pub fn shown_plans(plans: &[PolicyPlanGroup], now: f64) -> Vec<&PolicyPlanGroup> {
    plans
        .iter()
        .zip(place_plans(plans, now))
        .filter(|(_, at)| *at == PlanPlacement::Shown)
        .map(|(p, _)| p)
        .collect()
}

/// How a plan card shows one policy decision (2.2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyShown {
    /// It can still cause an action here: a waiting `continue`'s
    /// Approve/Deny, the newest `ask`'s Continue.
    Actionable,
    /// The newest decision is a `stop`: a compact outcome, no control.
    Outcome,
    /// Resolved or stale: not shown.
    Hidden,
}

/// How `d` shows (2.2 items 1 and 2). `newest` is whether it is its
/// pane's newest decision; `confirm_open` whether its confirmation is
/// still unresolved. A `continue` is actionable only while its
/// confirmation waits; an `ask` while it is the newest; a `stop` shows as
/// the outcome while it is the newest; anything else is hidden.
pub fn policy_shown(d: &PolicyDecision, newest: bool, confirm_open: bool) -> PolicyShown {
    match d.decision.as_str() {
        "continue" if d.confirm_id.is_some() && confirm_open => PolicyShown::Actionable,
        "ask" if newest => PolicyShown::Actionable,
        "stop" if newest => PolicyShown::Outcome,
        _ => PolicyShown::Hidden,
    }
}

/// What the app knows of one card, for its project's class and the
/// card's place (2.4). The app fills it from its confirmations, its
/// agents' questions and their activity.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CardActivity {
    /// The plan's `task` flag.
    pub task: bool,
    /// An owner question or confirmation waits on it.
    pub owner_input: bool,
    /// An allocated session of it is working or recently active.
    pub session_active: bool,
    /// A policy decision of it is [`PolicyShown::Actionable`].
    pub policy_actionable: bool,
    /// It has an allocated session ([`has_allocated_session`]).
    pub allocated: bool,
}

impl CardActivity {
    /// Whether the card is active (2.4 item 1).
    pub fn active(&self) -> bool {
        self.task || self.owner_input || self.session_active || self.policy_actionable
    }
}

/// Whether a project is active: one of its shown cards is (2.4 item 1).
pub fn project_active(cards: &[CardActivity]) -> bool {
    cards.iter().any(CardActivity::active)
}

/// Where a card goes in its project (2.4 item 4).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardPlace {
    /// Active: always shown, never behind the disclosure.
    Active,
    /// Inactive, with an allocated session: behind the project's one
    /// inactive-task disclosure.
    Disclosed,
    /// Inactive, with no allocated session: shown in compact form.
    Compact,
}

/// `c`'s place (2.4 item 4).
pub fn card_place(c: &CardActivity) -> CardPlace {
    if c.active() {
        CardPlace::Active
    } else if c.allocated {
        CardPlace::Disclosed
    } else {
        CardPlace::Compact
    }
}

/// Whether `g` has an allocated session (2.3 item 5): a pane linked to
/// its plan that the phone lists, or, for a card with no link (a session
/// placed under the project), an agent whose directory lies under `root`.
/// Shells are not sessions.
pub fn has_allocated_session(g: &PlanGroup, root: &str) -> bool {
    g.agents.iter().any(|(a, link)| {
        a.agent != "shell" && (link.is_some() || (!root.is_empty() && in_project(a, root)))
    })
}

/// The projects in drawing order and where the dotted divider goes
/// (2.4 items 1, 2 and 5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectOrder {
    /// Indices into the projects given: the active ones in their order,
    /// then the inactive ones in theirs, then **Not on a plan**.
    pub order: Vec<usize>,
    /// The position in `order` the divider is drawn before: the first
    /// inactive project, when an active one precedes it.
    pub divider: Option<usize>,
}

/// [`ProjectOrder`] of `projects` (in their current activity order),
/// `active[i]` saying whether project `i` is active. **Not on a plan**
/// (no project) goes last and counts as neither class.
pub fn order_projects(projects: &[ProjectGroup], active: &[bool]) -> ProjectOrder {
    let is_active = |i: usize| active.get(i).copied().unwrap_or(false);
    let named: Vec<usize> = (0..projects.len())
        .filter(|&i| projects[i].project.is_some())
        .collect();
    let mut order: Vec<usize> = named.iter().copied().filter(|&i| is_active(i)).collect();
    let first_inactive = order.len();
    order.extend(named.iter().copied().filter(|&i| !is_active(i)));
    let divider = (first_inactive > 0 && order.len() > first_inactive).then_some(first_inactive);
    order.extend((0..projects.len()).filter(|&i| projects[i].project.is_none()));
    ProjectOrder { order, divider }
}

// Specs in progress, their subagents and their change prompts
// (docs/design/20261206_03_ACTIVE_SPECS_AND_SUBAGENTS_PLAN.md, 3.1 to
// 3.4): pure, so the app's card sections and its tests read the same
// rules. Added in 0.8.20.

/// Seconds within which a plan's newest amendment makes it in progress
/// (3.1 item 3).
pub const SPEC_RECENT_SECS: f64 = 24.0 * 60.0 * 60.0;

/// Whether a shown plan card is a spec in progress (3.1): `placement` is
/// [`PlanPlacement::Shown`], its status base is Draft or In
/// implementation, and it has a linked agent (by any `linked_by`), its
/// `task` flag on, or an `updated_at` within [`SPEC_RECENT_SECS`] of `now`
/// (seconds since 1970; a missing one does not count).
pub fn spec_in_progress(p: &PolicyPlanGroup, placement: PlanPlacement, now: f64) -> bool {
    placement == PlanPlacement::Shown
        && matches!(p.status_base(), "Draft" | "In implementation")
        && (!p.agents.is_empty()
            || p.task
            || p.updated_secs()
                .is_some_and(|t| now - t <= SPEC_RECENT_SECS))
}

/// How long after it last wrote a subagent that is not working still
/// shows among the live rows (3.3 item 2): ten minutes, in seconds.
pub const SUBAGENT_RECENT_SECS: u64 = 600;

/// The most finished subagent rows listed when their fold is open (3.3
/// item 3).
const SUBAGENT_FINISHED_MAX: usize = 8;

/// Whether subagent `c` is still producing (3.3 item 1): the daemon's
/// `working`; from an older daemon, which sends no `last_activity`, not
/// `finished`.
fn child_works(c: &ChildInfo) -> bool {
    c.working || (c.last_activity.is_none() && !c.finished)
}

/// One row of a spec card's **Subagents** section (3.3 item 4).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubagentRow {
    /// The parent's pane.
    pub pane_id: String,
    pub child_id: String,
    pub short: String,
    /// From its `turn`: the line of `Working` or `Stopped`, `asks: ` and
    /// the question of `Asking`; with no `turn`, its `description`.
    pub doing: String,
    /// For a live row `now − started`, for a finished one
    /// `last_activity − started`, `0` when negative; `None` when `started`
    /// is 0, or a finished row has no `last_activity`.
    pub elapsed_secs: Option<u64>,
    pub working: bool,
}

/// A spec card's subagents, sorted (3.3 items 1 to 3).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SubagentRows {
    /// The working rows, newest `started` first, then the recent ones,
    /// newest `last_activity` first.
    pub live: Vec<SubagentRow>,
    /// The finished rows, newest `last_activity` first, at most 8.
    pub finished: Vec<SubagentRow>,
    /// How many are finished in all.
    pub finished_total: usize,
}

/// The rows of `g`'s linked agents' children at `now` (seconds since
/// 1970, the app's clock), deduplicated by child id, the first parent
/// kept (3.3).
pub fn subagent_rows(g: &PlanGroup, now: f64) -> SubagentRows {
    enum Class {
        Working,
        Recent,
        Finished,
    }
    let mut seen: Vec<&str> = Vec::new();
    let mut working: Vec<(SubagentRow, u64)> = Vec::new();
    let mut recent: Vec<(SubagentRow, Option<f64>)> = Vec::new();
    let mut finished: Vec<(SubagentRow, Option<f64>)> = Vec::new();
    for (a, _) in &g.agents {
        for c in &a.children {
            if seen.contains(&c.id.as_str()) {
                continue;
            }
            seen.push(&c.id);
            let last = c
                .last_activity
                .as_deref()
                .and_then(crate::cross::rfc3339_secs);
            let class = if child_works(c) {
                Class::Working
            } else if match last {
                Some(t) => now - t <= SUBAGENT_RECENT_SECS as f64,
                None => !c.finished,
            } {
                Class::Recent
            } else {
                Class::Finished
            };
            let end = match class {
                Class::Finished => last,
                _ => Some(now),
            };
            let elapsed_secs = match (c.started, end) {
                (0, _) | (_, None) => None,
                (s, Some(e)) => Some((e - s as f64).max(0.0) as u64),
            };
            let doing = match &c.turn {
                Some(Turn::Working { line }) | Some(Turn::Stopped { line }) => line.clone(),
                Some(Turn::Asking { question }) => format!("asks: {question}"),
                None => c.description.clone(),
            };
            let row = SubagentRow {
                pane_id: a.pane_id.clone(),
                child_id: c.id.clone(),
                short: c.short.clone(),
                doing,
                elapsed_secs,
                working: matches!(class, Class::Working),
            };
            match class {
                Class::Working => working.push((row, c.started)),
                Class::Recent => recent.push((row, last)),
                Class::Finished => finished.push((row, last)),
            }
        }
    }
    let newest = |a: &Option<f64>, b: &Option<f64>| match (a, b) {
        (Some(x), Some(y)) => y.total_cmp(x),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    };
    working.sort_by(|a, b| b.1.cmp(&a.1));
    recent.sort_by(|a, b| newest(&a.1, &b.1));
    finished.sort_by(|a, b| newest(&a.1, &b.1));
    let finished_total = finished.len();
    SubagentRows {
        live: working
            .into_iter()
            .map(|(r, _)| r)
            .chain(recent.into_iter().map(|(r, _)| r))
            .collect(),
        finished: finished
            .into_iter()
            .take(SUBAGENT_FINISHED_MAX)
            .map(|(r, _)| r)
            .collect(),
        finished_total,
    }
}

/// The agent a change prompt goes to (3.4 item 4, the plan's agent): of
/// `g`'s linked agents, shells left out, one linked by `goal`, else by
/// `pinned`, else any, each the newest `last_activity` first; with none
/// linked, `project`'s main agent ([`ProjectGroup::main_agent`]).
pub fn spec_prompt_recipient<'a>(
    g: &'a PlanGroup,
    project: &'a ProjectGroup,
    agents: &'a [AgentInfo],
) -> Option<&'a AgentInfo> {
    let tier = |link: &PolicyAgentLink| match link.linked_by.as_str() {
        "goal" => 0,
        "pinned" => 1,
        _ => 2,
    };
    let linked = g
        .agents
        .iter()
        .filter(|(a, _)| a.agent != "shell")
        .filter_map(|(a, link)| link.as_ref().map(|l| (a, tier(l))))
        .min_by(|(a, ta), (b, tb)| {
            ta.cmp(tb)
                .then_with(|| match (last_activity_secs(a), last_activity_secs(b)) {
                    (Some(x), Some(y)) => y.total_cmp(&x),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                })
        });
    match linked {
        Some((a, _)) => Some(a),
        None => project.main_agent(agents),
    }
}

/// One change prompt the planning plugin's `prompts.list` offers on a
/// plan (3.4, "The daemon's calls").
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecPrompt {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub label: String,
    /// `plan` or `question`; another word from a newer daemon.
    #[serde(default)]
    pub scope: String,
    /// Whether it takes the owner's note before it is rendered.
    #[serde(default)]
    pub note: bool,
}

impl SpecPrompt {
    /// The prompts of a `prompts.list` result, in order; entries with no
    /// `id` or `label`, or not readable, are left out.
    pub fn of(result: &Value) -> Vec<SpecPrompt> {
        result
            .get("prompts")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|v| serde_json::from_value::<SpecPrompt>(v.clone()).ok())
                    .filter(|p| !p.id.is_empty() && !p.label.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }
}

/// A `plugin.notify` of the plan policy plugin, read.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum PolicyNotice {
    Decision(PolicyDecision),
    Approval(PolicyPlan),
    State(PolicyState),
    /// Plan 20261112_03's `overview`.
    Overview(PolicyOverview),
}

impl PolicyNotice {
    /// `note` read, when it is this plugin's and one of its notices.
    pub fn of(note: &PluginNotify) -> Option<PolicyNotice> {
        if note.ns != NS {
            return None;
        }
        let params = note.params.clone();
        match note.method.as_str() {
            notices::DECISION => serde_json::from_value(params)
                .ok()
                .map(PolicyNotice::Decision),
            notices::APPROVAL => serde_json::from_value(params)
                .ok()
                .map(PolicyNotice::Approval),
            notices::STATE => serde_json::from_value(params).ok().map(PolicyNotice::State),
            notices::OVERVIEW => serde_json::from_value(params)
                .ok()
                .map(PolicyNotice::Overview),
            _ => None,
        }
    }
}

/// The longest message Build sends: the daemon's arbitrary-command limit.
pub const BUILD_MESSAGE_MAX: usize = 256;

/// What Build's message ends with (plan 20261112_03, the 2026-11-13
/// 00:09 EST amendment, item 1): the agent sets the plan's status first.
pub const BUILD_STATUS_CLAUSE: &str = ", setting its status to In implementation first";

/// Build's message since the 2026-11-13 00:09 EST amendment of plan
/// 20261112_03 (in place of [`build_message`], kept as it was): "approve and build the
/// <date> plan, <title>, setting its status to In implementation first",
/// the date the front matter's without its dashes, the title with every
/// character the daemon's arbitrary-command filter refuses made a space,
/// a `,` or `:` kept only where a space follows, and runs of spaces
/// folded; a title that would make it longer than [`BUILD_MESSAGE_MAX`]
/// is cut at a word boundary, and the status clause always stays. `None`
/// when the date is not `YYYY-MM-DD` or the title has no words left.
pub fn build_request(date: &str, title: &str) -> Option<String> {
    let digits: String = date.chars().filter(|c| *c != '-').collect();
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) || date.len() != 10 {
        return None;
    }
    let cleaned = filter_clean(title);
    let head = format!("approve and build the {digits} plan, ");
    let room = BUILD_MESSAGE_MAX - head.len() - BUILD_STATUS_CLAUSE.len();
    let mut title = String::new();
    for word in cleaned.split_whitespace() {
        let next = if title.is_empty() {
            word.len()
        } else {
            title.len() + 1 + word.len()
        };
        if next > room {
            break;
        }
        if !title.is_empty() {
            title.push(' ');
        }
        title.push_str(word);
    }
    let title = title.trim_end_matches(|c: char| !c.is_ascii_alphanumeric());
    if !title.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(format!("{head}{title}{BUILD_STATUS_CLAUSE}"))
}

/// `text` as the daemon's filter takes it unchanged: ASCII letters,
/// digits and spaces; an apostrophe between letters; `. , ? :` only after
/// a letter or digit and before a space. Anything else is a space.
fn filter_clean(text: &str) -> String {
    let mut chars: Vec<char> = text
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '\'' | '.' | ',' | '?' | ':') {
                c
            } else {
                ' '
            }
        })
        .collect();
    loop {
        let mut changed = false;
        for i in 0..chars.len() {
            let c = chars[i];
            if c.is_ascii_alphanumeric() || c == ' ' {
                continue;
            }
            let prev = i.checked_sub(1).map(|p| chars[p]);
            let next = chars.get(i + 1).copied();
            let ok = if c == '\'' {
                prev.is_some_and(|p| p.is_ascii_alphabetic())
                    && next.is_some_and(|n| n.is_ascii_alphabetic())
            } else {
                prev.is_some_and(|p| p.is_ascii_alphanumeric()) && next.is_none_or(|n| n == ' ')
            };
            if !ok {
                chars[i] = ' ';
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    chars.into_iter().collect()
}

/// Build's message as the 22:21 EST amendment of plan 20261112_03 had
/// it; the app now sends [`build_request`]'s: "approve
/// and build the <date> plan, <title>", the date the front matter's
/// without its dashes, the title with every character the daemon's
/// arbitrary-command filter refuses made a space, a `,` or `:` kept only
/// where a space follows, and runs of spaces folded. `None` when the date
/// is not `YYYY-MM-DD` or the title has no words left.
pub fn build_message(date: &str, title: &str) -> Option<String> {
    let digits: String = date.chars().filter(|c| *c != '-').collect();
    if digits.len() != 8 || !digits.bytes().all(|b| b.is_ascii_digit()) || date.len() != 10 {
        return None;
    }
    let chars: Vec<char> = title.chars().collect();
    let mut cleaned = String::with_capacity(title.len());
    for (i, &c) in chars.iter().enumerate() {
        let next_space = chars.get(i + 1).is_none_or(|n| *n == ' ');
        let keep = c.is_ascii_alphanumeric()
            || c == ' '
            || matches!(c, '.' | '\'' | '?')
            || (matches!(c, ',' | ':') && next_space);
        cleaned.push(if keep { c } else { ' ' });
    }
    let title = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title.trim_end_matches([',', ':']).trim();
    if !title.chars().any(|c| c.is_ascii_alphanumeric()) {
        return None;
    }
    Some(format!("approve and build the {digits} plan, {title}"))
}

/// The params of a call on one plan: `{ path }`, with `pane_id` for
/// `build` and `worktree_create`.
pub fn plan_params(path: &str, pane_id: Option<&str>) -> Value {
    match pane_id {
        Some(p) => serde_json::json!({ "path": path, "pane_id": p }),
        None => serde_json::json!({ "path": path }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The JSON of the plan's 2.2, as the daemon sends it.
    fn decision_json() -> Value {
        json!({
            "pane_id": "w1:p1", "agent": "claude", "project": "flankr",
            "plan": "docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md",
            "plan_title": "Plan policy agent", "step": 4, "decision": "continue",
            "reason": "Step 3 is done.", "rule": "judgement", "summary_serial": 42,
            "confirm_id": 7, "worktree": null, "at": "2026-11-12T22:00:00-05:00"
        })
    }

    fn plan_json() -> Value {
        json!({
            "path": "docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md",
            "base": "20261112_02_PLAN_POLICY_AGENT_PLAN", "title": "Plan policy agent",
            "status": "In implementation", "status_allows": true, "armed": true,
            "approved": true, "approved_at": "2026-11-12T22:00:00-05:00",
            "approved_by": "paired:phone", "changed_since_approval": false,
            "autocontinue": true, "started_at": "2026-11-12T22:01:00-05:00",
            "pane_id": "w1:p1", "steps": [{"n": 1, "title": "Daemon: the plugin skeleton"}],
            "continues_used": 1, "blocked": false, "question": null
        })
    }

    #[test]
    fn round_trips() {
        let d: PolicyDecision = serde_json::from_value(decision_json()).unwrap();
        assert_eq!(d.step, Some(4));
        assert_eq!(d.confirm_id, Some(7));
        assert_eq!(serde_json::to_value(&d).unwrap(), decision_json());
        assert_eq!(d.line(), "continue, step 4");
        let p: PolicyPlan = serde_json::from_value(plan_json()).unwrap();
        assert!(p.armed && p.autocontinue);
        assert_eq!(p.steps[0].title, "Daemon: the plugin skeleton");
        assert_eq!(serde_json::to_value(&p).unwrap(), plan_json());
        let state = json!({
            "paused": false,
            "sessions": [{"pane_id": "w1:p1", "agent": "claude", "project": "flankr",
                "plan": null, "last_decision": decision_json(), "blocked": true,
                "question": "Which way?"}]
        });
        let s: PolicyState = serde_json::from_value(state.clone()).unwrap();
        assert!(s.sessions[0].blocked);
        assert_eq!(serde_json::to_value(&s).unwrap(), state);
        // Fewer fields still read.
        let short: PolicyDecision =
            serde_json::from_value(json!({"decision": "stop", "reason": "Tests fail."})).unwrap();
        assert_eq!(short.line(), "stop: Tests fail.");
        let plans: PolicyPlans = serde_json::from_value(json!({"plans": [plan_json()]})).unwrap();
        assert_eq!(plans.plans.len(), 1);
    }

    fn agent(pane: &str, kind: &str) -> AgentInfo {
        serde_json::from_value(json!({
            "pane_id": pane, "agent": kind, "status": "idle", "focused": false
        }))
        .unwrap()
    }

    /// Plan 20261114_01, 2.5 item 3: the project's main agent is its
    /// newest by `last_activity`, from its plans or its folder; none for
    /// Not on a plan or with no agent.
    #[test]
    fn a_projects_main_agent_is_its_newest() {
        let at = |pane: &str, cwd: &str, last: Option<&str>, idle: Option<u64>| {
            let mut a = agent(pane, "claude");
            a.cwd = Some(cwd.to_string());
            a.last_activity = last.map(str::to_string);
            a.idle_ms = idle;
            a
        };
        let project = Some(PolicyProject {
            root: "/r/flankr".into(),
            name: "flankr".into(),
        });
        let on_plan = at("p1", "/r/flankr", Some("2026-11-14T20:00:00Z"), Some(1));
        let in_tree = at(
            "p2",
            "/r/flankr/.claude/worktrees/w7",
            Some("2026-11-14T20:05:00Z"),
            Some(900),
        );
        let elsewhere = at("p3", "/r/flankr-other", Some("2026-11-14T21:00:00Z"), None);
        let mut shell = at("p4", "/r/flankr", Some("2026-11-14T22:00:00Z"), None);
        shell.agent = "shell".into();
        let g = ProjectGroup {
            project: project.clone(),
            plans: vec![PlanGroup {
                plan: Some(PolicyPlanGroup::default()),
                agents: vec![(on_plan.clone(), None)],
            }],
        };
        let all = vec![on_plan.clone(), in_tree.clone(), elsewhere, shell];
        assert_eq!(g.main_agent(&all).map(|a| a.pane_id.as_str()), Some("p2"));
        assert_eq!(g.main_agent(&[]).map(|a| a.pane_id.as_str()), Some("p1"));
        // From an older daemon, by idle_ms.
        let old: Vec<AgentInfo> = all
            .iter()
            .cloned()
            .map(|mut a| {
                a.last_activity = None;
                a
            })
            .collect();
        let g_old = ProjectGroup {
            project: project.clone(),
            plans: vec![PlanGroup {
                plan: Some(PolicyPlanGroup::default()),
                agents: vec![(old[0].clone(), None)],
            }],
        };
        assert_eq!(
            g_old.main_agent(&old).map(|a| a.pane_id.as_str()),
            Some("p1")
        );
        let none = ProjectGroup {
            project,
            plans: Vec::new(),
        };
        assert_eq!(none.main_agent(&[]), None);
        let rest = ProjectGroup {
            project: None,
            plans: Vec::new(),
        };
        assert_eq!(rest.main_agent(&all), None);
        assert!(in_project(&in_tree, "/r/flankr/"));
        assert!(!in_project(&all[2], "/r/flankr"));
    }

    #[test]
    fn the_overview_and_its_join() {
        let body = json!({
            "plans": [{
                "path": "docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md",
                "title": "Plan policy agent", "status": "In implementation",
                "armed": true, "approved": true, "task": true, "autocontinue": false,
                "steps_total": 9, "current_step": 3,
                "agents": [
                    {"pane_id": "p12", "linked_by": "reply_path",
                     "worktree": {"path": "/r/.claude/worktrees/policy", "branch": "plan/20261112_02", "label": "policy"},
                     "last_decision": decision_json()},
                    {"pane_id": "p13", "linked_by": "a_new_way"}
                ]
            }],
            "unlinked": ["p7"],
            "paused": false,
            "something_new": 1
        });
        let o: PolicyOverview = serde_json::from_value(body).unwrap();
        assert_eq!(o.plans[0].current_step, Some(3));
        assert_eq!(o.plans[0].agents[1].worktree, None);
        assert_eq!(o.plans[0].agents[1].last_decision, None);
        assert_eq!(o.plans[0].agents[1].linked_by, "a_new_way");
        let back: PolicyOverview =
            serde_json::from_value(serde_json::to_value(&o).unwrap()).unwrap();
        assert_eq!(back, o);
        let groups = o.join(&[
            agent("p12", "claude"),
            agent("p7", "codex"),
            agent("p8", "claude"),
            agent("p9", "shell"),
        ]);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].agents.len(), 1, "p13 is not listed by the phone");
        assert_eq!(groups[0].agents[0].0.pane_id, "p12");
        assert!(groups[1].plan.is_none());
        let rest: Vec<&str> = groups[1]
            .agents
            .iter()
            .map(|(a, _)| a.pane_id.as_str())
            .collect();
        assert_eq!(
            rest,
            ["p7", "p8"],
            "unknown to the daemon, under Not on a plan; no shell"
        );
        let note = PluginNotify {
            ns: NS.into(),
            method: "overview".into(),
            params: json!({"paused": true}),
        };
        assert!(matches!(PolicyNotice::of(&note), Some(PolicyNotice::Overview(o)) if o.paused));
    }

    #[test]
    fn the_overview_by_project() {
        let plan = |path: &str, root: &str, agents: &[&str]| {
            json!({
                "path": path, "status": "Draft",
                "project": {"root": root, "name": root.rsplit('/').next().unwrap()},
                "open_questions": 2,
                "agents": agents.iter().map(|p| json!({"pane_id": p, "linked_by": "pinned"})).collect::<Vec<_>>(),
            })
        };
        let o: PolicyOverview = serde_json::from_value(json!({
            "plans": [
                plan("docs/design/20261113_01_A_PLAN.md", "/r/alpha", &[]),
                plan("docs/design/20261112_01_B_PLAN.md", "/r/alpha", &["p1"]),
                plan("docs/design/20261111_01_C_PLAN.md", "/r/beta", &["p2"]),
                plan("docs/design/20261110_01_D_PLAN.md", "/r/gamma", &[]),
            ],
            "unlinked": ["p3"],
        }))
        .unwrap();
        assert_eq!(o.plans[0].open_questions, Some(2));
        let idle = |pane: &str, ms: u64| {
            let mut a = agent(pane, "claude");
            a.idle_ms = Some(ms);
            a
        };
        let agents = [idle("p1", 60_000), idle("p2", 1_000), idle("p3", 5)];
        let groups = o.by_project(&agents, &[]);
        let keys: Vec<&str> = groups.iter().map(ProjectGroup::key).collect();
        // beta moved last; gamma has no agent; Not on a plan last.
        assert_eq!(keys, ["/r/beta", "/r/alpha", "/r/gamma", ""]);
        let alpha: Vec<&str> = groups[1]
            .plans
            .iter()
            .map(|g| g.plan.as_ref().unwrap().path.as_str())
            .collect();
        assert_eq!(
            alpha,
            [
                "docs/design/20261112_01_B_PLAN.md",
                "docs/design/20261113_01_A_PLAN.md"
            ],
            "the plan with an agent first"
        );
        assert_eq!(groups[3].plans[0].agents[0].0.pane_id, "p3");
        // A kept order holds while the activity changes.
        let kept = o.by_project(&agents, &["/r/alpha".into(), "/r/beta".into()]);
        let keys: Vec<&str> = kept.iter().map(ProjectGroup::key).collect();
        assert_eq!(keys, ["/r/alpha", "/r/beta", "/r/gamma", ""]);
    }

    // The Active tasks cards plan's selection fixtures (plan 20261116_02,
    // 2.2 to 2.4).

    /// Noon UTC, 2026-12-06: the fixtures' `now`.
    const NOW: &str = "2026-12-06T12:00:00Z";

    fn now() -> f64 {
        crate::cross::rfc3339_secs(NOW).unwrap()
    }

    /// A plan of `root`, at `updated` (RFC 3339, or none), in `status`.
    fn history(path: &str, root: &str, status: &str, updated: Option<&str>) -> PolicyPlanGroup {
        PolicyPlanGroup {
            path: path.into(),
            status: Some(status.into()),
            project: (!root.is_empty()).then(|| PolicyProject {
                root: root.into(),
                name: root.rsplit('/').next().unwrap().into(),
            }),
            updated_at: updated.map(str::to_string),
            ..Default::default()
        }
    }

    /// `n` days (and `s` seconds) before [`NOW`], RFC 3339.
    fn ago(days: i64, s: i64) -> String {
        let t = now() as i64 - days * 86_400 - s;
        let (d, rest) = (t.div_euclid(86_400), t.rem_euclid(86_400));
        // Days since 1970 to a date (civil from days).
        let z = d + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        format!(
            "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
            rest / 3600,
            rest / 60 % 60,
            rest % 60
        )
    }

    fn placements(plans: &[PolicyPlanGroup]) -> Vec<(&str, PlanPlacement)> {
        plans
            .iter()
            .map(|p| p.path.as_str())
            .zip(place_plans(plans, now()))
            .collect()
    }

    #[test]
    fn the_fixture_clock() {
        assert_eq!(ago(0, 0), NOW);
        assert_eq!(ago(3, 0), "2026-12-03T12:00:00Z");
        assert_eq!(ago(3, 1), "2026-12-03T11:59:59Z");
        assert_eq!(ago(37, 0), "2026-10-30T12:00:00Z");
    }

    /// 2.3 item 1: `updated_at` is additive; an older daemon's row reads
    /// with none.
    #[test]
    fn updated_at_is_optional_on_the_wire() {
        let old: PolicyPlanGroup =
            serde_json::from_value(json!({"path": "docs/design/a.md", "status": "Draft"})).unwrap();
        assert_eq!(old.updated_at, None);
        assert_eq!(old.updated_secs(), None);
        let new: PolicyPlanGroup = serde_json::from_value(json!({
            "path": "docs/design/a.md", "status": "Draft",
            "updated_at": "2026-12-06T20:43:00-05:00"
        }))
        .unwrap();
        assert_eq!(
            new.updated_secs(),
            crate::cross::rfc3339_secs("2026-12-07T01:43:00Z")
        );
        let back: PolicyPlanGroup =
            serde_json::from_value(serde_json::to_value(&new).unwrap()).unwrap();
        assert_eq!(back, new);
        let bad = PolicyPlanGroup {
            updated_at: Some("last Tuesday".into()),
            ..Default::default()
        };
        assert_eq!(bad.updated_secs(), None, "unreadable reads as missing");
    }

    #[test]
    fn status_bases() {
        assert_eq!(status_base("Superseded (by x_PLAN.md)"), "Superseded");
        assert_eq!(
            status_base("Consolidated (by [y](docs/design/y.md))"),
            "Consolidated"
        );
        assert_eq!(status_base(" In implementation "), "In implementation");
        assert_eq!(status_base("Draft (by hand"), "Draft (by hand");
        assert_eq!(PolicyPlanGroup::default().status_base(), "");
    }

    /// 2.3 item 2: at most five per project, each project counted on its
    /// own; a plan with no project counts under the empty root.
    #[test]
    fn five_plans_per_project_each() {
        let t = ago(0, 60);
        let mut plans: Vec<PolicyPlanGroup> = (1..=7)
            .map(|n| history(&format!("a{n}"), "/r/alpha", "Draft", Some(&t)))
            .collect();
        plans.push(history("b1", "/r/beta", "Draft", Some(&t)));
        plans.push(history("b2", "/r/beta", "Draft", Some(&t)));
        plans.extend((1..=6).map(|n| history(&format!("n{n}"), "", "Draft", Some(&t))));
        let at = placements(&plans);
        let shown = |prefix: char| {
            at.iter()
                .filter(|(p, a)| p.starts_with(prefix) && *a == PlanPlacement::Shown)
                .count()
        };
        assert_eq!(shown('a'), 5);
        assert_eq!(shown('b'), 2);
        assert_eq!(shown('n'), 5);
        // Equal times: the paths descending are kept.
        assert_eq!(at[0], ("a1", PlanPlacement::BeyondLimit));
        assert_eq!(at[1], ("a2", PlanPlacement::BeyondLimit));
        assert_eq!(at[6], ("a7", PlanPlacement::Shown));
        assert_eq!(at[9], ("n1", PlanPlacement::BeyondLimit));
    }

    /// 2.3 item 2: Superseded and Consolidated plans are out before the
    /// five are counted; other closed statuses count.
    #[test]
    fn superseded_and_consolidated_are_excluded_first() {
        let new = ago(0, 10);
        let older = ago(1, 0);
        let mut plans = vec![
            history("s1", "/r/a", "Superseded (by d5.md)", Some(&new)),
            history("s2", "/r/a", "Superseded", Some(&new)),
            history("c1", "/r/a", "Consolidated (by d5.md)", Some(&new)),
        ];
        plans.extend((1..=4).map(|n| history(&format!("d{n}"), "/r/a", "Draft", Some(&older))));
        plans.push(history("i1", "/r/a", "Implemented", Some(&older)));
        plans.push(history(
            "r1",
            "/r/a",
            "Retired (by d5.md)",
            Some(&ago(2, 0)),
        ));
        let at = placements(&plans);
        assert_eq!(
            &at[..3],
            [
                ("s1", PlanPlacement::Excluded),
                ("s2", PlanPlacement::Excluded),
                ("c1", PlanPlacement::Excluded),
            ]
        );
        assert!(at[3..8].iter().all(|(_, a)| *a == PlanPlacement::Shown));
        assert_eq!(at[8], ("r1", PlanPlacement::BeyondLimit), "oldest of six");
    }

    /// 2.3 item 3: a kept plan is hidden only once older than three days;
    /// at exactly three days it shows.
    #[test]
    fn the_three_day_boundary() {
        let plans = vec![
            history("fresh", "/r/a", "Draft", Some(&ago(0, 0))),
            history("edge", "/r/a", "Draft", Some(&ago(3, 0))),
            history("past", "/r/a", "Draft", Some(&ago(3, 1))),
            history("old", "/r/a", "Implemented", Some(&ago(30, 0))),
        ];
        assert_eq!(
            placements(&plans),
            [
                ("fresh", PlanPlacement::Shown),
                ("edge", PlanPlacement::Shown),
                ("past", PlanPlacement::Stale),
                ("old", PlanPlacement::Stale),
            ]
        );
    }

    /// 2.3 item 3: In implementation keeps an old plan, with or without a
    /// session; so does the task flag, but not a historical agent.
    #[test]
    fn in_implementation_and_active_task_exceptions() {
        let old = ago(10, 0);
        let mut task = history("task", "/r/a", "Draft", Some(&old));
        task.task = true;
        let mut linked = history("linked", "/r/a", "Draft", Some(&old));
        linked.agents = vec![PolicyAgentLink {
            pane_id: "p1".into(),
            linked_by: "reply_path".into(),
            ..Default::default()
        }];
        let plans = vec![
            history("impl", "/r/a", "In implementation", Some(&old)),
            history("impl_none", "/r/a", "In implementation", None),
            task,
            linked,
            history("draft", "/r/a", "Draft", Some(&old)),
        ];
        assert_eq!(
            placements(&plans),
            [
                ("impl", PlanPlacement::Shown),
                ("impl_none", PlanPlacement::Shown),
                ("task", PlanPlacement::Shown),
                ("linked", PlanPlacement::Stale),
                ("draft", PlanPlacement::Stale),
            ]
        );
    }

    /// 2.3 item 2: equal times are ordered by path descending whatever
    /// the daemon's order, so the five kept are stable.
    #[test]
    fn ties_are_stable_by_path() {
        let t = ago(1, 0);
        let paths = ["p3", "p6", "p1", "p5", "p2", "p4"];
        let plans: Vec<PolicyPlanGroup> = paths
            .iter()
            .map(|p| history(p, "/r/a", "Draft", Some(&t)))
            .collect();
        let mut reversed = plans.clone();
        reversed.reverse();
        let beyond = |plans: &[PolicyPlanGroup]| -> Vec<String> {
            plans
                .iter()
                .zip(place_plans(plans, now()))
                .filter(|(_, a)| *a == PlanPlacement::BeyondLimit)
                .map(|(p, _)| p.path.clone())
                .collect()
        };
        assert_eq!(beyond(&plans), ["p1"]);
        assert_eq!(beyond(&reversed), ["p1"]);
        // A newer time outranks any path.
        let mut newer = plans.clone();
        newer[2].updated_at = Some(ago(0, 0));
        assert_eq!(beyond(&newer), ["p2"]);
    }

    /// The 2026-12-06 20:50 EST amendment, item 1: an older daemon sends
    /// no `updated_at`; such a plan is kept, never stale, though it sorts
    /// as the oldest, so it is the first past the limit.
    #[test]
    fn missing_updated_at_is_kept() {
        let mut plans: Vec<PolicyPlanGroup> = (1..=5)
            .map(|n| history(&format!("t{n}"), "/r/a", "Draft", Some(&ago(0, n))))
            .collect();
        plans.push(history("z_missing", "/r/a", "Draft", None));
        let at = placements(&plans);
        assert_eq!(at[5], ("z_missing", PlanPlacement::BeyondLimit));
        // Behind stale plans it still sorts last, and is shown.
        plans.truncate(2);
        plans.push(history("old", "/r/a", "Draft", Some(&ago(9, 0))));
        plans.push(history("z_missing", "/r/a", "Draft", None));
        assert_eq!(
            placements(&plans)[2..],
            [
                ("old", PlanPlacement::Stale),
                ("z_missing", PlanPlacement::Shown),
            ]
        );
        // All from an older daemon: every plan is kept, in its order.
        let mut old: Vec<PolicyPlanGroup> = ["a", "b", "c"]
            .iter()
            .map(|p| history(p, "/r/a", "Draft", None))
            .collect();
        old[1].status = Some("In implementation".into());
        assert!(
            placements(&old)
                .iter()
                .all(|(_, a)| *a == PlanPlacement::Shown)
        );
        assert_eq!(
            shown_plans(&old, now())
                .iter()
                .map(|p| p.path.as_str())
                .collect::<Vec<_>>(),
            ["a", "b", "c"],
            "in the daemon's order"
        );
    }

    /// The 20:50 EST amendment, item 2: In implementation plans and those
    /// with a task are shown first, however old and however many; the
    /// other plans fill the places left of five.
    #[test]
    fn in_implementation_is_kept_as_the_sixth_newest() {
        let mut plans: Vec<PolicyPlanGroup> = (1..=5)
            .map(|n| history(&format!("d{n}"), "/r/a", "Draft", Some(&ago(0, n))))
            .collect();
        plans.push(history(
            "impl",
            "/r/a",
            "In implementation",
            Some(&ago(40, 0)),
        ));
        let at = placements(&plans);
        assert_eq!(at[5], ("impl", PlanPlacement::Shown));
        assert_eq!(at[4], ("d5", PlanPlacement::BeyondLimit), "its place");
        assert_eq!(shown_plans(&plans, now()).len(), 5);
        // Six of them: all shown, and no other plan.
        let mut busy: Vec<PolicyPlanGroup> = (1..=6)
            .map(|n| {
                let mut p = history(&format!("t{n}"), "/r/a", "Draft", Some(&ago(30, n)));
                p.task = true;
                p
            })
            .collect();
        busy.push(history("fresh", "/r/a", "Draft", Some(&ago(0, 0))));
        let at = placements(&busy);
        assert!(at[..6].iter().all(|(_, a)| *a == PlanPlacement::Shown));
        assert_eq!(at[6], ("fresh", PlanPlacement::BeyondLimit));
    }

    /// The fixture the daemon's `the_shared_fixture_sends_the_plans_place_plans_keeps`
    /// (src/plugins/policy/overview.rs) builds its overview from: what
    /// `place_plans` keeps, shown or stale, is what the daemon sends.
    #[test]
    fn the_shared_fixture_keeps_the_same_plans() {
        let mut plans: Vec<PolicyPlanGroup> = [
            ("a1", 0),
            ("a2", 1),
            ("a3", 4),
            ("a4", 5),
            ("a5", 6),
            ("a6", 7),
        ]
        .iter()
        .map(|(p, d)| history(p, "/r/a", "Draft", Some(&ago(*d, 0))))
        .collect();
        plans.push(history(
            "impl",
            "/r/a",
            "In implementation",
            Some(&ago(40, 0)),
        ));
        let mut task = history("task", "/r/a", "Draft", Some(&ago(30, 0)));
        task.task = true;
        plans.push(task);
        plans.push(history(
            "sup",
            "/r/a",
            "Superseded (by a1)",
            Some(&ago(0, 0)),
        ));
        plans.push(history(
            "con",
            "/r/a",
            "Consolidated (by a1)",
            Some(&ago(0, 0)),
        ));
        plans.push(history("none", "/r/a", "Draft", None));
        plans.push(history("b1", "/r/b", "Implemented", Some(&ago(10, 0))));
        plans.push(history("b2", "/r/b", "Draft", Some(&ago(0, 0))));
        let at = placements(&plans);
        let mut kept: Vec<&str> = at
            .iter()
            .filter(|(_, a)| matches!(a, PlanPlacement::Shown | PlanPlacement::Stale))
            .map(|(p, _)| *p)
            .collect();
        kept.sort();
        assert_eq!(kept, ["a1", "a2", "a3", "b1", "b2", "impl", "task"]);
        let mut stale: Vec<&str> = at
            .iter()
            .filter(|(_, a)| *a == PlanPlacement::Stale)
            .map(|(p, _)| *p)
            .collect();
        stale.sort();
        assert_eq!(stale, ["a3", "b1"], "sent, and hidden here");
    }

    /// 2.2: a decision's line shows while actionable, and a stop as the
    /// outcome while it is the newest.
    #[test]
    fn policy_display() {
        let d = |word: &str, confirm: Option<u64>| PolicyDecision {
            decision: word.into(),
            confirm_id: confirm,
            ..Default::default()
        };
        use PolicyShown::*;
        assert_eq!(
            policy_shown(&d("continue", Some(7)), true, true),
            Actionable
        );
        assert_eq!(
            policy_shown(&d("continue", Some(7)), false, true),
            Actionable
        );
        assert_eq!(policy_shown(&d("continue", Some(7)), true, false), Hidden);
        assert_eq!(policy_shown(&d("continue", None), true, true), Hidden);
        assert_eq!(policy_shown(&d("ask", None), true, false), Actionable);
        assert_eq!(policy_shown(&d("ask", None), false, false), Hidden);
        assert_eq!(policy_shown(&d("stop", None), true, false), Outcome);
        assert_eq!(policy_shown(&d("stop", None), false, false), Hidden);
        assert_eq!(policy_shown(&d("pause", None), true, true), Hidden);
    }

    /// 2.4 items 1 and 4: what makes a card and its project active, and
    /// which inactive cards go behind the disclosure.
    #[test]
    fn card_and_project_classes() {
        let quiet = CardActivity::default();
        let with = |f: fn(&mut CardActivity)| {
            let mut c = quiet;
            f(&mut c);
            c
        };
        let task = with(|c| c.task = true);
        let input = with(|c| c.owner_input = true);
        let session = with(|c| c.session_active = true);
        let policy = with(|c| c.policy_actionable = true);
        let allocated = with(|c| c.allocated = true);
        for c in [task, input, session, policy] {
            assert!(c.active(), "{c:?}");
            assert!(project_active(&[quiet, c]));
            assert_eq!(card_place(&c), CardPlace::Active);
        }
        let busy = CardActivity {
            allocated: true,
            ..session
        };
        assert_eq!(card_place(&busy), CardPlace::Active, "never disclosed");
        assert!(!allocated.active());
        assert!(!project_active(&[quiet, allocated]));
        assert!(!project_active(&[]));
        assert_eq!(card_place(&allocated), CardPlace::Disclosed);
        assert_eq!(card_place(&quiet), CardPlace::Compact);
    }

    /// 2.3 item 5: linked panes are allocated sessions; an unlinked one
    /// is when its directory lies under the project root; shells never.
    #[test]
    fn allocated_sessions() {
        let at = |pane: &str, kind: &str, cwd: &str| {
            let mut a = agent(pane, kind);
            a.cwd = Some(cwd.into());
            a
        };
        let link = Some(PolicyAgentLink {
            pane_id: "p1".into(),
            ..Default::default()
        });
        let linked = PlanGroup {
            plan: Some(PolicyPlanGroup::default()),
            agents: vec![(at("p1", "claude", "/elsewhere"), link)],
        };
        assert!(has_allocated_session(&linked, "/r/a"));
        let none = PlanGroup {
            plan: Some(PolicyPlanGroup::default()),
            agents: Vec::new(),
        };
        assert!(!has_allocated_session(&none, "/r/a"));
        let here = PlanGroup {
            plan: None,
            agents: vec![(at("p2", "codex", "/r/a/.claude/worktrees/w1"), None)],
        };
        assert!(has_allocated_session(&here, "/r/a"));
        assert!(!has_allocated_session(&here, "/r/b"));
        assert!(!has_allocated_session(&here, ""));
        let shell = PlanGroup {
            plan: None,
            agents: vec![(at("p3", "shell", "/r/a"), None)],
        };
        assert!(!has_allocated_session(&shell, "/r/a"));
    }

    /// 2.4 items 1, 2 and 5: active projects first in their order, one
    /// divider before the inactive ones when both exist, Not on a plan
    /// last.
    #[test]
    fn project_order_and_divider() {
        let project = |root: &str| ProjectGroup {
            project: Some(PolicyProject {
                root: root.into(),
                name: root.into(),
            }),
            plans: Vec::new(),
        };
        let rest = ProjectGroup {
            project: None,
            plans: Vec::new(),
        };
        let projects = vec![project("a"), project("b"), rest, project("c"), project("d")];
        let o = order_projects(&projects, &[false, true, true, true, false]);
        assert_eq!(o.order, [1, 3, 0, 4, 2]);
        assert_eq!(o.divider, Some(2));
        let all_quiet = order_projects(&projects, &[false; 5]);
        assert_eq!(all_quiet.order, [0, 1, 3, 4, 2]);
        assert_eq!(all_quiet.divider, None, "no active project, no divider");
        let all_busy = order_projects(&projects, &[true; 5]);
        assert_eq!(all_busy.order, [0, 1, 3, 4, 2]);
        assert_eq!(all_busy.divider, None, "no inactive project, no divider");
        let only_rest = order_projects(&projects[2..3], &[true]);
        assert_eq!(
            only_rest,
            ProjectOrder {
                order: vec![0],
                divider: None
            }
        );
    }

    /// The characters the daemon's arbitrary-command filter takes as
    /// they are (`commands::validate_arbitrary_command`; the daemon's own
    /// test checks these messages against it).
    fn plain(text: &str) -> bool {
        text.is_ascii()
            && text.chars().all(|c| {
                c.is_ascii_alphanumeric() || matches!(c, ' ' | ',' | ':' | '\'' | '?' | '.')
            })
    }

    #[test]
    fn build_messages_pass_the_filter() {
        assert_eq!(
            build_message("2026-11-12", "Active plans, a plan-grouped home view").as_deref(),
            Some("approve and build the 20261112 plan, Active plans, a plan grouped home view")
        );
        assert_eq!(
            build_message("2026-11-12", "`libherdr`: worktree/API [v2]").as_deref(),
            Some("approve and build the 20261112 plan, libherdr : worktree API v2")
        );
        assert_eq!(
            build_message("2026-11-12", "a,b:c").as_deref(),
            Some("approve and build the 20261112 plan, a b c")
        );
        assert_eq!(build_message("20261112", "x"), None);
        assert_eq!(build_message("2026-11-12", "-- / --"), None);
    }

    #[test]
    fn build_requests_ask_for_the_status_and_pass_the_filter() {
        let m = build_request("2026-11-12", "Active plans, a plan-grouped home view").unwrap();
        assert_eq!(
            m,
            "approve and build the 20261112 plan, Active plans, a plan grouped home view, \
             setting its status to In implementation first"
        );
        assert!(plain(&m));
        let m = build_request("2026-11-12", "`libherdr`: worktree/API [v2]").unwrap();
        assert_eq!(
            m,
            "approve and build the 20261112 plan, libherdr worktree API v2, setting its status \
             to In implementation first"
        );
        assert!(plain(&m));
        assert_eq!(build_request("20261112", "x"), None);
        assert_eq!(build_request("2026-11-12", "-- / --"), None);
        // A long title is cut at a word, never the status clause.
        let long = "Garden irrigation schedule ".repeat(20);
        let m = build_request("2026-11-13", &long).unwrap();
        assert!(m.len() <= BUILD_MESSAGE_MAX, "{}", m.len());
        assert!(m.ends_with(BUILD_STATUS_CLAUSE));
        assert!(m.contains("Garden irrigation"));
        assert!(!m.contains("  "));
        let word = "x".repeat(300);
        assert_eq!(build_request("2026-11-13", &word), None, "no word fits");
        // Symbols only where the filter takes them.
        assert_eq!(
            build_request("2026-11-13", "What's next? v2.0 notes, 'quoted'?").unwrap(),
            "approve and build the 20261113 plan, What's next? v2 0 notes, quoted, setting its \
             status to In implementation first"
        );
    }

    #[test]
    fn notices() {
        let note = |ns: &str, method: &str, params: Value| PluginNotify {
            ns: ns.into(),
            method: method.into(),
            params,
        };
        assert!(matches!(
            PolicyNotice::of(&note(NS, "decision", decision_json())),
            Some(PolicyNotice::Decision(d)) if d.step == Some(4)
        ));
        assert!(matches!(
            PolicyNotice::of(&note(NS, "approval", plan_json())),
            Some(PolicyNotice::Approval(p)) if p.armed
        ));
        assert!(matches!(
            PolicyNotice::of(&note(NS, "state", json!({"paused": true}))),
            Some(PolicyNotice::State(s)) if s.paused
        ));
        assert_eq!(
            PolicyNotice::of(&note("dev.flankr.plugins.planning", "decision", json!({}))),
            None
        );
        assert_eq!(PolicyNotice::of(&note(NS, "other", json!({}))), None);
        assert_eq!(
            plan_params("docs/design/x.md", Some("w1:p1")),
            json!({"path": "docs/design/x.md", "pane_id": "w1:p1"})
        );
    }

    // Plan 20261206_03 (active specs and subagents), step 3.

    fn link(pane: &str, by: &str) -> PolicyAgentLink {
        PolicyAgentLink {
            pane_id: pane.into(),
            linked_by: by.into(),
            ..Default::default()
        }
    }

    /// 3.1: a shown Draft or In implementation plan is in progress with a
    /// linked agent by any `linked_by`, a task, or an amendment within
    /// 24 h; a missing `updated_at`, another placement, or another status
    /// is not.
    #[test]
    fn specs_in_progress() {
        let old = ago(5, 0);
        let base = history("p", "/r/a", "Draft", Some(&old));
        let shown = |p: &PolicyPlanGroup| spec_in_progress(p, PlanPlacement::Shown, now());
        assert!(!shown(&base), "nothing linked, no task, old");
        for by in [
            "goal",
            "pinned",
            "reply_path",
            "summary_title",
            "worktree_branch",
            "gemini",
        ] {
            let mut p = base.clone();
            p.agents = vec![link("w1:p1", by)];
            assert!(shown(&p), "{by}");
        }
        let mut task = base.clone();
        task.task = true;
        assert!(shown(&task));
        let h23 = ago(0, 23 * 3600);
        let h25 = ago(1, 3600);
        assert!(shown(&history("p", "/r/a", "Draft", Some(&h23))), "23 h");
        assert!(!shown(&history("p", "/r/a", "Draft", Some(&h25))), "25 h");
        assert!(!shown(&history("p", "/r/a", "Draft", None)), "missing");
        assert!(shown(&history(
            "p",
            "/r/a",
            "In implementation",
            Some(&h23)
        )));
        let mut linked = base.clone();
        linked.agents = vec![link("w1:p1", "goal")];
        for placement in [
            PlanPlacement::Stale,
            PlanPlacement::BeyondLimit,
            PlanPlacement::Excluded,
        ] {
            assert!(
                !spec_in_progress(&linked, placement, now()),
                "{placement:?}"
            );
        }
        // An Implemented plan with a task is shown, but is not a spec.
        let mut done = history("d", "/r/a", "Implemented", Some(&h23));
        done.task = true;
        done.agents = vec![link("w1:p1", "goal")];
        assert_eq!(
            place_plans(std::slice::from_ref(&done), now()),
            [PlanPlacement::Shown]
        );
        assert!(!shown(&done));
        let mut held = history("h", "/r/a", "Hold", Some(&h23));
        held.task = true;
        assert!(!shown(&held));
    }

    fn child(id: &str, extra: Value) -> ChildInfo {
        let mut v = json!({"id": id, "short": format!("{id} short"), "description": format!("{id} described")});
        v.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        serde_json::from_value(v).unwrap()
    }

    fn with_children(pane: &str, children: Vec<ChildInfo>) -> (AgentInfo, Option<PolicyAgentLink>) {
        let mut a = agent(pane, "claude");
        a.children = children;
        (a, Some(link(pane, "goal")))
    }

    fn group(agents: Vec<(AgentInfo, Option<PolicyAgentLink>)>) -> PlanGroup {
        PlanGroup {
            plan: Some(history("p", "/r/a", "Draft", None)),
            agents,
        }
    }

    fn ids(rows: &[SubagentRow]) -> Vec<&str> {
        rows.iter().map(|r| r.child_id.as_str()).collect()
    }

    /// 3.3 items 1 to 3: working rows first, newest started first; then
    /// recent ones; the finished folded, newest first, at most 8; an older
    /// daemon's running child is working; a child under two linked agents
    /// once.
    #[test]
    fn subagent_rows_by_class() {
        let t = now() as u64;
        let mut finished: Vec<ChildInfo> = (1..=10)
            .map(|n| {
                child(
                    &format!("f{n}"),
                    json!({"finished": true, "started": t - 7200,
                           "last_activity": ago(0, 3600 - n * 60)}),
                )
            })
            .collect();
        let older_done = child("od", json!({"finished": true, "started": t - 50}));
        finished.push(older_done);
        let mut p1 = vec![
            child(
                "w-old",
                json!({"working": true, "started": t - 120,
                                  "last_activity": ago(0, 1)}),
            ),
            child(
                "w-new",
                json!({"working": true, "started": t - 30,
                                  "last_activity": ago(0, 1)}),
            ),
            child(
                "recent",
                json!({"finished": true, "started": t - 900,
                                   "last_activity": ago(0, 5 * 60)}),
            ),
            child("older", json!({"started": t - 60})),
            child(
                "edge",
                json!({"started": t - 900,
                                 "last_activity": ago(0, 601)}),
            ),
        ];
        p1.extend(finished);
        let p2 = vec![
            child("w-new", json!({"working": true, "started": t - 30})),
            child(
                "r2",
                json!({"started": t - 300, "last_activity": ago(0, 9 * 60)}),
            ),
        ];
        let rows = subagent_rows(
            &group(vec![with_children("w1:p1", p1), with_children("w1:p2", p2)]),
            now(),
        );
        assert_eq!(
            ids(&rows.live),
            ["w-new", "older", "w-old", "recent", "r2"],
            "working newest started first (the older daemon's at t-60), then recent newest first"
        );
        assert_eq!(
            rows.live.iter().map(|r| r.working).collect::<Vec<_>>(),
            [true, true, true, false, false]
        );
        let w = &rows.live[0];
        assert_eq!(w.pane_id, "w1:p1", "the first parent kept");
        assert_eq!(w.elapsed_secs, Some(30));
        assert_eq!(w.short, "w-new short");
        assert_eq!(
            rows.live[3].elapsed_secs,
            Some(900),
            "recent: now - started"
        );
        assert_eq!(
            rows.finished_total, 12,
            "ten, the older daemon's, and the 10:01 one"
        );
        assert_eq!(
            ids(&rows.finished),
            ["edge", "f10", "f9", "f8", "f7", "f6", "f5", "f4"],
            "newest first: the one 10:01 ago is past the ten minutes"
        );
        assert_eq!(rows.finished[0].elapsed_secs, Some(900 - 601));
        // f10 ended 50 min ago, started 2 h ago.
        assert_eq!(rows.finished[1].elapsed_secs, Some(7200 - 3000));
        // An older daemon's finished child sorts last and has no elapsed.
        let all = subagent_rows(
            &group(vec![with_children(
                "w1:p1",
                vec![child("od", json!({"finished": true, "started": t - 50}))],
            )]),
            now(),
        );
        assert_eq!(all.finished_total, 1);
        assert_eq!(all.finished[0].elapsed_secs, None);
        assert!(all.live.is_empty());
        // None at all.
        assert_eq!(
            subagent_rows(&group(vec![with_children("w1:p1", vec![])]), now()),
            SubagentRows::default()
        );
    }

    /// 3.3 item 4: `doing` from each `turn` shape, else the description;
    /// a negative elapsed is 0; `started` 0 leaves it off.
    #[test]
    fn subagent_row_text_and_elapsed() {
        let t = now() as u64;
        let rows = subagent_rows(
            &group(vec![with_children(
                "w1:p1",
                vec![
                    child(
                        "a",
                        json!({"working": true, "started": t - 40,
                        "turn": {"state": "working", "line": "Reading the plan"}}),
                    ),
                    child(
                        "b",
                        json!({"working": true, "started": t - 30,
                        "turn": {"state": "stopped", "line": "Done reading"}}),
                    ),
                    child(
                        "c",
                        json!({"working": true, "started": t - 20,
                        "turn": {"state": "asking", "question": "Which file?"}}),
                    ),
                    child("d", json!({"working": true, "started": t - 10})),
                    child("future", json!({"working": true, "started": t + 100})),
                    child("zero", json!({"working": true, "started": 0})),
                ],
            )]),
            now(),
        );
        let doing: Vec<(&str, &str, Option<u64>)> = rows
            .live
            .iter()
            .map(|r| (r.child_id.as_str(), r.doing.as_str(), r.elapsed_secs))
            .collect();
        assert_eq!(
            doing,
            [
                ("future", "future described", Some(0)),
                ("d", "d described", Some(10)),
                ("c", "asks: Which file?", Some(20)),
                ("b", "Done reading", Some(30)),
                ("a", "Reading the plan", Some(40)),
                ("zero", "zero described", None),
            ]
        );
        // A finished one that last wrote before it started: 0.
        let rows = subagent_rows(
            &group(vec![with_children(
                "w1:p1",
                vec![child(
                    "x",
                    json!({"finished": true, "started": t - 3000,
                           "last_activity": ago(0, 3600)}),
                )],
            )]),
            now(),
        );
        assert_eq!(rows.finished[0].elapsed_secs, Some(0));
    }

    /// 3.4 item 4: goal over pinned over the newest other link, shells
    /// skipped; the project's main agent with none linked; none at all.
    #[test]
    fn spec_prompt_recipients() {
        let at = |pane: &str, kind: &str, last: &str| {
            let mut a = agent(pane, kind);
            a.cwd = Some("/r/a".into());
            a.last_activity = Some(last.to_string());
            a
        };
        let (old, mid, new) = (ago(0, 3000), ago(0, 2000), ago(0, 1000));
        let linked = |list: Vec<(AgentInfo, &str)>| PlanGroup {
            plan: Some(history("p", "/r/a", "Draft", None)),
            agents: list
                .into_iter()
                .map(|(a, by)| {
                    let l = link(&a.pane_id, by);
                    (a, Some(l))
                })
                .collect(),
        };
        let project = |g: &PlanGroup| ProjectGroup {
            project: Some(PolicyProject {
                root: "/r/a".into(),
                name: "a".into(),
            }),
            plans: vec![g.clone()],
        };
        let pick = |g: &PlanGroup, agents: &[AgentInfo]| -> Option<String> {
            let p = project(g);
            spec_prompt_recipient(g, &p, agents).map(|a| a.pane_id.clone())
        };
        let g = linked(vec![
            (at("pin", "claude", &new), "pinned"),
            (at("goal", "claude", &old), "goal"),
            (at("sum", "claude", &new), "summary_title"),
            (at("sh", "shell", &new), "goal"),
        ]);
        assert_eq!(pick(&g, &[]).as_deref(), Some("goal"), "goal over pinned");
        let g = linked(vec![
            (at("sum", "claude", &new), "summary_title"),
            (at("pin", "claude", &old), "pinned"),
        ]);
        assert_eq!(pick(&g, &[]).as_deref(), Some("pin"), "pinned over newer");
        let g = linked(vec![
            (at("r1", "claude", &old), "reply_path"),
            (at("r2", "claude", &new), "summary_title"),
            (at("r3", "claude", &mid), "gemini"),
        ]);
        assert_eq!(pick(&g, &[]).as_deref(), Some("r2"), "the newest");
        // A shell only: skipped, so the project's main agent.
        let g = linked(vec![(at("sh", "shell", &new), "goal")]);
        let elsewhere = {
            let mut a = at("far", "claude", &new);
            a.cwd = Some("/r/b".into());
            a
        };
        let main = [at("m1", "claude", &old), at("m2", "codex", &mid), elsewhere];
        assert_eq!(pick(&g, &main).as_deref(), Some("m2"), "the main agent");
        let none = linked(vec![]);
        assert_eq!(pick(&none, &main).as_deref(), Some("m2"));
        assert_eq!(pick(&none, &[]), None, "none at all");
    }

    /// 3.2 A on the wire: `questions` is additive; an overview without it
    /// reads as empty, and an empty list is left off.
    #[test]
    fn plan_questions_on_the_wire() {
        let o: PolicyOverview = serde_json::from_value(json!({
            "plans": [{"path": "a", "status": "Draft", "open_questions": 2}]
        }))
        .unwrap();
        assert!(o.plans[0].questions.is_empty());
        assert!(
            serde_json::to_value(&o.plans[0])
                .unwrap()
                .get("questions")
                .is_none()
        );
        let row = json!({
            "path": "a", "open_questions": 13,
            "questions": [
                {"n": 1, "lead": "Colour.", "text": "Which colour?", "recommended": true},
                {"n": 3, "lead": null, "text": "Whether to round.", "recommended": false},
                {"n": 4}
            ]
        });
        let p: PolicyPlanGroup = serde_json::from_value(row).unwrap();
        assert_eq!(
            p.questions,
            [
                PlanQuestion {
                    n: 1,
                    lead: Some("Colour.".into()),
                    text: "Which colour?".into(),
                    recommended: true,
                },
                PlanQuestion {
                    n: 3,
                    lead: None,
                    text: "Whether to round.".into(),
                    recommended: false,
                },
                PlanQuestion {
                    n: 4,
                    ..Default::default()
                },
            ]
        );
        assert_eq!(p.open_questions, Some(13));
    }

    /// 3.4: `prompts.list`'s result read; unreadable entries left out.
    #[test]
    fn spec_prompts_of_a_list() {
        let r = json!({"prompts": [
            {"id": "propose-answers", "label": "Propose answers", "scope": "plan", "note": false},
            {"id": "rework-question", "label": "Rework", "scope": "question", "note": true},
            {"id": "", "label": "No id"},
            {"id": "x", "label": 3},
            {"id": "later", "label": "From a newer daemon", "scope": "section", "extra": 1}
        ]});
        let ps = SpecPrompt::of(&r);
        assert_eq!(
            ps.iter()
                .map(|p| (p.id.as_str(), p.scope.as_str(), p.note))
                .collect::<Vec<_>>(),
            [
                ("propose-answers", "plan", false),
                ("rework-question", "question", true),
                ("later", "section", false),
            ]
        );
        assert!(SpecPrompt::of(&json!({})).is_empty());
        assert!(SpecPrompt::of(&json!({"prompts": []})).is_empty());
    }
}
