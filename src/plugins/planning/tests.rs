//! The planning plugin on fixture documents: four of this repository's
//! plans and its README, as they were at 91b545b
//! (tests/fixtures/planning/), and hand-made projects.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{Value, json};

use super::*;
use crate::core::principal::Principal;
use crate::plugins::command::CommandEnv;
use crate::plugins::ctx::tests::{FakeLookup, patterns};
use crate::plugins::ctx::{Commands, CtxParts};

fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/planning")
}

async fn ctx_at(root: &Path, config: toml::Table, commands: Commands) -> PluginCtx {
    PluginCtx::build(CtxParts {
        ns: NS,
        principal: Principal::local("t"),
        pane: Some("w1:p1".into()),
        lookup: Arc::new(FakeLookup(vec![(
            "w1:p1".into(),
            "claude".into(),
            root.display().to_string(),
        )])),
        // The template's `read`.
        read: patterns(&["*.md", "docs/**/*.md"]),
        plugin_read: patterns(&READ),
        commands,
        config,
        notifier: None,
    })
    .await
}

async fn ctx(root: &Path) -> PluginCtx {
    ctx_at(root, toml::Table::new(), Commands::default()).await
}

#[tokio::test]
async fn plans_list_on_the_fixture() {
    let c = ctx(&fixture()).await;
    let v = Planning.call("plans.list", json!({}), &c).await.unwrap();
    assert_eq!(v["schema"], 1);
    assert_eq!(v["root"], "planning");
    let plans = v["plans"].as_array().unwrap();
    let bases: Vec<&str> = plans.iter().map(|p| p["base"].as_str().unwrap()).collect();
    assert_eq!(
        bases,
        [
            "20260831_03_SPEECH_PIPELINE_PLAN",
            "20261024_02_SETTINGS_SCREEN_PLAN",
            "20261025_02_EXTRACT_LIBINFER_PLAN",
            "20261027_04_GENERAL_AGENT_PLANNING_PLAN",
        ],
        "oldest first"
    );
    for p in plans {
        assert_eq!(p["error"], Value::Null, "{p}");
        assert_eq!(p["kind"], "plan");
        let status = p["status"].as_str().unwrap();
        let readme = p["readme"]["status"].as_str().unwrap();
        assert!(reader::same_status(status, readme), "{status} / {readme}");
        assert!(p["readme"]["decision"].as_str().unwrap().len() > 10);
        assert!(p.get("amendments").is_none(), "list items leave them out");
    }
    let speech = &plans[0];
    assert_eq!(
        speech["status"],
        "Retired (by 20261022_01_ORCHESTRATION_DAEMON_PLAN)"
    );
    assert_eq!(speech["status_base"], "Retired");
    assert_eq!(
        speech["status_by"],
        json!({"ref": "20261022_01_ORCHESTRATION_DAEMON_PLAN"})
    );
    // The README's cell differs in text, and both are kept.
    assert_ne!(speech["readme"]["status"], speech["status"]);
    assert_eq!(speech["date_from_name"], "2026-08-31");
    assert_eq!(speech["nn"], 3);
    let settings = &plans[1];
    assert_eq!(
        settings["title"],
        "A settings screen, from a gear on the overview"
    );
    assert_eq!(settings["status"], "In implementation");
    assert_eq!(settings["last_amendment"], "2026-10-28 17:57 EDT");
}

