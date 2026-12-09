//! `tasks.list` (docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md,
//! 2.3, as its 2026-12-08 01:57 EST amendment, item 3, narrows it): the
//! Active tasks view's projects, from the plan policy's overview and the
//! agents `agents.list` returns, scored with [`tasks::score`].

use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use libflankr_proto::common::AgentInfo;
use libflankr_proto::tasks::{self, Signal, SignalKind, SignalRow, TaskRow, TasksList};
use serde::Deserialize;
use serde_json::Value;

/// The method's name, on the harness protocol.
pub const TASKS_LIST: &str = "tasks.list";

/// What is read of the policy's `overview`: the fields the score needs.
#[derive(Debug, Default, Deserialize)]
struct Overview {
    #[serde(default)]
    plans: Vec<Plan>,
}

#[derive(Debug, Default, Deserialize)]
struct Plan {
    #[serde(default)]
    path: String,
    #[serde(default)]
    task: bool,
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    project: Option<Project>,
    #[serde(default)]
    agents: Vec<Link>,
}

#[derive(Debug, Default, Deserialize)]
struct Project {
    #[serde(default)]
    root: String,
    #[serde(default)]
    name: String,
}

#[derive(Debug, Default, Deserialize)]
struct Link {
    #[serde(default)]
    pane_id: String,
    #[serde(default)]
    last_decision: Option<Decision>,
}

#[derive(Debug, Default, Deserialize)]
struct Decision {
    #[serde(default)]
    decision: String,
    #[serde(default)]
    at: String,
    #[serde(default)]
    confirm_id: Option<u64>,
}

impl Decision {
    /// Whether it can still cause an action, as the app reads a link's
    /// last decision: an `ask`, or a `continue` whose confirmation is
    /// still open.
    fn actionable(&self, confirm_open: &dyn Fn(u64) -> bool) -> bool {
        match self.decision.as_str() {
            "ask" => true,
            "continue" => self.confirm_id.is_some_and(confirm_open),
            _ => false,
        }
    }
}

/// One signal and what gave it.
struct Found {
    signal: Signal,
    from: String,
    source: Option<String>,
}

impl Found {
    fn new(kind: SignalKind, at: f64, boosted: bool, from: &str) -> Self {
        Found {
            signal: Signal { kind, at, boosted },
            from: from.to_string(),
            source: None,
        }
    }

    fn row(&self) -> SignalRow {
        SignalRow {
            kind: self.signal.kind,
            at: rfc3339(self.signal.at),
            boosted: self.signal.boosted,
            from: self.from.clone(),
            source: self.source.clone(),
        }
    }
}

/// `tasks.list`'s result for `overview` (the policy plugin's `overview`
/// answer) and `agents` (`agents.list`'s), at `now`. `confirm_open` says
/// whether a confirmation is still waiting. Without `all`, only the
/// active rows.
pub fn build(
    overview: &Value,
    agents: &[AgentInfo],
    confirm_open: &dyn Fn(u64) -> bool,
    now: SystemTime,
    all: bool,
) -> TasksList {
    let overview: Overview = serde_json::from_value(overview.clone()).unwrap_or_default();
    let wall = now
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64());
    // Each project root's name and plans.
    let mut roots: BTreeMap<&str, (&str, Vec<&Plan>)> = BTreeMap::new();
    for plan in &overview.plans {
        if let Some(p) = plan.project.as_ref().filter(|p| !p.root.is_empty()) {
            roots
                .entry(p.root.as_str())
                .or_insert((p.name.as_str(), Vec::new()))
                .1
                .push(plan);
        }
    }
    let all_roots: Vec<&str> = roots.keys().copied().collect();
    let mut rows: Vec<TaskRow> = roots
        .iter()
        .map(|(root, (name, plans))| {
            // An agent's project is the deepest root holding its folder
            // (plan 20261116_02, the 2026-12-08 19:24 EST amendment, item 5).
            let mine = |cwd: &str| deepest_root(cwd, &all_roots) == Some(*root);
            project_row(root, name, plans, agents, &mine, confirm_open, wall)
        })
        .collect();
    if all {
        // The folders where an agent runs and no plan is shown.
        let mut folders: BTreeMap<&str, Vec<&AgentInfo>> = BTreeMap::new();
        for a in agents.iter().filter(|a| a.agent != "shell") {
            let Some(cwd) = folder(a) else {
                continue;
            };
            if roots.keys().any(|root| in_root(cwd, root)) {
                continue;
            }
            folders.entry(cwd).or_default().push(a);
        }
        for (folder, here) in folders {
            let found: Vec<Found> = here.iter().filter_map(|a| agent_signal(a, wall)).collect();
            let name = folder.rsplit('/').find(|s| !s.is_empty()).unwrap_or(folder);
            let mut row = scored_row(name, folder, &found, wall);
            row.listed = false;
            row.agents = here.len() as u32;
            rows.push(row);
        }
    } else {
        rows.retain(|r| r.active);
    }
    rows.sort_by(|a, b| match (&a.score, &b.score) {
        (Some(x), Some(y)) => y.cmp(x).then_with(|| a.project.cmp(&b.project)),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => a.project.cmp(&b.project),
    });
    TasksList {
        at: rfc3339(wall),
        rows,
    }
}

