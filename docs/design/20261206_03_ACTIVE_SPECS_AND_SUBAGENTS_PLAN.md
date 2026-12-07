---
title: Active tasks for specs in progress, their open questions, the subagents doing the work, and configured prompts that ask for changes to a spec
date: 2026-12-06
status: In implementation
covers:
  - "Which plans are specs in progress: a reading of the cards plan's own plan selection, with no second list"
  - "A spec's questions on its card: the plan's unanswered Open questions items, carried on the policy overview's plan rows as an optional `questions` list, and the questions its agents ask, which the cards plan already shows as input sections"
  - "The subagents of a spec's agents as a card section: which count as working, what each row shows (label, what it is doing, elapsed), and how finished ones fold away, from the existing `ChildInfo`"
  - "Change prompts: named templates in `[[plugins.\"dev.flankr.plugins.planning\".spec_prompts]]`, rendered by the planning plugin's new `prompts.list` and `prompts.render` calls, offered from a **Change…** button on a spec card, shown in full in a confirmation section and sent to the plan's agent as an owner message, asking it to run a subagent that proposes the change; a fixed closing sentence that the plan is amended only after the owner agrees"
  - "Versions under FLANKR RULES 1 and 2 and the held series: patches only"
  - "Not covered: changing the cards plan's card flow, plan selection, policy visibility or project order; the daemon starting, stopping or messaging a subagent itself; answering a plan's open questions (the plan questions plan's plan page does that); writing to a plan file from the app or the daemon"
sources:
  - "Owner (2026-12-06, verbatim): \"plan for active tasks to track both in-progress specs, questions from those specs, as well as active subagents actually completing work. we'll also want to add prmpts that request changes to specs via subagents (set in the config)\""
  - "flankr at `fe853b8` (branch `worktree-flankr-desktop`), read 2026-12-06: `crates/flankr-companion/src/policy.rs` (`PolicyPlanGroup` with `status`, `task`, `agents`, `project`, `open_questions`, `updated_at`; `place_plans`, `PlanPlacement`, `PLANS_PER_PROJECT` 5, `PLAN_FRESH_SECS` 3 days; `CardActivity`; `ProjectGroup::main_agent`; `build_request`, `filter_clean`), `src/plugins/policy/overview.rs` (plan rows with `open_questions` from `planning::reader::open_question_count`), `src/plugins/policy/mod.rs` (`Settings::of`, calls `state`, `overview`, `plans`, `build`, `task_*`, `worktree_create`; `Semver(\"0.1.4\")`), `src/plugins/planning/reader.rs` (`Questions`, `Question`, `Answered`, `open_questions`, `Questions::json`), `src/plugins/planning/mod.rs` (`plans.list`, `plans.show`; `Semver(\"0.1.3\")`), `crates/libflankr_proto/src/common.rs` (`AgentInfo::children`, `CHILDREN_MAX` 16, `ChildInfo` `id`, `short`, `description`, `kind`, `background`, `finished`, `started`, `turn`, `working`, `last_activity`; `Turn`), `apps/companion/src/overview/plan_list.rs` (`ListHit`, `subagent_lines`, `shown_child`, `child_works`, `child_active`, `INACTIVE_AFTER` 10 min, `question_of`), `apps/companion/src/lib.rs` (`build_plan`, `Input::SendMessage { pane_id, text, label }`), `crates/flankr-companion/src/client.rs` (`SendMessage` sent as `agents.send` `kind: message`), `src/commands.rs` (`validate_message`, `MAX_MESSAGE_LEN` 4000, `check_paths`), `src/core/policy.rs` (`check_message`: `allow_messages`, always confirmed), `config.default.toml` (the plugins' tables)"
  - "The daemon starts no agents or subagents: `src/sessions/children.rs` only reads Claude Code's subagent files, and the subagents plan leaves starting and messaging a subagent out of scope"
