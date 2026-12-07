//! The Active tasks view's data (docs/design/20261112_03_ACTIVE_PLANS_HOME_VIEW_PLAN.md,
//! 2.2, with its amendments): which plan each pane is on, and why; the
//! `overview` call and its notification, at most one per [`COALESCE`].
//!
//! A link only places a pane in the view; the policy acts on its own
//! match and a task's plan only (the plan policy agent plan, 2.3).

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value, json};

use super::plans::PlanDoc;
use super::store::Task;
use crate::plugins::planning::reader::Question;

/// At most one `overview` notification per this long; the latest wins.
pub const COALESCE: Duration = Duration::from_millis(500);
/// The prompt that matches a turn to a plan.
pub const PLAN_MATCH: &str = "plan_match";

/// An agent pane, as the daemon lists it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentPane {
    pub pane_id: String,
    /// Lowercased; `shell` for none.
    pub agent: String,
    pub cwd: Option<String>,
    /// Its herdr worktree's path, branch and label, when it is in one.
    pub worktree: Option<(String, Option<String>, Option<String>)>,
}

/// What the plugin knows of a plan, for rows it builds without reading.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PlanSeen {
    pub root: String,
    pub title: String,
    pub status: String,
    pub steps_total: usize,
    /// Its open questions no amendment answered (plan 20261113_02).
    pub open_questions: usize,
    /// The first [`QUESTIONS_MAX`] of them, in order (plan 20261206_03,
    /// 3.2 A).
    pub questions: Vec<SeenQuestion>,
    /// When it last changed, minutes since 1970, UTC (plan 20261116_02,
    /// 2.3 item 1).
    pub updated: Option<i64>,
}

impl PlanSeen {
    pub fn of(root: &str, plan: &PlanDoc) -> PlanSeen {
        let open: Vec<Question> = crate::plugins::planning::reader::questions_of_text(&plan.text)
            .map(|q| {
                q.items
                    .into_iter()
                    .filter(|i| i.answered.is_none())
                    .collect()
            })
            .unwrap_or_default();
        PlanSeen {
            root: root.to_string(),
            title: plan.title.clone(),
            status: plan.status.clone(),
            steps_total: plan.steps.len(),
            open_questions: open.len(),
            questions: open
                .iter()
                .take(QUESTIONS_MAX)
                .map(SeenQuestion::of)
                .collect(),
            updated: plan.updated,
        }
    }

    /// Whether it is closed (the 2026-11-13 11:58 EST amendment, item 2):
    /// no pane shows under it.
    fn closed(&self) -> bool {
        super::plans::is_closed(&self.status)
    }

    /// Its status's base: "Superseded" of "Superseded (by x)".
    fn base(&self) -> String {
        crate::plugins::planning::reader::split_status(&self.status).0
    }

    /// Whether it never has a row (plan 20261116_02, 2.3 item 2): a
    /// Superseded or Consolidated plan.
    fn excluded(&self) -> bool {
        HISTORY_EXCLUDED.contains(&self.base().as_str())
    }
}

/// The most open questions a plan row carries (plan 20261206_03, 3.2 A);
/// `open_questions` still counts them all.
pub const QUESTIONS_MAX: usize = 12;
/// The most characters of a question's text on a plan row, `…` included.
pub const QUESTION_TEXT_MAX: usize = 240;

/// One unanswered open question, as a plan row carries it (plan
/// 20261206_03, 3.2 A).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SeenQuestion {
    pub n: u32,
    /// The `**…**` it opens with, as the planning reader gives it.
    pub lead: Option<String>,
    /// Its text without the lead, on one line, at most
    /// [`QUESTION_TEXT_MAX`] characters, cut at a word with `…`.
    pub text: String,
    /// Whether it has a recommendation.
    pub recommended: bool,
}

impl SeenQuestion {
    pub fn of(q: &Question) -> SeenQuestion {
        let rest = match &q.lead {
            Some(lead) => q
                .text
                .strip_prefix(&format!("**{lead}**"))
                .unwrap_or(&q.text),
            None => &q.text,
        };
        let folded = rest.split_whitespace().collect::<Vec<_>>().join(" ");
        SeenQuestion {
            n: q.n,
            lead: q.lead.clone(),
            text: cut_at_word(&folded, QUESTION_TEXT_MAX),
            recommended: q.recommendation.is_some(),
        }
    }