/// A project's row: its agents (each non-shell agent whose folder lies in
/// the root, and its plans' linked agents), its plans' times, their
/// waiting inputs and their tasks (2.3 item 2).
fn project_row(
    root: &str,
    name: &str,
    plans: &[&Plan],
    agents: &[AgentInfo],
    mine: &dyn Fn(&str) -> bool,
    confirm_open: &dyn Fn(u64) -> bool,
    wall: f64,
) -> TaskRow {
    let by_pane = |pane: &str| agents.iter().find(|a| a.pane_id == pane);
    let mut here: Vec<&AgentInfo> = Vec::new();
    let linked = plans
        .iter()
        .flat_map(|p| p.agents.iter())
        .filter_map(|l| by_pane(&l.pane_id));
    let inside = agents.iter().filter(|a| folder(a).is_some_and(mine));
    for a in linked.chain(inside) {
        if a.agent != "shell" && !here.iter().any(|h| h.pane_id == a.pane_id) {
            here.push(a);
        }
    }
    let mut found: Vec<Found> = here.iter().filter_map(|a| agent_signal(a, wall)).collect();
    let mut waiting = 0;
    let mut active_plans = 0;
    for plan in plans {
        let from = plan
            .path
            .strip_prefix(root)
            .map(|p| p.trim_start_matches('/'))
            .unwrap_or(&plan.path);
        let mut own: Vec<Found> = Vec::new();
        let updated = plan.updated_at.as_deref().and_then(secs);
        if let Some(at) = updated {
            own.push(Found::new(SignalKind::PlanUpdated, at, false, from));
        }
        let mut acted: Option<f64> = None;
        let mut actionable = false;
        // Its linked agents' own signals count for the plan (the 18:38
        // EST amendment, item 1), but are the project's already.
        let mut linked: Vec<Signal> = Vec::new();
        for link in &plan.agents {
            if let Some(a) = by_pane(&link.pane_id).filter(|a| a.agent != "shell")
                && let Some(f) = agent_signal(a, wall)
            {
                linked.push(f.signal);
            }
            let question = by_pane(&link.pane_id)
                .and_then(|a| a.session.as_ref())
                .and_then(|s| s.pending_question.as_ref());
            if let Some(q) = question {
                waiting += 1;
                if let Some(at) = secs(&q.ts) {
                    own.push(Found::new(SignalKind::Asked, at, true, &link.pane_id));
                }
            }
            let Some(d) = &link.last_decision else {
                continue;
            };
            if d.decision == "ask"
                && let Some(at) = secs(&d.at)
            {
                own.push(Found::new(SignalKind::Asked, at, true, &link.pane_id));
            }
            if d.actionable(confirm_open) {
                waiting += 1;
                actionable = true;
                if let Some(at) = secs(&d.at) {
                    acted = Some(acted.map_or(at, |t: f64| t.max(at)));
                }
            }
        }
        if (plan.task || actionable)
            && let Some(at) = acted.or(updated)
        {
            own.push(Found::new(SignalKind::Task, at, true, from));
        }
        let mut signals: Vec<Signal> = own.iter().map(|f| f.signal.clone()).collect();
        signals.extend(linked);
        if tasks::score(&signals).is_some_and(|(s, _)| tasks::active(s, wall)) {
            active_plans += 1;
        }
        found.extend(own);
    }
    let mut row = scored_row(name, root, &found, wall);
    row.agents = here.len() as u32;
    row.plans = active_plans;
    row.waiting = waiting;
    row
}

/// A row for `found`, scored; its counts are left at 0.
fn scored_row(name: &str, root: &str, found: &[Found], wall: f64) -> TaskRow {
    let signals: Vec<Signal> = found.iter().map(|f| f.signal.clone()).collect();
    let scored = tasks::score(&signals);
    let mut rows: Vec<(f64, SignalRow)> =
        found.iter().map(|f| (f.signal.score(), f.row())).collect();
    rows.sort_by(|a, b| b.0.total_cmp(&a.0));
    TaskRow {
        project: name.to_string(),
        root: root.to_string(),
        score: scored.map(|(s, _)| rfc3339(s)),
        active: scored.is_some_and(|(s, _)| tasks::active(s, wall)),
        listed: true,
        decided_by: scored.map(|(_, i)| found[i].row()),
        signals: rows.into_iter().map(|(_, r)| r).collect(),
        agents: 0,
        plans: 0,
        waiting: 0,
    }
}