#[tokio::test]
async fn plans_show_on_the_fixture() {
    let c = ctx(&fixture()).await;
    let v = Planning
        .call(
            "plans.show",
            json!({"name": "20261024_02_SETTINGS_SCREEN_PLAN"}),
            &c,
        )
        .await
        .unwrap();
    assert_eq!(v["schema"], 1);
    let p = &v["plan"];
    assert_eq!(p["file"], "docs/design/20261024_02_SETTINGS_SCREEN_PLAN.md");
    assert_eq!(p["date"], "2026-10-24");
    let amendments = p["amendments"].as_array().unwrap();
    assert_eq!(amendments.len(), 12);
    assert_eq!(
        amendments[0],
        json!({
            "index": 1,
            "line": 195,
            "timestamp": "2026-10-24 11:32 EDT",
            "subject": "a Display section with the scrollbar's visibility",
            "living_section": null,
        })
    );
    assert_eq!(amendments[11]["timestamp"], "2026-10-28 17:57 EDT");
    // A multi-line quoted list item.
    assert_eq!(
        p["covers"][0],
        "A gear at the right of the overview's header opening a settings screen, in sections, on libcontrols 0.8.0's scroll pane"
    );
    assert!(
        p["sources"][0]
            .as_str()
            .unwrap()
            .contains("\"plan a settings screen")
    );
    let headings = p["headings"].as_array().unwrap();
    assert!(
        headings.iter().any(|h| h["text"] == "1. Goal"),
        "{headings:?}"
    );
    assert!(p["readme"]["row"].as_u64().unwrap() > 10);
    assert!(p.get("body").is_none(), "no bodies");
}

#[tokio::test]
async fn refusals_and_errors() {
    let c = ctx(&fixture()).await;
    let missing = Planning
        .call(
            "plans.show",
            json!({"name": "20261028_09_NOT_HERE_PLAN"}),
            &c,
        )
        .await
        .unwrap_err();
    assert_eq!(missing.code, NO_PLAN);
    assert_eq!(missing.message, "No plan named 20261028_09_NOT_HERE_PLAN");
    for bad in [
        json!({}),
        json!({"name": "../README"}),
        json!({"name": "README"}),
    ] {
        let err = Planning
            .call("plans.show", bad.clone(), &c)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            libflankr_proto::envelope::codes::INVALID_PARAMS,
            "{bad}"
        );
    }
    let err = Planning
        .call("plans.write", json!({}), &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, libflankr_proto::envelope::codes::METHOD_NOT_FOUND);
    // No docs/design.
    let empty = tempfile::tempdir().unwrap();
    std::fs::write(empty.path().join("README.md"), "# x\n").unwrap();
    let c = ctx(empty.path()).await;
    let err = Planning
        .call("plans.list", json!({}), &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, NO_DESIGN);
    // Reading off.
    let off = PluginCtx::build(CtxParts {
        ns: NS,
        principal: Principal::local("t"),
        pane: Some("w1:p1".into()),
        lookup: Arc::new(FakeLookup(vec![(
            "w1:p1".into(),
            "claude".into(),
            fixture().display().to_string(),
        )])),
        read: vec![],
        plugin_read: patterns(&READ),
        commands: Commands::default(),
        config: toml::Table::new(),
        notifier: None,
    })
    .await;
    let err = Planning
        .call("plans.list", json!({}), &off)
        .await
        .unwrap_err();
    assert_eq!(err.message, crate::plugins::ctx::READING_OFF);
}