    fn json(&self) -> Value {
        json!({
            "n": self.n,
            "lead": self.lead,
            "text": self.text,
            "recommended": self.recommended,
        })
    }
}

/// `s`, on one line, cut to at most `max` characters, `…` included, at
/// the last space that fits; within a word only when one word fills it.
fn cut_at_word(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let keep = max.saturating_sub(1);
    let end = s.char_indices().nth(keep).map_or(s.len(), |(i, _)| i);
    let head = &s[..end];
    let head = match head.rfind(' ') {
        Some(at) if at > 0 => &head[..at],
        _ => head,
    };
    format!("{}…", head.trim_end())
}

/// The most plans of one project the overview sends besides those In
/// implementation or with a task (plan 20261116_02, 2.3 with its
/// 2026-12-06 20:50 EST amendment, item 2).
pub const PLANS_PER_PROJECT: usize = 5;

/// The statuses whose plans never have a row (2.3 item 2).
pub const HISTORY_EXCLUDED: [&str; 2] = ["Superseded", "Consolidated"];

/// One plan the overview may send, for [`kept`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub path: String,
    /// Its project's root; empty when unknown.
    pub root: String,
    /// In implementation, or with a task: always sent.
    pub always: bool,
    /// When it last changed, minutes since 1970; `None` sorts oldest.
    pub updated: Option<i64>,
}

/// The plans the overview sends (plan 20261116_02, 2.3 with its 20:50
/// EST amendment, item 2): per project root, every plan In implementation
/// or with a task, then of the rest the newest, a missing time oldest,
/// ties by path descending, up to [`PLANS_PER_PROJECT`] in all. The
/// three-day rule is the app's, at its own clock: a plan kept here but
/// untouched for three days is sent, and the app hides it.
pub fn kept(candidates: &[Candidate]) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut roots: Vec<&str> = candidates.iter().map(|c| c.root.as_str()).collect();
    roots.sort();
    roots.dedup();
    for root in roots {
        let here = candidates.iter().filter(|c| c.root == root);
        let always: Vec<&Candidate> = here.clone().filter(|c| c.always).collect();
        let mut rest: Vec<&Candidate> = here.filter(|c| !c.always).collect();
        rest.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| b.path.cmp(&a.path)));
        let places = PLANS_PER_PROJECT.saturating_sub(always.len());
        out.extend(always.iter().map(|c| c.path.clone()));
        out.extend(rest.iter().take(places).map(|c| c.path.clone()));
    }
    out
}

/// A project's row fields: its root and its folder's name.
fn project_of(root: &str) -> Value {
    let name = root
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(root);
    json!({ "root": root, "name": name })
}

/// One pane's link to a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    pub path: String,
    /// `goal`, `pinned`, `reply_path`, `summary_title`, `worktree_branch`
    /// or `gemini`: an open set.
    pub linked_by: &'static str,
    pub worktree: Option<String>,
}

/// The plan a `plan/<YYYYMMDD_NN>` branch was made for, among `plans`.
pub fn plan_of_branch<'a>(branch: &str, plans: &'a [PlanDoc]) -> Option<&'a PlanDoc> {
    let id = branch
        .strip_prefix("refs/heads/")
        .unwrap_or(branch)
        .strip_prefix("plan/")?;
    if id.len() != 11 {
        return None;
    }
    plans.iter().find(|p| p.base.starts_with(id))
}

/// The `plan_match` prompt for one turn and the active plans, or why
/// not.
pub fn match_prompt(
    shown: &str,
    reply: &str,
    summary: &str,
    plans: &[&PlanDoc],
) -> Result<(String, String), String> {
    let (prompts, _) = crate::prompts::Prompts::shipped();
    let prompt = prompts
        .get(PLAN_MATCH)
        .ok_or_else(|| format!("the prompt `{PLAN_MATCH}` did not load"))?;
    let list: Vec<String> = plans
        .iter()
        .map(|p| format!("- {}: {}", p.path, p.title))
        .collect();
    let values: BTreeMap<&str, String> = [
        ("plans", list.join("\n")),
        ("agent", shown.to_string()),
        ("reply", crate::sessions::cut(reply, 6000)),
        ("summary", summary.to_string()),
    ]
    .into_iter()
    .collect();
    let system = prompt.fill(&prompt.system, &values)?;
    let user = prompt.fill(prompt.user.as_deref().ok_or("no `user`")?, &values)?;
    Ok((system, user))
}