/// An agent's own signal: working now, else its last activity.
fn agent_signal(a: &AgentInfo, wall: f64) -> Option<Found> {
    if a.working || (a.last_activity.is_none() && a.status == "working") {
        return Some(Found::new(SignalKind::Working, wall, false, &a.pane_id));
    }
    let at = a.last_activity.as_deref().and_then(secs)?;
    let mut found = Found::new(SignalKind::LastActivity, at, false, &a.pane_id);
    found.source = a.activity_source.clone();
    Some(found)
}

/// The folder `a` works in: its herdr worktree's path, else its `cwd`
/// (plan 20261116_02, the 2026-12-08 19:42 EST amendment, item 1).
fn folder(a: &AgentInfo) -> Option<&str> {
    a.worktree
        .as_ref()
        .map(|w| w.path.as_str())
        .filter(|p| !p.is_empty())
        .or(a.cwd.as_deref())
}

/// The deepest of `roots` that holds `cwd`.
fn deepest_root<'a>(cwd: &str, roots: &[&'a str]) -> Option<&'a str> {
    roots
        .iter()
        .filter(|r| in_root(cwd, r))
        .max_by_key(|r| r.trim_end_matches('/').len())
        .copied()
}

/// Whether `cwd` is `root` or lies under it.
fn in_root(cwd: &str, root: &str) -> bool {
    let root = root.trim_end_matches('/');
    cwd == root
        || cwd
            .strip_prefix(root)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn secs(ts: &str) -> Option<f64> {
    crate::sessions::children::rfc3339_secs(ts).map(|s| s as f64)
}

fn rfc3339(secs: f64) -> String {
    crate::sessions::agy::format_rfc3339(secs.max(0.0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::Duration;

    /// 2026-12-08T00:00:00Z.
    const NOW: u64 = 1_765_152_000;

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(NOW)
    }

    fn ago(secs: u64) -> String {
        rfc3339((NOW - secs) as f64)
    }

    fn agent(pane: &str, cwd: &str) -> AgentInfo {
        serde_json::from_value(json!({
            "pane_id": pane, "agent": "claude", "status": "idle", "cwd": cwd, "focused": false,
        }))
        .unwrap()
    }

    const DAY: u64 = 86_400;

    /// A working agent in `/w/busy`; an idle project, `/w/idle`, last
    /// active two days ago; `/w/asked`, whose plan's agent asked four
    /// days ago, boosted past the idle one; a stale project, `/w/stale`,
    /// five days quiet; and an agent in `/w/loose`, with no plan.
    fn fixture() -> (Value, Vec<AgentInfo>) {
        let plan = |root: &str, name: &str, updated: u64, agents: Value| {
            json!({
                "path": format!("{root}/docs/design/20261201_01_X_PLAN.md"),
                "updated_at": ago(updated),
                "project": {"root": root, "name": name},
                "agents": agents,
            })
        };
        let overview = json!({"plans": [
            plan("/w/busy", "busy", 10 * DAY, json!([])),
            plan("/w/idle", "idle", 10 * DAY, json!([])),
            plan("/w/asked", "asked", 10 * DAY, json!([
                {"pane_id": "p3", "last_decision": {"decision": "ask", "at": ago(2 * DAY + DAY / 2)}},
            ])),
            plan("/w/stale", "stale", 5 * DAY, json!([])),
        ]});
        let mut busy = agent("p1", "/w/busy/.claude/worktrees/x");
        busy.working = true;
        let mut idle = agent("p2", "/w/idle");
        idle.last_activity = Some(ago(2 * DAY));
        idle.activity_source = Some("message".to_string());
        let mut asked = agent("p3", "/w/asked");
        asked.last_activity = Some(ago(9 * DAY));
        let mut loose = agent("p5", "/w/loose");
        loose.last_activity = Some(ago(DAY));
        let shell: AgentInfo = serde_json::from_value(json!({
            "pane_id": "p6", "agent": "shell", "status": "idle", "cwd": "/w/stale", "focused": false,
        }))
        .unwrap();
        (overview, vec![busy, idle, asked, loose, shell])
    }

    fn closed(_: u64) -> bool {
        false
    }

    #[test]
    fn rows_are_ordered_by_score_with_what_decided_it() {
        let (overview, agents) = fixture();
        let list = build(&overview, &agents, &closed, now(), false);
        let names: Vec<&str> = list.rows.iter().map(|r| r.project.as_str()).collect();
        // The question asked 2.5 days ago, boosted a day, is newer than
        // the idle project's last message 2 days ago; the stale project
        // is past the line and not listed.
        assert_eq!(names, ["busy", "asked", "idle"], "{list:?}");
        let busy = &list.rows[0];
        assert_eq!(busy.decided_by.as_ref().unwrap().kind, SignalKind::Working);
        assert_eq!(busy.decided_by.as_ref().unwrap().from, "p1");
        assert_eq!(busy.agents, 1);
        assert_eq!(busy.plans, 0, "its plan is 10 days old");
        let asked = &list.rows[1];
        let by = asked.decided_by.as_ref().unwrap();
        assert!(by.boosted, "{by:?}");
        assert!(
            matches!(by.kind, SignalKind::Asked | SignalKind::Task),
            "{by:?}"
        );
        assert_eq!(by.at, ago(2 * DAY + DAY / 2));
        assert_eq!(asked.waiting, 1);
        assert_eq!(asked.plans, 1, "its plan waits on the question");
        let idle = &list.rows[2];
        let by = idle.decided_by.as_ref().unwrap();
        assert_eq!(by.kind, SignalKind::LastActivity);
        assert_eq!(by.source.as_deref(), Some("message"));
        assert!(list.rows.iter().all(|r| r.active && r.listed));
        assert_eq!(list.at, rfc3339(NOW as f64));
    }

    #[test]
    fn all_adds_the_stale_project_and_an_unlisted_folder() {
        let (overview, agents) = fixture();
        let list = build(&overview, &agents, &closed, now(), true);
        let names: Vec<(&str, bool, bool)> = list
            .rows
            .iter()
            .map(|r| (r.project.as_str(), r.active, r.listed))
            .collect();
        assert_eq!(
            names,
            [
                ("busy", true, true),
                ("loose", true, false),
                ("asked", true, true),
                ("idle", true, true),
                ("stale", false, true),
            ],
            "{list:?}"
        );
        // The shell in the stale project is no agent of it.
        assert_eq!(list.rows[4].agents, 0);
        assert_eq!(list.rows[4].root, "/w/stale");
    }

    #[test]
    fn an_open_continue_is_a_task_and_a_closed_one_is_not() {
        let overview = json!({"plans": [{
            "path": "/w/a/docs/design/P_PLAN.md",
            "updated_at": ago(10 * DAY),
            "project": {"root": "/w/a", "name": "a"},
            "agents": [{"pane_id": "p1", "last_decision":
                {"decision": "continue", "at": ago(3 * DAY + 60), "confirm_id": 7}}],
        }]});
        let open = |id: u64| id == 7;
        let list = build(&overview, &[], &open, now(), false);
        let by = list.rows[0].decided_by.as_ref().unwrap();
        assert_eq!(by.kind, SignalKind::Task);
        assert_eq!(by.from, "docs/design/P_PLAN.md");
        assert_eq!(list.rows[0].waiting, 1);
        assert!(build(&overview, &[], &closed, now(), false).rows.is_empty());
    }

    #[test]
    fn a_plans_linked_agents_count_for_it() {
        let plan = |name: &str, pane: &str| {
            json!({
                "path": format!("/w/a/docs/design/{name}_PLAN.md"),
                "updated_at": ago(10 * DAY),
                "project": {"root": "/w/a", "name": "a"},
                "agents": [{"pane_id": pane}],
            })
        };
        let overview =
            json!({"plans": [plan("BUILT", "p1"), plan("RECENT", "p2"), plan("OLD", "p3")]});
        let mut built = agent("p1", "/w/a");
        built.working = true;
        let mut recent = agent("p2", "/w/a");
        recent.last_activity = Some(ago(DAY));
        let mut old = agent("p3", "/w/a");
        old.last_activity = Some(ago(4 * DAY));
        let list = build(
            &overview,
            &[built, recent, old.clone()],
            &closed,
            now(),
            false,
        );
        assert_eq!(list.rows[0].plans, 2, "{list:?}");
        old.working = true;
        let agents = [old];
        let list = build(&overview, &agents, &closed, now(), false);
        assert_eq!(list.rows[0].plans, 1, "{list:?}");
    }

    /// The tasks CLI plan's step 4 cross-check: the order the app's
    /// Active tasks test expects for the same shared fixture.
    #[test]
    fn the_shared_fixture_is_in_its_order() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../tests/fixtures/tasks_order.json")).unwrap();
        let agents: Vec<AgentInfo> = serde_json::from_value(fixture["agents"].clone()).unwrap();
        let wall = secs(fixture["wall"].as_str().unwrap()).unwrap() as u64;
        let now = UNIX_EPOCH + Duration::from_secs(wall);
        let list = build(&fixture["overview"], &agents, &closed, now, false);
        let roots: Vec<&str> = list.rows.iter().map(|r| r.root.as_str()).collect();
        let order: Vec<&str> = fixture["order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        assert_eq!(roots, order, "{list:?}");
    }

    #[test]
    fn nothing_known_is_an_empty_list() {
        let list = build(&Value::Null, &[], &closed, now(), true);
        assert!(list.rows.is_empty());
    }
}