#[tokio::test]
async fn hand_made_files() {
    let dir = tempfile::tempdir().unwrap();
    let design = dir.path().join("docs/design");
    std::fs::create_dir_all(&design).unwrap();
    std::fs::write(
        design.join("20261028_01_NO_FRONT_PLAN.md"),
        "# No front matter\n",
    )
    .unwrap();
    std::fs::write(
        design.join("20261028_02_A_SPEC.md"),
        "---\ntitle: A spec\ndate: 2026-10-28\nstatus: Draft\n---\n",
    )
    .unwrap();
    std::fs::write(design.join("notes.md"), "not a plan's name\n").unwrap();
    let mut long = "---\ntitle: Long\ndate: 2026-10-28\nstatus: Draft\n---\n".to_string();
    while long.len() < crate::project::MAX_READ_BYTES + 100 {
        long.push_str("Some text that makes the file long.\n");
    }
    std::fs::write(design.join("20261028_03_LONG_PLAN.md"), long).unwrap();
    // README with a row for one plan only.
    std::fs::write(
        dir.path().join("README.md"),
        "# P\n\n## Architectural decisions\n\n| Document | Date | Status | Decision |\n| --- | --- | --- | --- |\n| [A spec](docs/design/20261028_02_A_SPEC.md) | 2026-10-28 | In implementation | A. |\n",
    )
    .unwrap();
    let c = ctx(dir.path()).await;
    let v = Planning.call("plans.list", json!({}), &c).await.unwrap();
    let plans = v["plans"].as_array().unwrap();
    assert_eq!(plans.len(), 3, "notes.md is not a plan");
    assert_eq!(plans[0]["error"], "no front matter");
    assert_eq!(plans[0]["title"], Value::Null);
    assert_eq!(plans[1]["kind"], "spec");
    // Front matter and README differ: both kept, as they are.
    assert_eq!(plans[1]["status"], "Draft");
    assert_eq!(plans[1]["readme"]["status"], "In implementation");
    assert_eq!(plans[2]["error"], "cut at 64 KiB");
    assert_eq!(plans[2]["status"], "Draft");
    assert_eq!(plans[2]["readme"], Value::Null);
}

#[tokio::test]
async fn the_tpt_source_is_declared_but_off() {
    // `source = "tpt"` still reads the files.
    let mut config = toml::Table::new();
    config.insert("source".into(), "tpt".into());
    let c = ctx_at(&fixture(), config, Commands::default()).await;
    let v = Planning.call("plans.list", json!({}), &c).await.unwrap();
    assert_eq!(v["plans"].as_array().unwrap().len(), 4);
    assert_eq!(
        Planning
            .commands()
            .iter()
            .map(|c| c.name)
            .collect::<Vec<_>>(),
        ["plans_list", "plans_show", "check"]
    );
}

#[tokio::test]
async fn the_tpt_path_passes_schema_1_through() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let tpt = bin.join("tpt");
    std::fs::write(
        &tpt,
        "#!/bin/sh\nif [ \"$6\" = \"20261028_09_BAD_PLAN\" ]; then echo '{\"schema\": 2}'; exit 0; fi\nprintf '{\"schema\": 1, \"args\": \"%s\"}' \"$*\"\n",
    )
    .unwrap();
    std::fs::set_permissions(&tpt, std::fs::Permissions::from_mode(0o755)).unwrap();
    let env = CommandEnv {
        path: Some(format!("{}:/bin:/usr/bin", bin.display()).into()),
        ..CommandEnv::default()
    };
    let commands = Commands {
        on: COMMANDS.iter().map(|c| (c, env.find(c.binary))).collect(),
        env,
    };
    let root = std::fs::canonicalize(fixture()).unwrap();
    let c = ctx_at(&root, toml::Table::new(), commands).await;
    let v = via_tpt(&c, Some("20261028_04_PLUGINS_PLAN")).await.unwrap();
    assert_eq!(
        v["args"],
        format!(
            "-C {} plans show --json 20261028_04_PLUGINS_PLAN",
            root.display()
        )
    );
    let v = via_tpt(&c, None).await.unwrap();
    assert_eq!(
        v["args"],
        format!("-C {} plans list --json", root.display())
    );
    let err = via_tpt(&c, Some("20261028_09_BAD_PLAN")).await.unwrap_err();
    assert!(err.message.contains("not schema 1"), "{err}");
}

#[test]
fn the_plans_item_is_a_title_icon_opening_a_menu() {
    // From 0.1.1 (plan 20261028_04, its 22:03 EDT amendment, item 5).
    assert_eq!(Planning.version(), PluginVersion::Semver("0.1.4"));
    let menu = Planning.menu();
    assert_eq!(menu.len(), 1);
    assert_eq!(menu[0].id, "plans");
    assert_eq!(menu[0].label, "Plans in this project");
    assert_eq!(menu[0].opens, Opens::Menu);
    assert_eq!(menu[0].opens.as_str(), "menu");
    assert_eq!(menu[0].screens, Screens::Both);
    assert_eq!(menu[0].icon, Some("plans"));
}