/// The path `plan_match` answered, when it is one of `plans`.
pub fn read_match(answer: &str, plans: &[&PlanDoc]) -> Option<String> {
    let start = answer.find('{')?;
    let end = answer.rfind('}')?;
    let value: Value = serde_json::from_str(answer.get(start..=end)?).ok()?;
    let path = value.get("plan")?.as_str()?;
    plans
        .iter()
        .find(|p| p.path == path)
        .map(|p| p.path.clone())
}

/// What `overview` answers and notifies (2.2 item 1, with the 23:23 EST
/// amendment's tasks).
pub struct Inputs<'a> {
    pub paused: bool,
    pub panes: &'a [AgentPane],
    pub links: &'a BTreeMap<String, Link>,
    pub decisions: &'a BTreeMap<String, Value>,
    pub plans: &'a BTreeMap<String, PlanSeen>,
    pub steps: &'a BTreeMap<String, u32>,
    pub tasks: &'a [Task],
}

pub fn build(i: &Inputs) -> Value {
    let mut groups: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
    let mut unlinked = Vec::new();
    let known = |pane: &str| i.panes.is_empty() || i.panes.iter().any(|p| p.pane_id == pane);
    // A link to a plan that has since closed places no pane (the
    // 2026-11-13 11:58 EST amendment, item 2).
    let open_link = |pane: &str| {
        i.links
            .get(pane)
            .is_some_and(|l| !i.plans.get(&l.path).is_some_and(PlanSeen::closed))
    };
    // Every plan that may have a row (plan 20261116_02, 2.3): each of the
    // projects' plans but a Superseded or Consolidated one, each task's
    // plan, and each plan a pane is linked to.
    for (pane, link) in i.links {
        if known(pane) && open_link(pane) {
            groups.entry(link.path.as_str()).or_default();
        }
    }
    for t in i.tasks {
        if i.plans.get(&t.path).is_none_or(|s| !s.excluded()) {
            groups.entry(t.path.as_str()).or_default();
        }
    }
    for (path, seen) in i.plans {
        if !seen.excluded() {
            groups.entry(path.as_str()).or_default();
        }
    }
    let task_of = |path: &str| i.tasks.iter().find(|t| t.path == path);
    let candidates: Vec<Candidate> = groups
        .keys()
        .map(|&path| {
            let seen = i.plans.get(path);
            let task = task_of(path);
            Candidate {
                path: path.to_string(),
                root: seen
                    .map(|s| s.root.clone())
                    .or_else(|| task.map(|t| t.project_root.clone()))
                    .unwrap_or_default(),
                always: task.is_some() || seen.is_some_and(|s| s.base() == "In implementation"),
                updated: seen.and_then(|s| s.updated),
            }
        })
        .collect();
    let kept = kept(&candidates);
    groups.retain(|path, _| kept.contains(*path));
    // Each pane under its plan's row; one whose plan has no row is on no
    // plan.
    for (pane, link) in i.links {
        if !known(pane) || !open_link(pane) {
            continue;
        }
        let Some(agents) = groups.get_mut(link.path.as_str()) else {
            continue;
        };
        let listed = i.panes.iter().find(|p| &p.pane_id == pane);
        let worktree = listed
            .and_then(|p| p.worktree.clone())
            .map(|(path, branch, label)| json!({"path": path, "branch": branch, "label": label}))
            .or_else(|| link.worktree.as_ref().map(|p| json!({"path": p})));
        let mut agent = json!({ "pane_id": pane, "linked_by": link.linked_by });
        if let Some(w) = worktree {
            agent["worktree"] = w;
        }
        if let Some(d) = i.decisions.get(pane) {
            agent["last_decision"] = d.clone();
        }
        agents.push(agent);
    }
    let placed = |pane: &str| {
        open_link(pane)
            && i.links
                .get(pane)
                .is_some_and(|l| groups.contains_key(l.path.as_str()))
    };
    for p in i.panes {
        if p.agent != crate::config::SHELL_AGENT && !placed(&p.pane_id) {
            unlinked.push(json!(p.pane_id));
        }
    }
    let mut plans: Vec<Value> = groups
        .iter()
        .rev()
        .map(|(path, agents)| {
            let seen = i.plans.get(*path);
            let task = task_of(path);
            let mut row = json!({
                "path": path,
                "title": seen.map(|s| s.title.clone()),
                "status": seen.map(|s| s.status.clone()),
                "armed": task.is_some_and(|t| t.armed),
                "approved": task.is_some_and(|t| t.armed),
                "task": task.is_some(),
                "autocontinue": task.is_some_and(|t| t.autocontinue),
                "agents": agents,
            });
            if let Some(s) = seen {
                row["steps_total"] = json!(s.steps_total);
                row["project"] = project_of(&s.root);
                row["open_questions"] = json!(s.open_questions);
                if !s.questions.is_empty() {
                    row["questions"] =
                        Value::Array(s.questions.iter().map(SeenQuestion::json).collect());
                }
                if let Some(m) = s.updated {
                    row["updated_at"] =
                        json!(crate::plugins::planning::reader::rfc3339_of_minutes(m));
                }
            } else if let Some(t) = task {
                row["project"] = project_of(&t.project_root);
            }
            if let Some(n) = i.steps.get(*path) {
                row["current_step"] = json!(n);
            }
            row
        })
        .collect();
    // Tasks first, then the rest, each newest path first.
    plans.sort_by_key(|r| !r["task"].as_bool().unwrap_or(false));
    json!({ "plans": plans, "unlinked": unlinked, "paused": i.paused })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(path: &str, title: &str) -> PlanDoc {
        super::super::plans::parse(
            path,
            &format!("---\ntitle: {title}\nstatus: Draft\n---\n"),
            b"x",
        )
    }

    #[test]
    fn branches_and_matches() {
        let plans = vec![
            plan("docs/design/20261112_02_A_PLAN.md", "A plan"),
            plan("docs/design/20261112_03_B_PLAN.md", "B plan"),
        ];
        assert_eq!(
            plan_of_branch("refs/heads/plan/20261112_03", &plans)
                .unwrap()
                .path,
            "docs/design/20261112_03_B_PLAN.md"
        );
        assert!(plan_of_branch("plan/20261112_09", &plans).is_none());
        assert!(plan_of_branch("main", &plans).is_none());
        let refs: Vec<&PlanDoc> = plans.iter().collect();
        assert_eq!(
            read_match(
                "{\"plan\": \"docs/design/20261112_02_A_PLAN.md\", \"matched\": \"A plan\"}",
                &refs
            )
            .as_deref(),
            Some("docs/design/20261112_02_A_PLAN.md")
        );
        assert_eq!(
            read_match("{\"plan\": \"docs/design/x.md\"}", &refs),
            None,
            "not listed"
        );
        assert_eq!(read_match("{\"plan\": null}", &refs), None);
        assert_eq!(read_match("nothing", &refs), None);
        let (system, user) = match_prompt("Claude", "Did step 2.", "Step two.", &refs).unwrap();
        assert!(system.contains("\"plan\""));
        assert!(
            user.contains("- docs/design/20261112_02_A_PLAN.md: A plan"),
            "{user}"
        );
    }

    /// The shared fixture's clock, minutes since 1970: noon UTC,
    /// 2026-12-06, as flankr-companion's `place_plans` tests have it.
    const NOW_MIN: i64 = 29_942_640;

    fn seen(root: &str, status: &str, days: Option<i64>) -> PlanSeen {
        PlanSeen {
            root: root.into(),
            title: "T".into(),
            status: status.into(),
            updated: days.map(|d| NOW_MIN - d * 1440),
            ..PlanSeen::default()
        }
    }

    fn task(root: &str, path: &str) -> Task {
        serde_json::from_value(json!({
            "project_root": root, "path": path, "hash": "h", "by": "owner",
            "at": "2026-11-01T00:00:00Z"
        }))
        .unwrap()
    }

    /// The fixture flankr-companion's
    /// `the_shared_fixture_keeps_the_same_plans` places: per project, the
    /// plans In implementation or with a task, then the newest of the
    /// rest up to five in all, the Superseded and Consolidated out.
    fn shared() -> (BTreeMap<String, PlanSeen>, Vec<Task>) {
        let mut plans = BTreeMap::new();
        for (path, days) in [
            ("a1", 0),
            ("a2", 1),
            ("a3", 4),
            ("a4", 5),
            ("a5", 6),
            ("a6", 7),
        ] {
            plans.insert(path.to_string(), seen("/r/a", "Draft", Some(days)));
        }
        plans.insert("impl".into(), seen("/r/a", "In implementation", Some(40)));
        plans.insert("task".into(), seen("/r/a", "Draft", Some(30)));
        plans.insert("sup".into(), seen("/r/a", "Superseded (by a1)", Some(0)));
        plans.insert("con".into(), seen("/r/a", "Consolidated (by a1)", Some(0)));
        plans.insert("none".into(), seen("/r/a", "Draft", None));
        plans.insert("b1".into(), seen("/r/b", "Implemented", Some(10)));
        plans.insert("b2".into(), seen("/r/b", "Draft", Some(0)));
        (plans, vec![task("/r/a", "task")])
    }

    fn sent(o: &Value) -> Vec<String> {
        let mut paths: Vec<String> = o["plans"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["path"].as_str().unwrap().to_string())
            .collect();
        paths.sort();
        paths
    }

    /// Plan 20261116_02, 2.3 with its 2026-12-06 20:50 EST amendment: the
    /// overview sends what `place_plans` keeps (shown and stale) for the
    /// same fixture; In implementation and the task's plan however old,
    /// the newest of the rest up to five, each project on its own, with
    /// `updated_at`; the stale ones the app hides.
    #[test]
    fn the_shared_fixture_sends_the_plans_place_plans_keeps() {
        let (plans, tasks) = shared();
        let o = build(&Inputs {
            paused: false,
            panes: &[],
            links: &BTreeMap::new(),
            decisions: &BTreeMap::new(),
            plans: &plans,
            steps: &BTreeMap::new(),
            tasks: &tasks,
        });
        assert_eq!(sent(&o), ["a1", "a2", "a3", "b1", "b2", "impl", "task"]);
        let row = |path: &str| {
            o["plans"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["path"] == path)
                .unwrap()
                .clone()
        };
        assert_eq!(row("a1")["updated_at"], "2026-12-06T12:00:00Z");
        assert_eq!(row("impl")["updated_at"], "2026-10-27T12:00:00Z");
        assert_eq!(row("task")["task"], true);
        assert_eq!(o["plans"][0]["path"], "task", "tasks first");
        // Six always-sent plans: all of them, and no other.
        let mut busy = BTreeMap::new();
        let mut tasks = Vec::new();
        for n in 1..=6 {
            let path = format!("t{n}");
            busy.insert(path.clone(), seen("/r/a", "Draft", Some(30)));
            tasks.push(task("/r/a", &path));
        }
        busy.insert("fresh".into(), seen("/r/a", "Draft", Some(0)));
        let o = build(&Inputs {
            paused: false,
            panes: &[],
            links: &BTreeMap::new(),
            decisions: &BTreeMap::new(),
            plans: &busy,
            steps: &BTreeMap::new(),
            tasks: &tasks,
        });
        assert_eq!(sent(&o), ["t1", "t2", "t3", "t4", "t5", "t6"]);
    }

    /// 2.3 item 5: a pane stays under its plan while the plan is sent; a
    /// pane linked to a plan past the five, or to a closed one, is on no
    /// plan.
    #[test]
    fn panes_follow_their_plans_rows() {
        let (plans, tasks) = shared();
        let link = |path: &str| Link {
            path: path.into(),
            linked_by: "pinned",
            worktree: None,
        };
        let links: BTreeMap<String, Link> = [
            ("p1".to_string(), link("a1")),
            ("p2".to_string(), link("impl")),
            ("p3".to_string(), link("a6")),
            ("p4".to_string(), link("sup")),
        ]
        .into_iter()
        .collect();
        let panes: Vec<AgentPane> = ["p1", "p2", "p3", "p4"]
            .iter()
            .map(|p| AgentPane {
                pane_id: p.to_string(),
                agent: "claude".into(),
                ..AgentPane::default()
            })
            .collect();
        let o = build(&Inputs {
            paused: false,
            panes: &panes,
            links: &links,
            decisions: &BTreeMap::new(),
            plans: &plans,
            steps: &BTreeMap::new(),
            tasks: &tasks,
        });
        let agents = |path: &str| -> Vec<String> {
            o["plans"]
                .as_array()
                .unwrap()
                .iter()
                .find(|p| p["path"] == path)
                .unwrap()["agents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| a["pane_id"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(agents("a1"), ["p1"]);
        assert_eq!(agents("impl"), ["p2"]);
        assert_eq!(o["unlinked"], json!(["p3", "p4"]));
        assert!(!sent(&o).contains(&"a6".to_string()));
    }
}
