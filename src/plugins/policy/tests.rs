//! The plan policy plugin with fakes only: a temporary project, a fake
//! lookup and fake daemon services. No herdr, no Gemini.

use std::path::Path;
use std::sync::Arc;

use serde_json::json;

use super::*;
use crate::core::principal::Principal;
use crate::plugins::ctx::tests::{FakeLookup, patterns};
use crate::plugins::ctx::{Commands, CtxParts};

pub(super) fn owner() -> Principal {
    Principal {
        id: "paired:phone".into(),
        agents: None,
        can_approve: true,
    }
}

pub(super) async fn ctx_as(root: &Path, principal: Principal, config: toml::Table) -> PluginCtx {
    PluginCtx::build(CtxParts {
        ns: NS,
        principal,
        pane: Some("w1:p1".into()),
        lookup: Arc::new(FakeLookup(vec![(
            "w1:p1".into(),
            "claude".into(),
            root.display().to_string(),
        )])),
        read: patterns(&["*.md", "docs/**/*.md"]),
        plugin_read: patterns(&READ),
        commands: Commands::default(),
        config,
        notifier: None,
    })
    .await
}

#[test]
fn settings_and_their_defaults() {
    let s = Settings::of(&toml::Table::new());
    assert_eq!(s, Settings::default());
    assert!(s.agents.is_empty(), "drives nothing by default");
    assert_eq!(s.continue_command, "continue");
    assert_eq!((s.max_continues, s.quiet_secs), (3, 15));
    let t: toml::Table = toml::from_str(
        "agents = [\"Claude\"]\ncontinue_command = \"go on\"\nmax_continues = 5\nquiet_secs = 0\nconfirm = \"agent\"",
    )
    .unwrap();
    let s = Settings::of(&t);
    assert!(s.drives("claude"));
    assert!(!s.drives("codex"));
    assert_eq!(s.continue_command, "go on");
    assert_eq!((s.max_continues, s.quiet_secs), (5, 0));
    let bad: toml::Table =
        toml::from_str("agents = \"claude\"\nmax_continues = -1\nquiet_secs = \"x\"").unwrap();
    assert_eq!(Settings::of(&bad), Settings::default());
}

#[tokio::test]
async fn state_and_pause() {
    let dir = tempfile::tempdir().unwrap();
    let p = PlanPolicy::new();
    let c = ctx_as(dir.path(), owner(), toml::Table::new()).await;
    assert_eq!(
        p.call("state", json!({}), &c).await.unwrap(),
        json!({"paused": false, "sessions": []})
    );
    assert_eq!(
        p.call("pause", json!({"paused": true}), &c).await.unwrap(),
        json!({"paused": true})
    );
    assert!(p.paused());
    assert_eq!(
        p.call("state", json!({}), &c).await.unwrap()["paused"],
        true
    );
    assert!(p.call("pause", json!({}), &c).await.is_err());
    // A device that may not approve cannot pause.
    let other = ctx_as(dir.path(), Principal::local("t"), toml::Table::new()).await;
    let e = p
        .call("pause", json!({"paused": false}), &other)
        .await
        .unwrap_err();
    assert_eq!(e.code, wire::NOT_PERMITTED);
    assert!(p.paused());
    assert_eq!(
        p.call("nope", json!({}), &c).await.unwrap_err().code,
        wire::METHOD_NOT_FOUND
    );
}

/// The daemon's services, faked: a state folder and the notifications
/// sent.
#[derive(Default)]
pub(super) struct Fake {
    pub(super) state: Option<std::path::PathBuf>,
    pub(super) notes: std::sync::Mutex<Vec<(String, serde_json::Value)>>,
    /// The open choice question, if any.
    pub(super) choice: std::sync::Mutex<Option<String>>,
    /// The reply's pending question, if any.
    pub(super) question: std::sync::Mutex<Option<String>>,
    /// The scripted model: each call takes the first answer; none left is
    /// an error.
    pub(super) answers: std::sync::Mutex<std::collections::VecDeque<String>>,
    /// The user messages it was sent.
    pub(super) asked: std::sync::Mutex<Vec<String>>,
    /// A real broker over a recording sink, and the `[[agents]]`.
    pub(super) broker: Option<Arc<crate::core::confirm::Broker>>,
    pub(super) agents: Vec<crate::config::AgentConfig>,
    /// The worktrees asked for: (pane, branch).
    pub(super) worktrees: std::sync::Mutex<Vec<(String, String)>>,
    /// The panes herdr shows.
    pub(super) panes: Vec<overview::AgentPane>,
    /// The Claude Code goal set in every pane, if any.
    pub(super) goal: std::sync::Mutex<Option<String>>,
}

/// What an approved confirmation sent: (pane, command).
#[derive(Default)]
pub(super) struct Sink(pub(super) std::sync::Mutex<Vec<(String, String)>>);

#[async_trait::async_trait]
impl crate::core::confirm::CommandSink for Sink {
    async fn send(&self, pane_id: &str, command: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap()
            .push((pane_id.to_string(), command.to_string()));
        Ok(())
    }
}

impl Fake {
    pub(super) fn answer(&self, text: &str) {
        self.answers.lock().unwrap().push_back(text.to_string());
    }
}

impl Fake {
    pub(super) fn notes(&self, method: &str) -> Vec<serde_json::Value> {
        self.notes
            .lock()
            .unwrap()
            .iter()
            .filter(|(m, _)| m == method)
            .map(|(_, p)| p.clone())
            .collect()
    }
}

#[async_trait::async_trait]
impl Services for Fake {
    fn state_dir(&self) -> Option<std::path::PathBuf> {
        self.state.clone()
    }
    fn notify_all(&self, method: &str, params: serde_json::Value) {
        self.notes
            .lock()
            .unwrap()
            .push((method.to_string(), params));
    }
    fn pending_question(&self, _pane_id: &str) -> Option<String> {
        self.question.lock().unwrap().clone()
    }
    async fn open_choice(&self, _pane_id: &str) -> Option<String> {
        self.choice.lock().unwrap().clone()
    }
    async fn goal(&self, _pane_id: &str) -> Option<String> {
        self.goal.lock().unwrap().clone()
    }
    fn agents(&self) -> Vec<crate::config::AgentConfig> {
        self.agents.clone()
    }
    fn request_confirmation(
        &self,
        principal: &Principal,
        pane_id: &str,
        agent: &str,
        command: &str,
    ) -> Result<(u64, tokio::sync::oneshot::Receiver<&'static str>), String> {
        use crate::core::confirm::{ConfirmEvent, Lifetime, Outcome};
        let broker = self.broker.as_ref().ok_or("no broker")?;
        let mut events = broker.subscribe();
        let id = broker
            .request(principal, pane_id, agent, command, None, Lifetime::Standing)
            .map_err(|e| e.to_string())?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            while let Ok(event) = events.recv().await {
                if let ConfirmEvent::Resolved { view, outcome, .. } = event
                    && view.confirm_id == id
                    && outcome != Outcome::Approved
                {
                    let _ = tx.send(outcome.as_str());
                    return;
                }
            }
        });
        Ok((id, rx))
    }
    fn cancel_confirmation(&self, principal: &Principal, confirm_id: u64) {
        if let Some(broker) = &self.broker {
            let _ = broker.cancel(principal, confirm_id);
        }
    }
    async fn agent_panes(&self) -> Vec<overview::AgentPane> {
        self.panes.clone()
    }
    async fn worktree_create(&self, pane_id: &str, branch: &str) -> Result<String, String> {
        self.worktrees
            .lock()
            .unwrap()
            .push((pane_id.to_string(), branch.to_string()));
        Ok(format!("/wt/{branch}"))
    }
    async fn judge(&self, _system: &str, user: &str) -> Result<String, String> {
        self.asked.lock().unwrap().push(user.to_string());
        self.answers
            .lock()
            .unwrap()
            .pop_front()
            .ok_or_else(|| "no answer scripted".to_string())
    }
}