related:
  - "docs/design/20261116_02_ACTIVE_TASKS_CARDS_AND_PROJECT_HISTORY_PLAN.md (the card flow, plan selection, policy visibility and project order this plan builds on, unchanged; its 20:50 EST amendment's five places)"
  - "docs/design/20261114_01_ACTIVE_TASKS_OVERVIEW_PLAN.md (the ⑂ glyph, working, the spinner, the 10-minute inactive rule)"
  - "docs/design/20261112_03_ACTIVE_PLANS_HOME_VIEW_PLAN.md (plans grouped by project, a plan's subagents under it and its open-question count: the 01:52 EST amendment; links by goal: the 11:58 EST amendment)"
  - "docs/design/20261113_02_PLAN_QUESTIONS_PLAN.md (the planning reader's open questions, and the plan page that answers them)"
  - "docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md (the policy plugin, its `overview`, Build and the plan's linked pane)"
  - "docs/design/20261023_07_SUBAGENTS_PLAN.md (`ChildInfo`, and the agent view's subagent selection)"
  - "docs/design/20261028_04_PLUGINS_PLAN.md (plugin tables, `plugin.call`, the device half's menus)"
  - "docs/design/20261023_02_BULK_INPUT_PLAN.md (the message class: always confirmed, the tap as the approval)"
---

# Active tasks for specs in progress, their questions, their subagents, and change prompts

## 1. Why

The Active tasks cards show a project's plans and the agents linked to
them. The owner wants the cards to follow the work as it happens: which
specs are being worked on now, what those specs still ask of the owner,
and which subagents are doing the work at this moment. The owner also
wants to ask for a change to a spec from its card, with the wording of
that request kept in the config, so that a subagent writes the proposal
and the plan's rules (amend only after the owner agrees) still hold.

Most of the data is already on the wire: the policy overview's plan rows
carry status, linked agents, the task flag, `updated_at` and an
`open_questions` count; `agents.list` carries each agent's `children`
with `working`, `last_activity`, `finished` and `turn`. What is missing
is a definition of "in progress" tied to the existing selection, the
question texts on the card, a subagent section with a fold for finished
ones, and the prompt templates with their send path.

## 2. How this fits the cards plan

The cards plan (20261116_02, In implementation) is not changed. This plan
only adds card sections inside its flow and reads its selection.

1. **Selection.** Plans are chosen by `place_plans` as the cards plan's
   2.3 and its 20:50 EST amendment say. This plan never shows a plan that
   `place_plans` does not place as `Shown`, and never hides one it does.