/// Plan 20261028_04, the 02:10 EDT amendment of 2026-10-29, item 6: the
/// two read-only tools, named for the general agent.
#[test]
fn the_tools_are_read_only_and_namespaced() {
    let names: Vec<String> = Planning
        .tools()
        .iter()
        .map(|t| crate::plugins::agent_tool_name(NS, t.name))
        .collect();
    assert_eq!(names, ["planning_plans_list", "planning_plan_show"]);
    assert!(Planning.tools().iter().all(|t| t.read_only));
    let (kept, problems) = crate::plugins::registry::check(vec![Arc::new(Planning)]);
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(kept.len(), 1);
}

#[tokio::test]
async fn planning_plans_list_is_newest_first_with_abbreviated_statuses() {
    let c = ctx(&fixture()).await;
    let v = Planning
        .run_tool("plans_list", json!({}), &c)
        .await
        .unwrap();
    assert_eq!(v["root"], "planning");
    let plans = v["plans"].as_array().unwrap();
    let rows: Vec<(&str, u64, &str, &str, &str)> = plans
        .iter()
        .map(|p| {
            (
                p["name"].as_str().unwrap(),
                p["nn"].as_u64().unwrap(),
                p["date"].as_str().unwrap(),
                p["status"].as_str().unwrap(),
                p["updated"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            (
                "20261024_02_SETTINGS_SCREEN_PLAN",
                2,
                "2026-10-24",
                "InImpl",
                "2026-10-28 17:57 EDT"
            ),
            (
                "20261027_04_GENERAL_AGENT_PLANNING_PLAN",
                4,
                "2026-10-27",
                "InImpl",
                "2026-10-27 11:28 EDT"
            ),
            (
                "20261025_02_EXTRACT_LIBINFER_PLAN",
                2,
                "2026-10-25",
                "Impl",
                "2026-10-25 14:58 EDT"
            ),
            (
                "20260831_03_SPEECH_PIPELINE_PLAN",
                3,
                "2026-08-31",
                "Rtrd",
                "2026-10-22 17:11 EDT"
            ),
        ]
    );
    assert_eq!(
        plans[0]["title"],
        "A settings screen, from a gear on the overview"
    );
}

#[tokio::test]
async fn planning_plan_show_is_plans_show() {
    let c = ctx(&fixture()).await;
    let args = json!({"name": "20261025_02_EXTRACT_LIBINFER_PLAN"});
    let tool = Planning
        .run_tool("plan_show", args.clone(), &c)
        .await
        .unwrap();
    let call = Planning.call("plans.show", args, &c).await.unwrap();
    assert_eq!(tool, call);
    assert_eq!(tool["plan"]["status"], "Implemented");
    assert!(tool["plan"]["covers"].is_array());
    assert!(!tool["plan"]["amendments"].as_array().unwrap().is_empty());
    let err = Planning
        .run_tool("plan_show", json!({"name": "../x"}), &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, libflankr_proto::envelope::codes::INVALID_PARAMS);
    let err = Planning
        .run_tool("plans_show", json!({}), &c)
        .await
        .unwrap_err();
    assert_eq!(err.code, libflankr_proto::envelope::codes::METHOD_NOT_FOUND);
}

/// The plugin host offers both once the plugin is on, and runs them on
/// the caller's current agent's project.
#[tokio::test]
async fn the_host_offers_and_runs_the_planning_tools() {
    use crate::llm::AgentToolSource;
    use crate::plugins::{AgentToolCaller, HostOptions, PluginHost};
    let text = "[plugins.\"dev.flankr.plugins.planning\"]\nenabled = true\n\
                [llm.uses.planning]\nread = [\"*.md\", \"docs/**/*.md\"]\n";
    let app: crate::config::AppConfig = toml::from_str(text).unwrap();
    let host = PluginHost::new(
        &app,
        HostOptions {
            plugins: Some(vec![Arc::new(Planning)]),
            env: Some(CommandEnv::default()),
            ..Default::default()
        },
    );
    let names: Vec<String> = host.agent_tools().into_iter().map(|t| t.name).collect();
    assert_eq!(names, ["planning_plans_list", "planning_plan_show"]);
    let caller = AgentToolCaller {
        principal: Principal::local("t"),
        pane: Some("w1:p1".into()),
        lookup: Arc::new(FakeLookup(vec![(
            "w1:p1".into(),
            "claude".into(),
            fixture().display().to_string(),
        )])),
    };
    let v = host
        .run_agent_tool("planning_plans_list", json!({}), caller)
        .await
        .unwrap();
    assert_eq!(v["plans"].as_array().unwrap().len(), 4);
}

/// The three example `spec_prompts` of `config.default.toml`, uncommented,
/// as the plugin's own table.
fn example_prompts() -> toml::Table {
    let header = "# [[plugins.\"dev.flankr.plugins.planning\".spec_prompts]]";
    let all = include_str!("../../../config.default.toml");
    let start = all
        .find(header)
        .expect("the examples are in config.default.toml");
    let mut src = String::new();
    for line in all[start..].lines() {
        if line.starts_with("# The plan policy plugin") {
            break;
        }
        let line = line.strip_prefix("# ").unwrap_or("");
        src.push_str(&line.replace(
            "[[plugins.\"dev.flankr.plugins.planning\".spec_prompts]]",
            "[[spec_prompts]]",
        ));
        src.push('\n');
    }
    let table: toml::Table = src.parse().unwrap();
    assert_eq!(table["spec_prompts"].as_array().unwrap().len(), 3);
    table
}

const DRAFT_PATH: &str = "docs/design/20261120_01_WIDGET_PLAN.md";
const IMPL_PATH: &str = "docs/design/20261120_02_GADGET_PLAN.md";

/// A project with a Draft plan with open questions (the second answered)
/// and an In implementation plan.
fn prompts_project() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("docs/design")).unwrap();
    std::fs::write(
        root.join(DRAFT_PATH),
        "---\ntitle: A widget\ndate: 2026-11-20\nstatus: Draft\n---\n\n## Open questions\n\n1. **Colour.** Which colour? Recommend blue.\n2. **Size.** How large?\n\n## Amendment \u{2014} 2026-11-21 10:00 EST: notes\n\nThis answers open question 2.\n",
    )
    .unwrap();
    std::fs::write(
        root.join(IMPL_PATH),
        "---\ntitle: A gadget\ndate: 2026-11-20\nstatus: In implementation\n---\n",
    )
    .unwrap();
    (dir, root)
}