pub(super) const PLAN_PATH: &str = "docs/design/20261112_02_A_PLAN.md";

pub(super) fn plan_text(status: &str) -> String {
    format!(
        "---\ntitle: A sample plan\ndate: 2026-11-12\nstatus: {status}\n---\n\n## 3. Steps\n\n1. **First.** Words.\n   **Done when:** one works.\n2. **Second.** Words.\n   **Done when:** two works.\n3. **Third.** Words.\n   **Done when:** three works.\n4. **Fourth.** Words.\n   **Done when:** four works.\n5. **Fifth.** Words.\n   **Done when:** five works.\n"
    )
}

/// A project with one plan, a state folder, and the plugin over fakes.
pub(super) struct Env {
    pub(super) _dir: tempfile::TempDir,
    pub(super) root: std::path::PathBuf,
    pub(super) fake: Arc<Fake>,
    pub(super) policy: PlanPolicy,
}

pub(super) fn env_with(fake: impl FnOnce(std::path::PathBuf) -> Fake) -> Env {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("proj");
    std::fs::create_dir_all(root.join("docs/design")).unwrap();
    std::fs::write(root.join(PLAN_PATH), plan_text("Draft")).unwrap();
    std::fs::write(
        root.join("docs/design/20261111_01_OLD_PLAN.md"),
        "---\ntitle: Old\nstatus: Implemented\n---\n",
    )
    .unwrap();
    std::fs::write(root.join("docs/design/20261111_02_A_SPEC.md"), "---\n---\n").unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    let fake = Arc::new(fake(dir.path().join("state")));
    let policy = PlanPolicy::with_services(fake.clone());
    Env {
        _dir: dir,
        root,
        fake,
        policy,
    }
}

pub(super) fn env() -> Env {
    env_with(|state| Fake {
        state: Some(state),
        ..Fake::default()
    })
}