2. **Card flow.** The new sections are blocks in the card's layout cursor
   (the cards plan's 2.1 item 2), each returning the y after its own
   content, with their buttons and fold taps registered as that plan's
   2.1 item 3 says. Their order in a card:
   title; status; agent/session summary; **Subagents** (3.3, new);
   policy line (2.2 there); events and input sections (2.2 there);
   **Open questions** (3.2, new); expandable details; **Change…** and its
   confirmation section (3.4, new).
3. **Project order.** The cards plan's 2.4 classification is unchanged.
   A working subagent already makes its parent's session working or
   recently active (its files move `idle_ms` and `last_activity`), so the
   project is active through the existing rule. A plan's own unanswered
   Open questions are **not** an "actionable owner input" for 2.4: they
   wait on the owner's reading, not on a pane, and counting them would
   lift every Draft plan's project above the divider.
4. **Policy visibility.** Unchanged; the new sections carry no policy
   text.

Which steps wait on which of the cards plan's steps is in section 5.

## 3. Decisions

### 3.1 What a spec in progress is

A plan card is a **spec in progress** when all of these hold:

1. `place_plans` gives it `PlanPlacement::Shown` (the cards plan's
   selection, so never `Superseded`, `Retired`, `Consolidated`, or
   `Implemented` without a task);
2. its status base is `Draft` or `In implementation`;
3. at least one of:
   - it has a linked agent (`PolicyPlanGroup::agents` is not empty), by
     any `linked_by` (`goal`, `pinned`, `reply_path`, `summary_title`,
     `worktree_branch`, `gemini`);
   - its `task` flag is on;
   - its `updated_at` is within `SPEC_RECENT_SECS` = 24 h of now (a
     missing `updated_at`, from an older daemon, does not count here).

In flankr-companion:

```rust
/// Seconds within which a plan's newest amendment makes it in progress.
pub const SPEC_RECENT_SECS: f64 = 24.0 * 60.0 * 60.0;

/// Whether a shown plan card is a spec in progress (3.1).
pub fn spec_in_progress(p: &PolicyPlanGroup, placement: PlanPlacement, now: f64) -> bool;
```

A spec in progress gets the three new sections of 3.2 to 3.4. Any other
shown card keeps the cards plan's compact form and gets none of them.
Nothing is listed separately: "in progress" is a property of a card the
cards plan already shows.

### 3.2 Questions from a spec

There are two kinds, from two places.

**A. The plan's own open questions.** The items of the plan's `## Open
questions` section that no amendment has answered, as the planning
reader finds them (the plan questions plan's decision 2, built in
`reader::open_questions`).

- **Where it comes from.** The policy plugin's `overview` already reads
  each plan's text for `open_questions`. It calls
  `planning::reader::open_questions` on the same text instead, and adds
  to each plan row an optional list:

  ```json
  "questions": [
    { "n": 2, "lead": "Who receives the prompts.",
      "text": "Recommend the plan's linked agent; …",
      "recommended": true }
  ]
  ```

  Only unanswered items, in order, at most `QUESTIONS_MAX` = 12; `lead`
  as the reader gives it (or `null`); `text` the item's text with the
  lead removed, folded to one line and cut at a word to
  `QUESTION_TEXT_MAX` = 240 characters with `…`; `recommended` whether
  the item has a recommendation. Left off when there are none.
  `open_questions` stays as it is (the count of all unanswered items,
  which may exceed 12).
- **On the wire.** An additive field on the policy plugin's `overview`
  result (schema unchanged). flankr-companion's `PolicyPlanGroup` gains
  `pub questions: Vec<PlanQuestion>` with `#[serde(default)]`; an older
  daemon gives an empty list, and the card then shows only the existing
  **N open questions** line.

  ```rust
  pub struct PlanQuestion {
      pub n: u32,
      pub lead: Option<String>,
      pub text: String,
      pub recommended: bool,
  }
  ```
- **On the card.** A section **Open questions · N**, folded by default,
  its chevron the cards plan's fold tap for the section. Open, it lists
  one row per item: `N.` and the lead in bold, else the text's first
  words, wrapped to at most two lines, with a dim `recommended` after it
  when `recommended`. A tap on an item opens the planning plugin's plan
  page on that plan (the plan questions plan's decision 4), where it is
  answered; this plan adds no answer control of its own. A plan past
  Draft shows the section only while it has unanswered items, read-only
  as on the plan page.

**B. Questions the spec's agents ask.** An agent linked to the plan that
is asking (`Turn::Asking`, a pending question, a choice question or a
confirmation) is already an input section on the plan's card under the
cards plan's 2.2 item 3, answerable in place. This plan does not move or
duplicate them. One addition: a **subagent** of a linked agent whose
`turn` is `Asking` shows its question on its own subagent row (3.3), dim,
prefixed `asks:`, and a tap opens the agent view on that subagent (3.3
item 5). It is not answerable from the card, since nothing sends input
to a subagent (the subagents plan).

### 3.3 Subagents doing the work

The section **Subagents** lists the children of the card's linked
agents, from `AgentInfo::children` (at most `CHILDREN_MAX` = 16 each),
deduplicated by `id`.

1. **Working.** `child_works(c)` as today: `c.working`, or, from an older
   daemon with no `last_activity`, not `finished`. Working rows come
   first, newest `started` first, each with the drawer's Braille spinner
   in place of ⑂ (the overview plan's 2.2 item 5).
2. **Recent.** Not working, and `last_activity` within `INACTIVE_AFTER`
   (10 minutes) of now, or `last_activity` missing and not `finished`:
   shown after the working rows with ⑂, in the secondary ink.
3. **Finished.** Everything else. Folded under one row **N finished**,
   with the drawn chevron, closed by default, kept open or closed per
   card for the app's run (not saved). Open, it lists them newest
   `last_activity` first, at most 8, in the secondary ink.
4. **A row** is one line, cut with `…` to the card's width:
   `⑂ <short> · <doing> · <elapsed>`.
   - `<short>`: `ChildInfo::short`.
   - `<doing>`: from `turn`: `Working { line }` gives `line`;
     `Stopped { line }` gives `line`; `Asking { question }` gives
     `asks: <question>`; with no `turn`, `description`.
   - `<elapsed>`: for a working or recent row, `now − started`; for a
     finished one, `last_activity − started`; in `Ns`, `Nm` or `Nh Mm`;
     left off when `started` is 0. `started` and `last_activity` are on
     the daemon's clock and `now` on the app's, so a negative result is
     shown as `0s`.
5. **A tap** on a row opens the agent view on its parent's pane with that
   subagent selected, as the agent view's ⊙ agent menu selects it today.
   `ListHit` gains `Subagent { pane_id: String, child_id: String }`.
6. **No subagents.** The section is not drawn when no linked agent has a
   row under items 1 to 3; it is drawn with only **N finished** when all
   are finished.
7. The existing `subagent_lines` (one line per shown child, ⑂ and
   `short`) is replaced on spec cards by this section; cards that are not
   specs in progress keep what the cards plan draws for them.

In flankr-companion, so the rule is tested apart from drawing:

```rust
pub struct SubagentRow {
    pub pane_id: String,      // the parent's pane
    pub child_id: String,
    pub short: String,
    pub doing: String,
    pub elapsed_secs: Option<u64>,
    pub working: bool,
}

pub struct SubagentRows {
    pub live: Vec<SubagentRow>,      // items 1 and 2, in order
    pub finished: Vec<SubagentRow>,  // item 3, at most 8, in order
    pub finished_total: usize,
}

pub fn subagent_rows(g: &PlanGroup, now: f64) -> SubagentRows;
```

`INACTIVE_AFTER` moves from the app to flankr-companion as
`SUBAGENT_RECENT_SECS` = 600, and the app's constant is set from it.

### 3.4 Prompts that ask for changes to a spec

**The config.** The planning plugin's table holds the templates, since
that plugin owns plans and their questions and can be on without the
policy plugin. Each template is one array entry:

```toml
[plugins."dev.flankr.plugins.planning"]
enabled = true

[[plugins."dev.flankr.plugins.planning".spec_prompts]]
id = "propose-answers"
label = "Propose answers to the open questions"
scope = "plan"                 # "plan" or "question"
statuses = ["Draft"]           # status bases it is offered on
text = "Please start a subagent to read {plan_path}, the {plan_date} plan {plan_title}, and propose an answer to each of its open questions, with your reasons."

[[plugins."dev.flankr.plugins.planning".spec_prompts]]
id = "rework-question"
label = "Propose a change for this question"
scope = "question"
statuses = ["Draft"]
text = "Please start a subagent to read {plan_path}, the {plan_date} plan {plan_title}, and propose how the plan should change to settle open question {question_n}, {question_lead}. {note}"

[[plugins."dev.flankr.plugins.planning".spec_prompts]]
id = "request-change"
label = "Request a change…"
scope = "plan"
statuses = ["Draft", "In implementation"]
text = "Please start a subagent to read {plan_path}, the {plan_date} plan {plan_title}, and propose this change to it: {note}"
```

- `id`: `[a-z0-9-]{1,32}`, unique in the table. `label`: 1 to 60
  characters, shown in the menu. `scope`: `plan` (default) or
  `question`. `statuses`: a subset of `Draft`, `In implementation`;
  default `["Draft"]`. `text`: 1 to 2000 characters before filling.
  An entry that breaks a rule is skipped with a `warn!` naming its `id`
  or index; the rest load. At most 16 entries are kept.
- **Placeholders**, filled by the daemon:
  - `{plan_path}`: the plan's path from the project root
    (`docs/design/<file>.md`), which `check_paths` accepts;
  - `{plan_date}`: the front-matter date's eight digits;
  - `{plan_title}`: the title through `filter_clean`'s rules;
  - `{plan_status}`: the status base;
  - `{question_n}`, `{question_lead}`, `{question_text}`: the chosen
    open question (scope `question` only; the lead cleaned, the text as
    in 3.2 A, cleaned and cut to 240);
  - `{note}`: what the owner typed (3.4 "The note"), cleaned, at most
    1000 characters.
  Any other `{…}` is a load error for that entry. A `question` scope
  template that has no `{question_n}` is a load error.
- **The fixed tail.** The daemon always appends `SPEC_PROMPT_TAIL`, which
  the config cannot change or remove:

  ```text
  Do not change the plan file now. Report the proposal to me; under this repository's rules, a plan is amended only after I agree, as one amendment.
  ```

  So a template can never ask for a silent edit: the agent and its
  subagent propose, the owner agrees in a later message, and only then
  is the amendment written, by the agent, under Rule 2. For an
  `In implementation` plan this matches Rule 1.5: it changes only on the
  owner's explicit instruction, which the later agreement is.
- **No templates, no button.** With no valid `spec_prompts`, the card
  draws no **Change…**. `config.default.toml` carries the three entries
  above, commented out, under the planning plugin's table.

**The daemon's calls.** The planning plugin gains two `plugin.call`
methods, read-only, needing no `can_approve`:

| method | params | result |
| --- | --- | --- |
| `prompts.list` | `{ path }` | `{ prompts: [{ id, label, scope, note: bool }] }`, only those whose `statuses` holds the plan's status base; `note` is whether `text` has `{note}` |
| `prompts.render` | `{ path, id, question?: u32, note?: string }` | `{ text, chars }`, or an error |

`prompts.render` reads the plan as `plans.show` does, fills the
template, appends the tail, and runs `commands::validate_message` and
`commands::check_paths` (against the project root) on the result, so
what it returns is what the daemon will accept from `agents.send`.
Errors (`INVALID_PARAMS` with a message the app shows): unknown `id`;
the plan's status not in `statuses`; a `question` scope without
`question`, or a question that is not an unanswered item; `{note}` with
an empty `note`; the result over `MAX_MESSAGE_LEN` (4000) with its
length; a refusal from `validate_message` or `check_paths`, quoted.

**The app.**

1. **The button.** On a spec in progress whose `prompts.list` is not
   empty, the card's action row (the cards plan's 2.1 item 5, below the
   content) gets a **Change…** button. The app calls `prompts.list` once
   per plan path when the card is first laid out and again on the
   overview's refresh, keeping the answer per path.
2. **The menu.** A tap opens a libcontrols `PopupMenu` anchored to the
   button: the `plan` scope labels, then a divider, then the `question`
   scope labels. Choosing a `question` label opens a second `PopupMenu`
   of the plan's unanswered questions from 3.2 A (`N. lead`); with none,
   those labels are drawn disabled. On the desktop layout the menu is
   the same; there is no hold gesture.
3. **The note.** When the chosen template has `note: true`, the message
   card's input row opens in a *note* mode with the chip **Change to
   <plan title>** (the plan questions plan's *answer* mode, reused);
   Submit returns the text and sends nothing; Cancel ends the request.
4. **The recipient.** The **plan's agent**, chosen in this order: a
   linked agent with `linked_by` `goal`, then `pinned`, then any linked
   agent, newest `last_activity` first; shells are skipped. With no
   linked agent: the project's main agent (`ProjectGroup::main_agent`).
   With neither, the confirmation section shows **No agent is working on
   this plan or project** and no Send. In flankr-companion:
   `pub fn spec_prompt_recipient<'a>(g: &'a PlanGroup, project: &'a ProjectGroup, agents: &'a [AgentInfo]) -> Option<&'a AgentInfo>`.
5. **The confirmation.** The app calls `prompts.render`, then opens a
   confirmation section in the card, after the action row, built as the
   cards plan's 2.2 item 3 input sections are: the heading **Send to
   <agent's shown name>**, the full rendered text wrapped (nothing cut),
   a dim line **It asks the agent to start a subagent; the plan is not
   changed until you agree**, and the buttons **Send** and **Cancel**.
   When the agent is working, a dim line **It is working; your message
   waits for its turn** is added. A render error shows in the section in
   place of the text, with **Cancel** only.
6. **Sending.** **Send** sends `Input::SendMessage { pane_id, text,
   label: "spec_prompt" }` with the rendered text unchanged, the tap
   being the approval, as Build's message is (the bulk input plan's
   13:25 EDT amendment). The daemon's `check_message` (`allow_messages`,
   `validate_message`, `check_paths`) and confirmation path run as for
   any message; an agent without `allow_messages` refuses it, and the
   refusal shows in the section. Nothing goes through the policy plugin,
   and the policy's task, autocontinue and decisions do not change.
7. **After sending.** The section closes, and a dim line **Sent
   "<label>" at HH:MM** stays under the action row for the app's run.
   The subagent the agent starts appears in the card's **Subagents**
   section through `agents.list`, as any other.

### 3.5 Versions

All patches, in the held series where held (AGENTS.md, Held versions):

- the policy plugin (`dev.flankr.plugins.policy`) `0.1.4` → `0.1.5`:
  `overview`'s plan rows gain `questions` (step 1);
- the planning plugin (`dev.flankr.plugins.planning`) `0.1.3` → `0.1.4`:
  `spec_prompts`, `prompts.list`, `prompts.render` (step 2);
- the daemon (root `Cargo.toml`, `0.12.5` now) one patch in step 2, the
  next free one when it lands, with its `UPDATES.md` entry: the new
  `spec_prompts` config entries and what they send (FLANKR RULE 2).
  Step 1 changes nothing the person running `flankr` sees, so it moves
  no daemon version;
- flankr-companion (`0.8.18` now) one patch in step 3, with its
  `VERSIONS.md` entry: `PlanQuestion`, `PolicyPlanGroup::questions`
  (an appended field), `spec_in_progress`, `SPEC_RECENT_SECS`,
  `SubagentRow`, `SubagentRows`, `subagent_rows`,
  `SUBAGENT_RECENT_SECS`, `SpecPrompt`, `spec_prompt_recipient`; all
  additive;
- the app (`0.8.6` now) one patch each in steps 4 and 5, with their
  `apps/UPDATES.md` entries (FLANKR RULE 1);
- libflankr_proto, libcontrols and flankr-markdown do not change.

## 4. Steps

Each step is one package and one commit, plus the documents' own
commits. The checks of Critical Rule 3.4 pass before each code commit.

### Step 1 — policy plugin: the questions on the overview's plan rows

In `src/plugins/policy/overview.rs`, replace the `open_question_count`
call with `planning::reader::open_questions` and keep both the count and
the unanswered items; write `questions` per 3.2 A (`QUESTIONS_MAX` 12,
`QUESTION_TEXT_MAX` 240, lead removed, folded, cut at a word). Tests in
`src/plugins/policy/tests.rs` with a neutral fixture plan: an answered
and an unanswered item, a 13-item section (12 sent, count 13), a long
item cut with `…`, no section (field absent). Policy plugin `0.1.5`.

**Done when:** `cargo test -p flankr` passes with these tests, and
`overview` on the fixture gives `questions` with only the unanswered
items, in order, each within 240 characters, and `open_questions`
unchanged.

### Step 2 — planning plugin: the change prompts

In `src/plugins/planning/`: a `prompts.rs` with `SpecPrompt { id, label,
scope, statuses, text }`, `fn load(table: &toml::Table) ->
Vec<SpecPrompt>` (3.4's rules, `warn!` per bad entry, 16 kept),
`fn render(p, plan, question, note) -> Result<String, String>`, and
`SPEC_PROMPT_TAIL`; the planning plugin's `call` answers `prompts.list`
and `prompts.render` (3.4's table), running `validate_message` and
`check_paths` on the result. `config.default.toml` gains the three
commented entries. Tests: each load rule (bad id, duplicate id, unknown
placeholder, `question` without `{question_n}`, over 16); each
placeholder filled; the tail always last and present with a template
that tries to end the message itself; a `{note}` with `/`, a newline and
quotes cleaned; an answered question refused; over 4000 refused with its
length; `prompts.list` filtered by status. Planning plugin `0.1.4`;
daemon patch and `UPDATES.md`.

**Done when:** `cargo test -p flankr` passes; with the three example
entries enabled, `prompts.list` on a Draft fixture plan gives three
prompts and on an In implementation one gives one; `prompts.render`
gives a text that `validate_message` accepts unchanged and that ends
with `SPEC_PROMPT_TAIL`.

### Step 3 — flankr-companion: the rules apart from drawing

In `crates/flankr-companion/src/policy.rs`: `PlanQuestion`,
`PolicyPlanGroup::questions`, `spec_in_progress`, `SPEC_RECENT_SECS`,
`SubagentRow`, `SubagentRows`, `subagent_rows`, `SUBAGENT_RECENT_SECS`,
`spec_prompt_recipient`; and `SpecPrompt { id, label, scope, note }`
with `fn of(result: &Value) -> Vec<SpecPrompt>` for `prompts.list`.
Tests: in progress for each linked-by, a task, a 23 h and a 25 h
`updated_at`, a missing one, a `Stale` placement, an `Implemented` plan
with a task (not a spec); subagent rows for working, recent, finished,
an older daemon's child, the 8 finished cap, duplicate ids under two
linked agents, each `turn` shape for `doing`, a negative elapsed shown
as 0; the recipient order (goal over pinned over newest, a shell
skipped, the main agent with none linked, none at all); an overview
without `questions` parsed as empty. Patch and `VERSIONS.md`.

**Done when:** `cargo test -p flankr-companion` passes with these.

### Step 4 — app: the Subagents and Open questions sections

In `apps/companion/src/overview/plan_list.rs`, on spec cards only: the
**Subagents** section from `subagent_rows` (3.3), its **N finished**
fold and `ListHit::Subagent`, opening the agent view with the subagent
selected; the **Open questions · N** section (3.2 A) with its fold and a
tap opening the plan page; the subagent `asks:` line (3.2 B). Both
sections are blocks in the cards plan's flow, in 2's order, with their
fold taps after their rows' hits. Copy keys in
`apps/companion/copy/SETTINGS_COPY.md`: `tasks_subagents`,
`tasks_subagents_finished` (**{{ n }} finished**),
`tasks_subagent_asks` (**asks:**), `tasks_open_questions`
(**Open questions · {{ n }}**), `tasks_question_recommended`. App patch
and `apps/UPDATES.md`.

**Done when:** the app's layout tests show, for a spec card with two
working, one recent and three finished subagents and three open
questions: the working rows first with the spinner, the finished folded
under **3 finished**, the questions folded under **Open questions · 3**;
opening either moves every later card and hit rectangle with it and no
rectangles intersect (the cards plan's 2.1 Done when, held); a card that
is not a spec in progress draws neither section; `cargo test -p
flankr-companion-app` passes.

### Step 5 — app: Change…, the note, the confirmation and the send

In the same file and `apps/companion/src/lib.rs`: `prompts.list` per
plan path; the **Change…** button; the two `PopupMenu`s; the note mode
of the message card with its chip; `prompts.render`; the confirmation
section (3.4 items 5 and 6) with `ListHit::SpecPromptSend` and
`ListHit::SpecPromptCancel`; `Input::SendMessage { label:
"spec_prompt" }` to `spec_prompt_recipient`'s pane; the **Sent** line.
Copy keys: `tasks_change`, `tasks_change_to` (**Send to {{ agent }}**),
`tasks_change_note`, `tasks_change_working`, `tasks_change_no_agent`,
`tasks_change_sent`, `tasks_change_chip` (**Change to {{ title }}**).
App patch and `apps/UPDATES.md` (may share step 4's patch if they land
together).

**Done when:** with a fake daemon answering `prompts.list` and
`prompts.render`, layout tests show the button only on spec cards with
prompts, the menu with its divider, a question prompt opening the
question menu, the confirmation section with the full text and no
overlap with the next card or the bottom controls; a Send produces
exactly one `agents.send` `kind: message` whose text equals
`prompts.render`'s, to the goal-linked pane when there is one; Cancel
sends nothing; `cargo test -p flankr-companion-app` passes.

### Step 6 — evidence on a device

On a device or the scripted renderer, with a neutral fixture project:
a Draft spec with open questions and a working subagent; a
`request-change` prompt with a note sent to its agent; the agent
starting a subagent that appears in the card's **Subagents** section;
the finished subagent folding away after ten minutes. Recorded under
`out/active_tasks/YYYYMMDD_NN_specs_and_subagents/` with a dated entry
in that area's log; pairing URLs, session contents and agent names
redacted.

**Done when:** the evidence shows each of those states, the plan file
unchanged after the prompt was sent, and the agent's reply proposing
the change rather than making it.

## 5. Order against the cards plan

- Steps 1, 2 and 3 do not wait on the cards plan: they add data and
  rules only. Step 3 uses `place_plans` and `PlanPlacement` from the
  cards plan's step 1 (done) and is written against the 20:50 EST
  amendment's reading; if the cards plan's step 3 changes
  `place_plans`'s signature, step 3 here follows it.
- Step 4 waits for the cards plan's step 2 (the card flow) and step 3
  (plan history, policy and placement), since its sections are blocks in
  that flow and its spec test reads the final selection.
- Step 5 waits for step 4 here.
- Step 6 waits for step 5 here and the cards plan's step 4.

## 6. Open questions

1. **What "in progress" means.** Decision 3.1 counts a shown Draft or In
   implementation plan with a linked agent, a task, or an amendment in
   the last 24 h. Alternatives: only plans with a working agent (narrower:
   a Draft waiting for the owner's review would lose its questions
   section), or every shown Draft and In implementation plan (wider:
   older shown Drafts would all get sections). Recommend 3.1 as written,
   with 24 h as the window.
2. **What "questions from those specs" means.** Decision 3.2 reads it as
   both the plan's unanswered Open questions items (new on the card) and
   the questions its agents ask (already input sections, unchanged), and
   does not count the first kind as owner input for project order (2
   item 3). Is that the reading, or did the owner mean only one of them?
   Recommend both, as written.
3. **Who receives the change prompts.** Decision 3.4 item 4 sends to the
   plan's linked agent (goal, then pinned, then newest), else the
   project's main agent, and asks it to start a subagent. Alternatives:
   always the project's main agent; or a configured agent name per
   template (a `to = "<[[agents]] name>"` key). Recommend the linked
   agent, as written: it has the plan's context and its subagent then
   shows on the same card.
4. **Templates by default.** With no `spec_prompts` configured there is
   no **Change…** button (3.4). Ship the three examples as built-in
   defaults instead, used until the table sets its own? Recommend no
   defaults: the owner said the prompts are set in the config.
5. **The fixed tail.** `SPEC_PROMPT_TAIL` (3.4) cannot be configured
   off, so every prompt asks for a proposal first. Keep it fixed?
   Recommend yes: it is what keeps Rule 2 from depending on how a
   template is worded.
6. **Question prompts on a frozen plan.** A `question` scope template is
   offered on any status in its `statuses`, but an `In implementation`
   plan's open questions are normally answered already. Restrict
   `question` scope to `Draft` regardless of `statuses`? Recommend no:
   the config decides, and a frozen plan's unanswered item is real.
7. **Subagent asking.** A subagent's question (3.2 B) is shown but not
   answerable from the card, since nothing sends input to a subagent.
   Acceptable for now? Recommend yes; answering one is a later plan on
   the subagents plan's "messaging a subagent".

## Amendment — 2026-12-06 22:31 EST: approved, with the recommended answers

The owner approved this plan, verbatim: "approve the active specs and
subagents plan". It was put to the owner as approval with the
recommended answer to each open question, which are now decisions:

1. **In progress (open question 1):** decision 3.1 as written: a shown
   Draft or In implementation plan with a linked agent, its task flag on,
   or an amendment in the last 24 hours.
2. **Questions from those specs (open question 2):** decision 3.2 as
   written: both the plan's unanswered Open questions items and the
   questions its agents ask. A plan's open questions do not count as
   owner input when projects are ordered.
3. **Who receives a change prompt (open question 3):** the plan's
   linked agent, by decision 3.4 item 4's order, and the project's main
   agent when none is linked.
4. **Default templates (open question 4):** none. With no
   `spec_prompts` configured, no Change… button is shown; the three
   examples stay commented out in `config.default.toml`.
5. **The fixed tail (open question 5):** `SPEC_PROMPT_TAIL` cannot be
   configured away.
6. **Question prompts on a frozen plan (open question 6):** left to each
   template's `statuses`.
7. **A subagent's question (open question 7):** shown on its row, not
   answerable from the card, for now.

Its status stays Draft until the commit that starts step 1, which sets
`In implementation` with its own amendment. Steps 4 to 6 wait for the
active tasks cards plan's steps, as decision and step text say.

## Amendment — 2026-12-06 22:36 EST: implementation started

Implementation has started with step 1, in the policy plugin 0.1.6. The
status is `In implementation`, and this document is now immutable; it
changes only on the owner's explicit instruction.