fn prompt_list(v: &Value) -> Vec<(String, String, bool)> {
    v["prompts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["id"].as_str().unwrap().to_string(),
                p["scope"].as_str().unwrap().to_string(),
                p["note"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// Plan 20261206_03, step 2's Done when: with the three examples on,
/// `prompts.list` gives three on a Draft plan and one on an In
/// implementation plan; with none configured, none.
#[tokio::test]
async fn prompts_list_is_filtered_by_status() {
    let (_dir, root) = prompts_project();
    let c = ctx_at(&root, example_prompts(), Commands::default()).await;
    let draft = Planning
        .call("prompts.list", json!({"path": DRAFT_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(
        prompt_list(&draft),
        [
            ("propose-answers".into(), "plan".into(), false),
            ("rework-question".into(), "question".into(), true),
            ("request-change".into(), "plan".into(), true),
        ]
    );
    let frozen = Planning
        .call("prompts.list", json!({"path": IMPL_PATH}), &c)
        .await
        .unwrap();
    assert_eq!(
        prompt_list(&frozen),
        [("request-change".into(), "plan".into(), true)]
    );
    assert_eq!(frozen["prompts"][0]["label"], "Request a change…");
    // No templates configured: none.
    let bare = ctx(&root).await;
    let none = Planning
        .call("prompts.list", json!({"path": DRAFT_PATH}), &bare)
        .await
        .unwrap();
    assert_eq!(none, json!({"prompts": []}));
    // A path that is not a plan's, and a plan that is not there.
    for path in ["README.md", "docs/design/x/20261120_01_WIDGET_PLAN.md", ""] {
        let err = Planning
            .call("prompts.list", json!({"path": path}), &c)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            libflankr_proto::envelope::codes::INVALID_PARAMS,
            "{path}"
        );
    }
    let err = Planning
        .call(
            "prompts.list",
            json!({"path": "docs/design/20261120_09_GONE_PLAN.md"}),
            &c,
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, NO_PLAN);
}

/// Step 2's Done when: `prompts.render` gives a text that
/// `validate_message` accepts, that ends with the tail, and whose
/// `chars` is its length; its errors are `INVALID_PARAMS`.
#[tokio::test]
async fn prompts_render_gives_a_message_the_daemon_accepts() {
    let (_dir, root) = prompts_project();
    let c = ctx_at(&root, example_prompts(), Commands::default()).await;
    let v = Planning
        .call(
            "prompts.render",
            json!({
                "path": DRAFT_PATH, "id": "request-change",
                "note": "split step 3 into two \"steps\"\nplease"
            }),
            &c,
        )
        .await
        .unwrap();
    let text = v["text"].as_str().unwrap();
    assert_eq!(
        text,
        format!(
            "Please start a subagent to read {DRAFT_PATH}, the 20261120 plan A widget, and propose this change to it: split step 3 into two steps please {}",
            prompts::SPEC_PROMPT_TAIL
        )
    );
    assert_eq!(v["chars"], text.chars().count());
    let accepted = crate::commands::validate_message(text).unwrap();
    // `validate_message` only drops the tail's closing full stop.
    assert_eq!(format!("{accepted}."), text);
    crate::commands::check_paths(text, Some(&root.display().to_string())).unwrap();
    let v = Planning
        .call(
            "prompts.render",
            json!({
                "path": DRAFT_PATH, "id": "rework-question", "question": 1,
                "note": "prefer blue"
            }),
            &c,
        )
        .await
        .unwrap();
    assert!(
        v["text"]
            .as_str()
            .unwrap()
            .contains("to settle open question 1, Colour. prefer blue Do not change"),
        "{v}"
    );
    let v = Planning
        .call(
            "prompts.render",
            json!({"path": IMPL_PATH, "id": "request-change", "note": "x"}),
            &c,
        )
        .await
        .unwrap();
    assert!(
        v["text"]
            .as_str()
            .unwrap()
            .ends_with(prompts::SPEC_PROMPT_TAIL)
    );
    // Each refusal.
    for (params, says) in [
        (
            json!({"path": DRAFT_PATH, "id": "nope"}),
            "No change prompt",
        ),
        (
            json!({"path": IMPL_PATH, "id": "propose-answers"}),
            "not offered",
        ),
        (
            json!({"path": DRAFT_PATH, "id": "rework-question", "note": "x"}),
            "open questions",
        ),
        (
            json!({"path": DRAFT_PATH, "id": "rework-question", "question": 2, "note": "x"}),
            "Open question 2",
        ),
        (
            json!({"path": DRAFT_PATH, "id": "request-change", "note": " "}),
            "needs a note",
        ),
        (
            json!({"path": DRAFT_PATH, "id": "request-change"}),
            "needs a note",
        ),
    ] {
        let err = Planning
            .call("prompts.render", params.clone(), &c)
            .await
            .unwrap_err();
        assert_eq!(
            err.code,
            libflankr_proto::envelope::codes::INVALID_PARAMS,
            "{params}"
        );
        assert!(err.message.contains(says), "{params}: {}", err.message);
    }
}