#[tokio::test]
async fn build_arms_a_plan_and_the_task_calls_change_it() {
    let e = env();
    let c = ctx_as(&e.root, owner(), toml::Table::new()).await;
    let plans = e.policy.call("plans", json!({}), &c).await.unwrap();
    let rows = plans["plans"].as_array().unwrap();
    let paths: Vec<&str> = rows.iter().map(|r| r["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        [PLAN_PATH, "docs/design/20261111_01_OLD_PLAN.md"],
        "plans only, newest first"
    );
    assert_eq!(rows[0]["armed"], false);
    assert_eq!(rows[0]["steps"].as_array().unwrap().len(), 5);
    assert_eq!(rows[0]["steps"][0], json!({"n": 1, "title": "First"}));
    assert_eq!(rows[1]["status_allows"], false);

    // Autocontinue needs Build first.
    let err = e
        .policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, NO_TASK);

    let row = e
        .policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    assert_eq!(row["armed"], true);
    assert_eq!(row["autocontinue"], false, "Build alone sends nothing");
    assert_eq!(row["pane_id"], "w1:p1");
    assert_eq!(row["approved_by"], "paired:phone");
    assert_eq!(row["changed_since_approval"], false);
    assert_eq!(row["existing"], false, "a new task");
    let mut told = row.clone();
    told.as_object_mut().unwrap().remove("existing");
    assert_eq!(e.fake.notes("approval"), std::slice::from_ref(&told));

    let row = e
        .policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(row["autocontinue"], true);
    assert!(row["started_at"].is_string());

    // Any edit to the plan shows as a change since it was armed.
    std::fs::write(
        e.root.join(PLAN_PATH),
        format!(
            "{}\n## Amendment — 2026-11-12 23:00 EST: more\n",
            plan_text("Draft")
        ),
    )
    .unwrap();
    let plans = e.policy.call("plans", json!({}), &c).await.unwrap();
    assert_eq!(plans["plans"][0]["changed_since_approval"], true);
    assert_eq!(plans["plans"][0]["armed"], true);
    // Switching autocontinue on again takes the plan as it now is.
    let row = e
        .policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(row["changed_since_approval"], false);

    let row = e
        .policy
        .call("task_disable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(
        (row["armed"].clone(), row["autocontinue"].clone()),
        (json!(true), json!(false))
    );
    let row = e
        .policy
        .call("task_remove", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(row["armed"], false, "removing the task disarms the plan");
    assert_eq!(e.fake.notes("approval").len(), 5);

    // A status that does not allow work: armed, but no autocontinue.
    e.policy
        .call(
            "build",
            json!({"path": "docs/design/20261111_01_OLD_PLAN.md"}),
            &c,
        )
        .await
        .unwrap();
    let err = e
        .policy
        .call(
            "task_enable",
            json!({"path": "docs/design/20261111_01_OLD_PLAN.md"}),
            &c,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, NO_TASK);

    for bad in [
        json!({}),
        json!({"path": "README.md"}),
        json!({"path": "docs/design/20261111_02_A_SPEC.md"}),
    ] {
        let err = e.policy.call("build", bad.clone(), &c).await.unwrap_err();
        assert_eq!(
            err.code,
            libflankr_proto::envelope::codes::INVALID_PARAMS,
            "{bad}"
        );
    }
    let err = e
        .policy
        .call(
            "build",
            json!({"path": "docs/design/20261101_01_NONE_PLAN.md"}),
            &c,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, NO_PLAN);
}

#[tokio::test]
async fn only_a_principal_that_may_approve_changes_tasks() {
    let e = env();
    let c = ctx_as(&e.root, Principal::local("t"), toml::Table::new()).await;
    for method in ["build", "task_enable", "task_disable", "task_remove"] {
        let err = e
            .policy
            .call(method, json!({"path": PLAN_PATH}), &c)
            .await
            .unwrap_err();
        assert_eq!(err.code, wire::NOT_PERMITTED, "{method}");
    }
    // It may still read them.
    let plans = e.policy.call("plans", json!({}), &c).await.unwrap();
    assert_eq!(plans["plans"][0]["armed"], false);
    assert!(e.fake.notes("approval").is_empty());
    // Without the daemon's state folder nothing is kept.
    let bare = PlanPolicy::new();
    let c = ctx_as(&e.root, owner(), toml::Table::new()).await;
    assert_eq!(
        bare.call("build", json!({"path": PLAN_PATH}), &c)
            .await
            .unwrap_err()
            .code,
        NO_STORE
    );
}

/// The policy's settings for the tests: Claude driven, no quiet time.
pub(super) fn on() -> toml::Table {
    toml::from_str("agents = [\"claude\"]\nquiet_secs = 0\n").unwrap()
}

/// A Finished card's summary from `w1:p1`.
pub(super) fn card(serial: u64, reply: &str, spoken: &str) -> CardSummaryEvent {
    CardSummaryEvent {
        pane: crate::sessions::hub::PaneOf {
            pane_id: "w1:p1".into(),
            agent: "claude".into(),
            cwd: None,
        },
        shown: "Claude".into(),
        project: "proj".into(),
        key: (serial, 7),
        summary: crate::sessions::hub::CardSummary {
            points: vec![],
            spoken: Some(spoken.into()),
        },
        reply: reply.into(),
    }
}

impl Env {
    /// The decisions sent so far: (decision, rule).
    pub(super) fn decisions(&self) -> Vec<(String, String)> {
        self.fake
            .notes("decision")
            .iter()
            .map(|d| {
                (
                    d["decision"].as_str().unwrap().to_string(),
                    d["rule"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    }

    pub(super) fn pair(decision: &str, rule: &str) -> (String, String) {
        (decision.to_string(), rule.to_string())
    }
}

#[tokio::test]
async fn the_hard_rules_in_order() {
    let e = env();
    let c = ctx_as(&e.root, owner(), on()).await;
    let pair = Env::pair;
    // No plan named, no task: nothing to work on.
    e.policy
        .on_card_summary(&card(1, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions(), [pair("stop", "no_plan")]);
    // The plan named, not built: unapproved.
    let named = format!("Step 1 of {PLAN_PATH} is done. Continue with step 2?");
    e.policy
        .on_card_summary(&card(2, &named, "Step one is done."), &c)
        .await;
    assert_eq!(e.decisions()[1], pair("stop", "unapproved"));
    // Named by its title instead.
    e.policy
        .on_card_summary(&card(3, "Working on A sample plan now.", "x"), &c)
        .await;
    assert_eq!(e.decisions()[2], pair("stop", "unapproved"));
    assert_eq!(e.fake.notes("decision")[2]["plan"], PLAN_PATH);
    // Built: the pane's task is its plan, but autocontinue is off.
    e.policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    e.policy
        .on_card_summary(&card(4, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[3], pair("ask", "autocontinue_off"));
    e.policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    // A choice question blocks the task.
    *e.fake.choice.lock().unwrap() = Some("Which way?".into());
    e.policy
        .on_card_summary(&card(5, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[4], pair("ask", "question"));
    let state = e.policy.call("state", json!({}), &c).await.unwrap();
    assert_eq!(state["sessions"][0]["blocked"], true);
    assert_eq!(state["sessions"][0]["question"], "Which way?");
    let plans = e.policy.call("plans", json!({}), &c).await.unwrap();
    assert_eq!(plans["plans"][0]["blocked"], true);
    // Answered: no longer blocked.
    *e.fake.choice.lock().unwrap() = None;
    e.policy
        .on_card_summary(&card(6, "Done.", "Done."), &c)
        .await;
    let state = e.policy.call("state", json!({}), &c).await.unwrap();
    assert_eq!(state["sessions"][0]["blocked"], false);
    assert_eq!(e.decisions()[5], pair("ask", "model"), "past the rules");
    // A changed plan pauses autocontinue, saying what changed.
    std::fs::write(
        e.root.join(PLAN_PATH),
        format!(
            "{}\n## Amendment — 2026-11-12 23:00 EST: a new step\n",
            plan_text("Draft")
        ),
    )
    .unwrap();
    e.policy
        .on_card_summary(&card(7, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[6], pair("ask", "changed"));
    let reason = e.fake.notes("decision")[6]["reason"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(reason.contains("a new step"), "{reason}");
    let rows = e.fake.notes("approval");
    assert_eq!(rows.last().unwrap()["autocontinue"], false);
    // A status that does not allow work stops it.
    std::fs::write(e.root.join(PLAN_PATH), plan_text("Hold")).unwrap();
    e.policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    e.policy
        .on_card_summary(&card(8, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[7], pair("stop", "status"));
}

#[tokio::test]
async fn nothing_while_paused_for_other_agents_or_for_an_older_card() {
    let e = env();
    let c = ctx_as(&e.root, owner(), on()).await;
    e.policy
        .call("pause", json!({"paused": true}), &c)
        .await
        .unwrap();
    e.policy
        .on_card_summary(&card(1, "Done.", "Done."), &c)
        .await;
    assert!(e.decisions().is_empty(), "paused");
    e.policy
        .call("pause", json!({"paused": false}), &c)
        .await
        .unwrap();
    // Not one of `agents`, as by default: no decision at all.
    let off = ctx_as(&e.root, owner(), toml::Table::new()).await;
    e.policy
        .on_card_summary(&card(2, "Done.", "Done."), &off)
        .await;
    assert!(e.decisions().is_empty(), "drives no agent");
    // Only the newest card of a pane is judged after the quiet time.
    let quiet: toml::Table = toml::from_str("agents = [\"claude\"]\nquiet_secs = 1\n").unwrap();
    let q = ctx_as(&e.root, owner(), quiet).await;
    let older = card(3, "Done.", "Done.");
    let newer = card(4, "Done.", "Done.");
    tokio::join!(e.policy.on_card_summary(&older, &q), async {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        e.policy.on_card_summary(&newer, &q).await;
    });
    let sent = e.fake.notes("decision");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["summary_serial"], 4);
}

/// A built plan with autocontinue on, in `w1:p1`.
pub(super) async fn armed(e: &Env) -> PluginCtx {
    let c = ctx_as(&e.root, owner(), on()).await;
    e.policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    e.policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    c
}

#[tokio::test]
async fn the_judgement_with_a_scripted_model() {
    let e = gated(Arc::new(Sink::default()), &["continue"]);
    let c = armed(&e).await;
    *e.fake.question.lock().unwrap() = Some("Continue with step 4?".into());
    e.fake.answer(
        "{\"asks_continue\": true, \"decision\": \"continue\", \"step\": 4, \"reason\": \"Step 3 is done and its tests pass.\"}",
    );
    e.policy
        .on_card_summary(
            &card(
                1,
                "Step 3 done, tests pass. Continue with step 4?",
                "Step three is done.",
            ),
            &c,
        )
        .await;
    let d = e.fake.notes("decision").pop().unwrap();
    assert_eq!(
        (d["decision"].clone(), d["rule"].clone(), d["step"].clone()),
        (json!("continue"), json!("judgement"), json!(4))
    );
    let asked = e.fake.asked.lock().unwrap()[0].clone();
    assert!(asked.contains("Continue with step 4?"), "{asked}");
    assert!(
        asked.contains("4. Fourth (Done when: four works.)"),
        "{asked}"
    );

    e.fake.answer(
        "{\"asks_continue\": true, \"decision\": \"stop\", \"step\": 4, \"reason\": \"Tests are failing.\"}",
    );
    e.policy
        .on_card_summary(&card(2, "Tests failing.", "Tests fail."), &c)
        .await;
    assert_eq!(e.decisions()[1], Env::pair("stop", "judgement"));

    e.fake.answer("I think it should go on.");
    e.policy
        .on_card_summary(&card(3, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[2], Env::pair("ask", "model"));
    // No answer at all, as with no model: ask.
    e.policy
        .on_card_summary(&card(4, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[3], Env::pair("ask", "model"));
    // "continue" without the agent asking to: only ask.
    e.fake.answer(
        "{\"asks_continue\": false, \"decision\": \"continue\", \"step\": 4, \"reason\": \"Done.\"}",
    );
    e.policy
        .on_card_summary(&card(5, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[4], Env::pair("ask", "no_question"));
    // Past the last step: complete.
    e.fake.answer(
        "{\"asks_continue\": true, \"decision\": \"continue\", \"step\": 6, \"reason\": \"Done.\"}",
    );
    e.policy
        .on_card_summary(&card(6, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[5], Env::pair("stop", "complete"));
}

const CONTINUE_4: &str = "{\"asks_continue\": true, \"decision\": \"continue\", \"step\": 4, \"reason\": \"Step 3 is done.\"}";

/// An env whose fake has a real broker over `sink`, and Claude allowed
/// `continue` (or not).
fn gated(sink: Arc<Sink>, allowed: &[&str]) -> Env {
    let agents = vec![crate::config::AgentConfig {
        name: "claude".into(),
        allowed_commands: allowed.iter().map(|c| c.to_string()).collect(),
        allow_arbitrary_commands: true,
        ..toml::from_str("name = \"claude\"").unwrap()
    }];
    env_with(move |state| Fake {
        state: Some(state),
        broker: Some(crate::core::confirm::Broker::new(
            sink,
            std::time::Duration::from_secs(60),
        )),
        agents,
        ..Fake::default()
    })
}

async fn settle() {
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

#[tokio::test]
async fn a_continue_is_only_ever_a_confirmation() {
    use crate::core::confirm::ConfirmEvent;
    let sink = Arc::new(Sink::default());
    let e = gated(Arc::clone(&sink), &["continue"]);
    let broker = e.fake.broker.clone().unwrap();
    let mut events = broker.subscribe();
    let c = ctx_as(&e.root, owner(), on()).await;
    // Not built: the model is never asked and the broker never reached.
    e.fake.answer(CONTINUE_4);
    let named = format!("{PLAN_PATH}: step 3 done. Continue with step 4?");
    e.policy
        .on_card_summary(&card(1, &named, "Done."), &c)
        .await;
    assert_eq!(e.decisions()[0], Env::pair("stop", "unapproved"));
    assert!(e.fake.asked.lock().unwrap().is_empty(), "no model call");
    assert!(events.try_recv().is_err(), "nothing asked");
    e.fake.answers.lock().unwrap().clear();

    let c = armed(&e).await;
    e.fake.answer(CONTINUE_4);
    e.policy
        .on_card_summary(&card(2, &named, "Done."), &c)
        .await;
    let d = e.fake.notes("decision").pop().unwrap();
    assert_eq!(d["decision"], "continue");
    let id = d["confirm_id"].as_u64().expect("a confirmation");
    let Ok(ConfirmEvent::Requested { view, .. }) = events.try_recv() else {
        panic!("one confirm.requested");
    };
    assert_eq!(view.confirm_id, id);
    assert_eq!(view.command, "continue");
    assert_eq!(view.requested_by, PRINCIPAL_ID);
    assert!(events.try_recv().is_err(), "exactly one");
    settle().await;
    assert!(
        sink.0.lock().unwrap().is_empty(),
        "nothing runs without confirm.reply"
    );
    // The plugin's own principal could never approve it.
    assert!(!PlanPolicy::principal(&Settings::of(&on())).can_approve);
    broker.reply(&owner(), id, true, None).await.unwrap();
    assert_eq!(
        *sink.0.lock().unwrap(),
        [("w1:p1".to_string(), "continue".to_string())]
    );
    settle().await;
    let plans = e.policy.call("plans", json!({}), &c).await.unwrap();
    assert_eq!(plans["plans"][0]["continues_used"], 1);
}

#[tokio::test]
async fn a_denied_continue_stops_and_the_fourth_asks() {
    let sink = Arc::new(Sink::default());
    // Arbitrary commands are on, but `continue` must be on the allow list.
    let e = gated(Arc::clone(&sink), &["/compact"]);
    let c = armed(&e).await;
    e.fake.answer(CONTINUE_4);
    e.policy
        .on_card_summary(&card(1, "Continue with step 4?", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[0], Env::pair("stop", "denied"));

    let sink = Arc::new(Sink::default());
    let e = gated(Arc::clone(&sink), &["continue"]);
    let broker = e.fake.broker.clone().unwrap();
    let c = armed(&e).await;
    for serial in 1..=3 {
        e.fake.answer(CONTINUE_4);
        e.policy
            .on_card_summary(&card(serial, "Continue with step 4?", "Done."), &c)
            .await;
        let d = e.fake.notes("decision").pop().unwrap();
        assert_eq!(d["decision"], "continue", "{d}");
        broker
            .reply(&owner(), d["confirm_id"].as_u64().unwrap(), true, None)
            .await
            .unwrap();
        settle().await;
    }
    e.fake.answer(CONTINUE_4);
    e.policy
        .on_card_summary(&card(4, "Continue with step 4?", "Done."), &c)
        .await;
    assert_eq!(e.decisions()[3], Env::pair("ask", "limit"));
    assert_eq!(sink.0.lock().unwrap().len(), 3);

    // Stop cancels the waiting continue and clears the counters.
    e.policy
        .call("stop", json!({"pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    e.fake.answer(CONTINUE_4);
    e.policy
        .on_card_summary(&card(5, "Continue with step 4?", "Done."), &c)
        .await;
    let d = e.fake.notes("decision").pop().unwrap();
    assert_eq!(d["decision"], "continue");
    let id = d["confirm_id"].as_u64().unwrap();
    e.policy
        .call("stop", json!({"pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    assert!(broker.pending(id).is_none(), "cancelled");
    assert!(broker.reply(&owner(), id, true, None).await.is_err());
    assert_eq!(sink.0.lock().unwrap().len(), 3, "nothing more sent");
    let viewer = ctx_as(&e.root, Principal::local("t"), on()).await;
    assert_eq!(
        e.policy
            .call("stop", json!({"pane_id": "w1:p1"}), &viewer)
            .await
            .unwrap_err()
            .code,
        wire::NOT_PERMITTED
    );
}

fn git(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// A context for a pane whose folder is `folder`, with the declared
/// `git worktree list`.
async fn ctx_in(folder: &Path, principal: Principal) -> PluginCtx {
    let env = crate::plugins::command::CommandEnv::from_process();
    let git = env.find("git");
    PluginCtx::build(CtxParts {
        ns: NS,
        principal,
        pane: Some("w1:p1".into()),
        lookup: Arc::new(FakeLookup(vec![(
            "w1:p1".into(),
            "claude".into(),
            folder.display().to_string(),
        )])),
        read: patterns(&["*.md", "docs/**/*.md"]),
        plugin_read: patterns(&READ),
        commands: Commands {
            on: vec![(&COMMANDS[0], git)],
            env,
        },
        config: on(),
        notifier: None,
    })
    .await
}

#[tokio::test]
async fn a_pane_in_a_worktree_works_on_the_main_checkouts_plans() {
    if crate::git::binary().is_none() {
        return;
    }
    let e = env();
    git(&e.root, &["init", "-q", "-b", "main"]);
    git(&e.root, &["add", "."]);
    git(
        &e.root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    let wt = e.root.parent().unwrap().join("proj-wt");
    git(
        &e.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "plan/20261112_02",
            wt.to_str().unwrap(),
        ],
    );
    let wt = std::fs::canonicalize(&wt).unwrap();
    // The worktree's own copy of the plan changes; the main checkout's
    // is what is armed and read.
    std::fs::write(wt.join(PLAN_PATH), plan_text("Hold")).unwrap();
    let c = ctx_in(&wt, owner()).await;
    // Before Build, the worktree's plan/<id> branch links the pane in the
    // Active tasks view (plan 20261112_03, 2.2 item 2).
    e.policy
        .on_card_summary(&card(9, "Done.", "Done."), &c)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(
        o["plans"][0]["agents"][0]["linked_by"], "worktree_branch",
        "{o}"
    );
    assert_eq!(
        o["plans"][0]["agents"][0]["worktree"]["path"],
        wt.display().to_string()
    );
    let row = e
        .policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p1"}), &c)
        .await
        .unwrap();
    assert_eq!(row["status"], "Draft", "the main checkout's plan");
    let store = e.policy.store().unwrap();
    assert_eq!(store.load()[0].project_root, e.root.display().to_string());
    e.policy
        .on_card_summary(&card(1, "Done.", "Done."), &c)
        .await;
    let d = e.fake.notes("decision").pop().unwrap();
    assert_eq!(d["rule"], "autocontinue_off");
    assert_eq!(d["worktree"], wt.display().to_string());
    // In the main checkout, no worktree.
    let main = ctx_in(&e.root, owner()).await;
    e.policy
        .on_card_summary(&card(2, "Done.", "Done."), &main)
        .await;
    let d = e.fake.notes("decision").pop().unwrap();
    assert_eq!(d["worktree"], serde_json::Value::Null);
}

/// Plan 20261116_02, the 2026-12-08 19:24 EST amendment, items 1 to 3:
/// a worktree's plans the main checkout lacks are a project of its own,
/// named by its folder, and a pane there links to them; the plans in both
/// stay with the main checkout.
#[tokio::test]
async fn a_worktrees_own_plans_are_its_own_project() {
    if crate::git::binary().is_none() {
        return;
    }
    let e = env();
    git(&e.root, &["init", "-q", "-b", "main"]);
    git(&e.root, &["add", "."]);
    git(
        &e.root,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "x",
        ],
    );
    let wt = e.root.parent().unwrap().join("proj-desktop");
    git(
        &e.root,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "desktop",
            wt.to_str().unwrap(),
        ],
    );
    let wt = std::fs::canonicalize(&wt).unwrap();
    let own = "docs/design/20261208_01_DESKTOP_ONLY_PLAN.md";
    std::fs::write(
        wt.join(own),
        "---\ntitle: Desktop only\nstatus: Draft\n---\n\n## Steps\n\n1. **One.**\n",
    )
    .unwrap();
    let c = ctx_in(&wt, owner()).await;
    // Its reply names the worktree's own plan.
    e.policy
        .on_card_summary(&card(9, &format!("Updated {own}."), "Done."), &c)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let row = |path: &str| {
        o["plans"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["path"] == path)
            .cloned()
            .unwrap_or_else(|| panic!("{path}: {o}"))
    };
    let mine = row(own);
    assert_eq!(mine["project"]["root"], wt.display().to_string(), "{o}");
    assert_eq!(mine["project"]["name"], "proj-desktop");
    assert_eq!(mine["agents"][0]["pane_id"], "w1:p1", "{o}");
    let shared = row(PLAN_PATH);
    assert_eq!(shared["project"]["root"], e.root.display().to_string());
    // Read from the main checkout too: its worktrees' own plans are read
    // with it, though no pane is in the worktree.
    let fresh = PlanPolicy::with_services(Arc::new(Fake::default()));
    let main = ctx_in(&e.root, owner()).await;
    let o = fresh.call("overview", json!({}), &main).await.unwrap();
    assert!(
        o["plans"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["path"] == own && p["project"]["root"] == wt.display().to_string()),
        "{o}"
    );
    // A pane whose herdr folder is the main checkout but whose herdr
    // worktree is wt is a pane in wt (the 19:42 EST amendment, item 1).
    let herdr = Arc::new(Fake {
        state: e.fake.state.clone(),
        panes: vec![overview::AgentPane {
            cwd: Some(e.root.display().to_string()),
            worktree: Some((wt.display().to_string(), Some("desktop".into()), None)),
            ..pane("w1:p1", "claude")
        }],
        ..Fake::default()
    });
    let policy = PlanPolicy::with_services(herdr);
    let in_main = ctx_in(&e.root, owner()).await;
    policy
        .on_card_summary(&card(3, &format!("Updated {own}."), "Done."), &in_main)
        .await;
    let o = policy.call("overview", json!({}), &in_main).await.unwrap();
    let linked = o["plans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["path"] == own)
        .cloned()
        .unwrap_or_else(|| panic!("{o}"));
    assert_eq!(linked["agents"][0]["pane_id"], "w1:p1", "{o}");
    assert_eq!(linked["project"]["root"], wt.display().to_string());
    // A worktree with no plans of its own adds no project.
    std::fs::remove_file(wt.join(own)).unwrap();
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert!(
        o["plans"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["project"]["root"] != wt.display().to_string()),
        "{o}"
    );
}

#[tokio::test]
async fn worktree_create_only_for_an_approver() {
    let e = env();
    let viewer = ctx_as(&e.root, Principal::local("t"), on()).await;
    let err = e
        .policy
        .call("worktree_create", json!({"path": PLAN_PATH}), &viewer)
        .await
        .unwrap_err();
    assert_eq!(err.code, wire::NOT_PERMITTED);
    assert!(e.fake.worktrees.lock().unwrap().is_empty());
    let c = ctx_as(&e.root, owner(), on()).await;
    let r = e
        .policy
        .call(
            "worktree_create",
            json!({"path": PLAN_PATH, "pane_id": "w1:p1"}),
            &c,
        )
        .await
        .unwrap();
    assert_eq!(
        r,
        json!({"worktree_path": "/wt/plan/20261112_02", "branch": "plan/20261112_02"})
    );
    assert_eq!(
        *e.fake.worktrees.lock().unwrap(),
        [("w1:p1".to_string(), "plan/20261112_02".to_string())]
    );
    // Never on its own: no decision made one.
    e.policy
        .on_card_summary(&card(1, "Done.", "Done."), &c)
        .await;
    assert_eq!(e.fake.worktrees.lock().unwrap().len(), 1);
}

fn pane(id: &str, agent: &str) -> overview::AgentPane {
    overview::AgentPane {
        pane_id: id.into(),
        agent: agent.into(),
        cwd: None,
        worktree: None,
    }
}

fn card_in(pane_id: &str, serial: u64, reply: &str) -> CardSummaryEvent {
    let mut c = card(serial, reply, "Done.");
    c.pane.pane_id = pane_id.into();
    c
}

#[tokio::test]
async fn the_overview_links_panes_to_plans() {
    let mut e = env_with(|state| Fake {
        state: Some(state),
        panes: vec![
            pane("w1:p1", "claude"),
            pane("w1:p2", "claude"),
            pane("w1:p3", "codex"),
            pane("w1:p4", "shell"),
        ],
        ..Fake::default()
    });
    let _ = &mut e;
    let c = ctx_as(&e.root, owner(), on()).await;
    // p1 names the plan's path: reply_path, even for an agent the policy
    // does not drive.
    let off = ctx_as(&e.root, owner(), toml::Table::new()).await;
    e.policy
        .on_card_summary(
            &card_in("w1:p1", 1, &format!("{PLAN_PATH} step 2 done.")),
            &off,
        )
        .await;
    // p2: Gemini's best match by title.
    e.fake.answer(&format!(
        "{{\"plan\": \"{PLAN_PATH}\", \"matched\": \"the sample\"}}"
    ));
    e.policy
        .on_card_summary(&card_in("w1:p2", 2, "Working on the sample thing."), &off)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let plans = o["plans"].as_array().unwrap();
    // The Implemented plan's row as the project's history (plan
    // 20261116_02, 2.3), with no pane.
    assert_eq!(plans.len(), 2, "{o}");
    assert_eq!(plans[0]["path"], PLAN_PATH);
    assert_eq!(plans[1]["agents"], json!([]));
    assert_eq!(plans[0]["title"], "A sample plan");
    assert_eq!(plans[0]["steps_total"], 5);
    let agents = plans[0]["agents"].as_array().unwrap();
    let by: Vec<(&str, &str)> = agents
        .iter()
        .map(|a| {
            (
                a["pane_id"].as_str().unwrap(),
                a["linked_by"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(by, [("w1:p1", "reply_path"), ("w1:p2", "gemini")]);
    // The codex pane is unlinked; the shell is in neither list.
    assert_eq!(o["unlinked"], json!(["w1:p3"]));
    // A step a decision names is the plan's current step.
    let c = armed(&e).await;
    e.fake.answers.lock().unwrap().clear();
    e.fake.answer(
        "{\"asks_continue\": false, \"decision\": \"ask\", \"step\": 3, \"reason\": \"Unclear.\"}",
    );
    e.policy
        .on_card_summary(&card_in("w1:p1", 3, "Done."), &c)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(o["plans"][0]["current_step"], 3, "{o}");
    assert_eq!(o["plans"][0]["task"], true);
    assert_eq!(o["plans"][0]["agents"][0]["linked_by"], "pinned");
    assert_eq!(
        o["plans"][0]["agents"][0]["last_decision"]["decision"],
        "ask"
    );
}

#[tokio::test]
async fn overview_notices_are_coalesced() {
    let e = env();
    let c = ctx_as(&e.root, owner(), on()).await;
    e.policy
        .call("pause", json!({"paused": true}), &c)
        .await
        .unwrap();
    e.policy
        .call("pause", json!({"paused": false}), &c)
        .await
        .unwrap();
    assert_eq!(e.fake.notes("state").len(), 2);
    tokio::time::sleep(overview::COALESCE + std::time::Duration::from_millis(200)).await;
    let sent = e.fake.notes("overview");
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0]["paused"], false, "the latest wins");
}

/// Plan 20261112_03, the 2026-11-13 00:09 EST amendment, item 2.
#[tokio::test]
async fn build_once_keeps_a_task_it_already_has() {
    let e = env();
    let c = ctx_as(&e.root, owner(), on()).await;
    let first = e
        .policy
        .call(
            "build",
            json!({"path": PLAN_PATH, "pane_id": "w1:p1", "once": true}),
            &c,
        )
        .await
        .unwrap();
    assert_eq!(first["existing"], false);
    e.policy
        .call("task_enable", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    let before = e.policy.store().unwrap().load();
    let notes = e.fake.notes("approval").len();
    let again = e
        .policy
        .call(
            "build",
            json!({"path": PLAN_PATH, "pane_id": "w1:p9", "once": true}),
            &c,
        )
        .await
        .unwrap();
    assert_eq!(again["existing"], true);
    assert_eq!(again["autocontinue"], true);
    assert_eq!(again["pane_id"], "w1:p1", "unchanged");
    assert_eq!(e.policy.store().unwrap().load(), before);
    assert_eq!(e.fake.notes("approval").len(), notes, "nothing to tell");
    // Removed, Build makes a new task again.
    e.policy
        .call("task_remove", json!({"path": PLAN_PATH}), &c)
        .await
        .unwrap();
    let new = e
        .policy
        .call(
            "build",
            json!({"path": PLAN_PATH, "pane_id": "w1:p2", "once": true}),
            &c,
        )
        .await
        .unwrap();
    assert_eq!(new["existing"], false);
    assert_eq!(new["pane_id"], "w1:p2");
    // Without `once`, as before: the task is armed again.
    let rearmed = e
        .policy
        .call("build", json!({"path": PLAN_PATH, "pane_id": "w1:p3"}), &c)
        .await
        .unwrap();
    assert_eq!(rearmed["pane_id"], "w1:p3");
}

/// Plan 20261112_03, the 2026-11-13 01:52 EST amendment, items 2, 4 and
/// 6: every plan in a stage shows, with its project and its open
/// questions; since plan 20261116_02 (2.3), an Implemented plan without a
/// task too, as history, each with when it last changed.
#[tokio::test]
async fn overview_lists_the_projects_plans_in_their_stages() {
    let e = env();
    std::fs::write(
        e.root.join("docs/design/20261113_01_ASKING_PLAN.md"),
        "---\ntitle: Asking\nstatus: In implementation\n---\n\n## 4. Open questions\n\n1. **One.** A?\n2. **Two.** B? Recommend B.\n\n## Amendment \u{2014} 2026-11-13 01:00 EST: notes\n\nThis answers open question 2.\n",
    )
    .unwrap();
    let c = ctx_as(&e.root, owner(), on()).await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let plans = o["plans"].as_array().unwrap();
    let paths: Vec<&str> = plans.iter().map(|p| p["path"].as_str().unwrap()).collect();
    assert_eq!(
        paths,
        [
            "docs/design/20261113_01_ASKING_PLAN.md",
            PLAN_PATH,
            "docs/design/20261111_01_OLD_PLAN.md"
        ],
        "newest first; the Implemented plan as history"
    );
    // Its newest amendment's time; else its front matter's date; else its
    // file name's.
    let updated: Vec<&str> = plans
        .iter()
        .map(|p| p["updated_at"].as_str().unwrap())
        .collect();
    assert_eq!(
        updated,
        [
            "2026-11-13T06:00:00Z",
            "2026-11-12T00:00:00Z",
            "2026-11-11T00:00:00Z"
        ]
    );
    assert_eq!(plans[0]["open_questions"], 1);
    assert_eq!(plans[1]["open_questions"], 0);
    assert_eq!(plans[0]["agents"], json!([]));
    assert_eq!(plans[0]["task"], false);
    assert_eq!(plans[0]["project"]["name"], "proj");
    assert_eq!(plans[0]["project"]["root"], e.root.display().to_string());
}

const CHOICES_PATH: &str = "docs/design/20261113_02_CHOICES_PLAN.md";
const MANY_PATH: &str = "docs/design/20261113_03_MANY_PLAN.md";

/// A neutral plan whose second open question an amendment answered and
/// whose third is long.
fn choices_text(long: &str) -> String {
    format!(
        "---\ntitle: Choices\nstatus: Draft\n---\n\n## 5. Open questions\n\n\
         1. **Colour.** Which colour should the widget use,\n   \
         and in which shade? Recommend blue.\n\
         2. **Size.** How large?\n\
         3. {long}\n\n\
         ## Amendment \u{2014} 2026-11-13 02:00 EST: notes\n\n\
         This answers open question 2.\n"
    )
}

/// Plan 20261206_03, 3.2 A and step 1: a plan row carries its unanswered
/// open questions, in order, the lead apart and the text on one line, cut
/// at a word to 240 characters; `open_questions` is the count, as before;
/// a plan with no section has no `questions`.
#[tokio::test]
async fn overview_rows_carry_the_unanswered_questions() {
    let e = env();
    let long = "Whether the corners should be rounded, ".repeat(10);
    let long = long.trim_end();
    std::fs::write(e.root.join(CHOICES_PATH), choices_text(long)).unwrap();
    let c = ctx_as(&e.root, owner(), on()).await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let r = row(&o, CHOICES_PATH).unwrap();
    assert_eq!(r["open_questions"], 2, "the count is unchanged");
    let qs = r["questions"].as_array().unwrap();
    assert_eq!(qs.len(), 2, "the answered item is left out: {qs:?}");
    assert_eq!(
        qs[0],
        json!({
            "n": 1,
            "lead": "Colour.",
            "text": "Which colour should the widget use, and in which shade? Recommend blue.",
            "recommended": true,
        })
    );
    assert_eq!(qs[1]["n"], 3);
    assert_eq!(qs[1]["lead"], serde_json::Value::Null);
    assert_eq!(qs[1]["recommended"], false);
    let text = qs[1]["text"].as_str().unwrap();
    assert!(
        text.chars().count() <= overview::QUESTION_TEXT_MAX,
        "{text}"
    );
    let head = text.strip_suffix('…').expect("cut with …");
    assert!(!head.ends_with(' '), "{text}");
    assert!(
        long.starts_with(head) && long[head.len()..].starts_with(' '),
        "cut at a word: {text}"
    );
    // No section, no field.
    let plain = row(&o, PLAN_PATH).unwrap();
    assert_eq!(plain["open_questions"], 0);
    assert!(plain.get("questions").is_none(), "{plain}");
}

/// Plan 20261206_03, 3.2 A: at most twelve questions are sent, the first
/// twelve in order, and `open_questions` still counts all thirteen.
#[tokio::test]
async fn overview_rows_send_at_most_twelve_questions() {
    let e = env();
    let items: String = (1..=13)
        .map(|n| format!("{n}. **Point {n}.** Is it so?\n"))
        .collect();
    std::fs::write(
        e.root.join(MANY_PATH),
        format!("---\ntitle: Many\nstatus: Draft\n---\n\n## Open questions\n\n{items}"),
    )
    .unwrap();
    let c = ctx_as(&e.root, owner(), on()).await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let r = row(&o, MANY_PATH).unwrap();
    assert_eq!(r["open_questions"], 13);
    let ns: Vec<u64> = r["questions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|q| q["n"].as_u64().unwrap())
        .collect();
    assert_eq!(ns, (1..=12).collect::<Vec<u64>>());
    assert_eq!(r["questions"][11]["lead"], "Point 12.");
    assert_eq!(r["questions"][11]["text"], "Is it so?");
}

const WIDGET_PATH: &str = "docs/design/20261113_01_WIDGET_PLAN.md";
const GATHER_PATH: &str = "docs/design/20261113_02_GATHER_PLAN.md";

/// The overview's rows: each plan's path and its agents' (pane,
/// linked_by).
fn rows(o: &serde_json::Value) -> Vec<(String, Vec<(String, String)>)> {
    o["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            let agents = p["agents"]
                .as_array()
                .unwrap()
                .iter()
                .map(|a| {
                    (
                        a["pane_id"].as_str().unwrap().to_string(),
                        a["linked_by"].as_str().unwrap().to_string(),
                    )
                })
                .collect();
            (p["path"].as_str().unwrap().to_string(), agents)
        })
        .collect()
}

fn row<'a>(o: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    o["plans"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["path"] == path)
}

/// Plan 20261112_03, the 2026-11-13 11:58 EST amendment, items 1 and 3:
/// the pane's goal wins over its older task, and the step the agent
/// names is the plan's current step.
#[tokio::test]
async fn a_goal_links_its_pane_ahead_of_an_older_task() {
    let e = env_with(|state| Fake {
        state: Some(state),
        panes: vec![pane("w1:p1", "claude")],
        ..Fake::default()
    });
    std::fs::write(
        e.root.join(WIDGET_PATH),
        plan_text("In implementation").replace("A sample plan", "The widget plan"),
    )
    .unwrap();
    // Last night's task on the older plan, armed, autocontinue on.
    let c = armed(&e).await;
    let watch = ctx_as(&e.root, owner(), toml::Table::new()).await;
    e.policy
        .on_card_summary(&card(1, "Done.", "Done."), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(
        row(&o, PLAN_PATH).unwrap()["agents"][0]["linked_by"],
        "pinned"
    );
    // A goal set on the newer plan moves the pane to it.
    *e.fake.goal.lock().unwrap() = Some("build the plan 20261113_01_WIDGET_PLAN".into());
    e.policy
        .on_card_summary(&card(2, "Goal set. Starting step 1.", "x"), &watch)
        .await;
    e.policy
        .on_card_summary(&card(3, "Step 2 is in. Now step 3.", "x"), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let widget = row(&o, WIDGET_PATH).unwrap();
    assert_eq!(widget["agents"][0]["pane_id"], "w1:p1", "{o}");
    assert_eq!(widget["agents"][0]["linked_by"], "goal");
    assert_eq!(widget["current_step"], 3);
    assert_eq!(widget["steps_total"], 5);
    // The older task stays, armed, idle: no agent under it.
    let old = row(&o, PLAN_PATH).unwrap();
    assert_eq!(old["task"], true);
    assert_eq!(old["armed"], true);
    assert_eq!(old["autocontinue"], true);
    assert_eq!(old["agents"], json!([]));
    // An earlier step named later does not move it back.
    e.policy
        .on_card_summary(&card(4, "Step 1 done, as noted.", "x"), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(row(&o, WIDGET_PATH).unwrap()["current_step"], 3);
    // The policy judges the goal's plan: no task on it, so nothing sent.
    e.policy
        .on_card_summary(&card(5, "Step 3 done. Continue?", "x"), &c)
        .await;
    let d = e.fake.notes("decision");
    let last = d.last().unwrap();
    assert_eq!(last["plan"], WIDGET_PATH);
    assert_eq!(last["rule"], "unapproved");
    // The goal met: the task's plan again.
    *e.fake.goal.lock().unwrap() = None;
    e.policy
        .on_card_summary(&card(6, "Done.", "Done."), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(
        row(&o, PLAN_PATH).unwrap()["agents"][0]["linked_by"],
        "pinned"
    );
    assert_eq!(row(&o, WIDGET_PATH).unwrap()["agents"], json!([]));
    // A goal naming no plan of the project links nothing by itself.
    *e.fake.goal.lock().unwrap() = Some("build the plan 20991231_01_NOWHERE_PLAN".into());
    e.policy
        .on_card_summary(&card(7, "Done.", "Done."), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(
        row(&o, PLAN_PATH).unwrap()["agents"][0]["linked_by"],
        "pinned"
    );
}

/// Plan 20261112_03, the 2026-11-13 11:58 EST amendment, item 2: a
/// closed plan is followed on, and a Consolidated one has no row; an
/// Implemented plan's row has no agent (since plan 20261116_02, 2.3, it
/// is history with or without a task).
#[tokio::test]
async fn a_closed_plan_is_not_active() {
    let e = env_with(|state| Fake {
        state: Some(state),
        panes: vec![pane("w1:p1", "claude"), pane("w1:p2", "claude")],
        ..Fake::default()
    });
    std::fs::write(
        e.root.join(WIDGET_PATH),
        plan_text("Draft").replace("A sample plan", "The widget plan"),
    )
    .unwrap();
    let c = ctx_as(&e.root, owner(), on()).await;
    // Built while it was open, in w1:p2.
    e.policy
        .call(
            "build",
            json!({"path": WIDGET_PATH, "pane_id": "w1:p2"}),
            &c,
        )
        .await
        .unwrap();
    // Then consolidated into the gathering plan.
    std::fs::write(
        e.root.join(WIDGET_PATH),
        plan_text("Consolidated (by 20261113_02_GATHER_PLAN)")
            .replace("A sample plan", "The widget plan"),
    )
    .unwrap();
    std::fs::write(
        e.root.join(GATHER_PATH),
        plan_text("In implementation")
            .replace("A sample plan", "The gathering plan")
            .replace(
                "---\n\n",
                &format!("consolidates:\n  - {WIDGET_PATH}\n---\n\n"),
            ),
    )
    .unwrap();
    let watch = ctx_as(&e.root, owner(), toml::Table::new()).await;
    // A goal on the consolidated plan follows to the gathering plan.
    *e.fake.goal.lock().unwrap() = Some(format!("finish {WIDGET_PATH}"));
    e.policy
        .on_card_summary(&card_in("w1:p1", 1, "Starting step 2."), &watch)
        .await;
    // The task's pane follows too.
    *e.fake.goal.lock().unwrap() = None;
    e.policy
        .on_card_summary(&card_in("w1:p2", 2, "Done."), &watch)
        .await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let gather = row(&o, GATHER_PATH).expect("the gathering plan's row");
    let by: Vec<(String, String)> = rows(&o)
        .into_iter()
        .find(|(p, _)| p == GATHER_PATH)
        .unwrap()
        .1;
    assert_eq!(
        by,
        [
            ("w1:p1".to_string(), "goal".to_string()),
            ("w1:p2".to_string(), "pinned".to_string())
        ]
    );
    assert_eq!(gather["current_step"], 2);
    assert!(
        row(&o, WIDGET_PATH).is_none(),
        "no row, even with a task: {o}"
    );
    assert_eq!(
        e.policy.store().unwrap().load()[0].path,
        WIDGET_PATH,
        "the task is kept"
    );
    // The gathering plan implemented, with nothing after it: its panes
    // are on no plan; it has no row without a task.
    std::fs::write(
        e.root.join(GATHER_PATH),
        plan_text("Implemented").replace("A sample plan", "The gathering plan"),
    )
    .unwrap();
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    // Since plan 20261116_02 (2.3), its row stays as history, with no
    // pane.
    assert_eq!(row(&o, GATHER_PATH).unwrap()["agents"], json!([]), "{o}");
    assert_eq!(o["unlinked"], json!(["w1:p1", "w1:p2"]));
    // An Implemented plan with a task shows, with no agent under it.
    std::fs::write(e.root.join(GATHER_PATH), plan_text("Draft")).unwrap();
    e.policy
        .call(
            "build",
            json!({"path": GATHER_PATH, "pane_id": "w1:p1"}),
            &c,
        )
        .await
        .unwrap();
    e.policy
        .on_card_summary(&card_in("w1:p1", 3, "Done."), &watch)
        .await;
    std::fs::write(e.root.join(GATHER_PATH), plan_text("Implemented")).unwrap();
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    let done = row(&o, GATHER_PATH).expect("an Implemented plan with a task");
    assert_eq!(done["agents"], json!([]));
    assert!(o["unlinked"].as_array().unwrap().contains(&json!("w1:p1")));
}

/// Plan 20261116_02, 2.3 item 4: each overview reads the project's plans
/// again in place of what it kept, so a plan whose file is gone has no
/// row, and a new one has.
#[tokio::test]
async fn the_overview_drops_a_plan_whose_file_is_gone() {
    let e = env();
    let c = ctx_as(&e.root, owner(), on()).await;
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert!(row(&o, PLAN_PATH).is_some(), "{o}");
    std::fs::remove_file(e.root.join(PLAN_PATH)).unwrap();
    std::fs::write(e.root.join(WIDGET_PATH), plan_text("Draft")).unwrap();
    let o = e.policy.call("overview", json!({}), &c).await.unwrap();
    assert!(row(&o, PLAN_PATH).is_none(), "gone: {o}");
    assert!(row(&o, WIDGET_PATH).is_some(), "new: {o}");
}

/// Plan 20261207_01 (CHANGES.md, 2026-12-08): `overview` with
/// `all_projects`, asked with no focused pane, reads the plans of every
/// folder where a non-shell agent runs, and sends the phones the overview.
#[tokio::test]
async fn overview_with_all_projects_reads_every_agents_folder() {
    let e = env();
    let other = tempfile::tempdir().unwrap();
    let other_root = other.path().join("other");
    std::fs::create_dir_all(other_root.join("docs/design")).unwrap();
    std::fs::write(
        other_root.join("docs/design/20261207_01_ELSEWHERE_PLAN.md"),
        "---\ntitle: Elsewhere\nstatus: Draft\n---\n",
    )
    .unwrap();
    let other_root = std::fs::canonicalize(other_root).unwrap();
    let in_folder = |id: &str, agent: &str, cwd: &Path| overview::AgentPane {
        cwd: Some(cwd.display().to_string()),
        ..pane(id, agent)
    };
    let fake = Arc::new(Fake {
        state: e.fake.state.clone(),
        panes: vec![
            in_folder("w1:p1", "claude", &e.root),
            in_folder("w2:p1", "codex", &other_root),
            // A shell's folder is not read.
            in_folder("w2:p2", "shell", Path::new("/nonexistent")),
        ],
        ..Fake::default()
    });
    let policy = PlanPolicy::with_services(fake.clone());
    let c = PluginCtx::build(CtxParts {
        ns: NS,
        principal: owner(),
        pane: None,
        lookup: Arc::new(FakeLookup(Vec::new())),
        read: patterns(&["*.md", "docs/**/*.md"]),
        plugin_read: patterns(&READ),
        commands: Commands::default(),
        config: on(),
        notifier: None,
    })
    .await;
    // With no pane and no flag, nothing is read.
    let o = policy.call("overview", json!({}), &c).await.unwrap();
    assert_eq!(o["plans"], json!([]));
    let o = policy
        .call("overview", json!({"all_projects": true}), &c)
        .await
        .unwrap();
    let mut names: Vec<&str> = o["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["project"]["name"].as_str().unwrap())
        .collect();
    names.sort();
    names.dedup();
    assert_eq!(names, ["other", "proj"], "{o}");
    tokio::time::sleep(overview::COALESCE + std::time::Duration::from_millis(200)).await;
    assert_eq!(fake.notes("overview").len(), 1);
}
