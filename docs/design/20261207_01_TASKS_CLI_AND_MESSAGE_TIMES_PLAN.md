---
title: "`flankr tasks`, the Active tasks order on the command line with JSON output, one shared score, and last activity read from the last message"
date: 2026-12-07
status: In implementation
covers:
  - "Last activity read from a session's last message, not from its
    file's modification time, so records appended to every session at
    once no longer show as activity"
  - "Where an agent's last activity came from, as a new optional
    `activity_source` on `agents.list`'s agents"
  - "The project score's arithmetic and its constants moved into
    libflankr_proto, used by the app and the daemon alike"
  - "A `tasks.list` method on the daemon's local socket, and a
    `flankr tasks [--all] [--json]` command that prints the Active
    tasks order with each project's score and the signal behind it"
sources:
  - "The owner, 2026-12-07: \"how recent are the entries? should we add
    cli and json output in flankr cli?\", and \"yes, write it\" to the
    proposal"
  - "The Mac mini's `flankr ctl agents.list`, 2026-12-07 20:59 EST: 45
    agents, 14 project folders whose newest activity is the same second,
    2026-12-02T08:36:11Z (03:36:11 EST)"
  - "Those agents' Claude Code session files: each was last modified at
    03:36:11 EST on 2 December, and each ends in metadata records
    (`tools-used`, `derived-from`) with no message; the one read in full
    has its last user or assistant entry at 2026-11-18T19:09:40Z"
related:
  - docs/design/20261116_02_ACTIVE_TASKS_CARDS_AND_PROJECT_HISTORY_PLAN.md
  - docs/design/20261114_01_ACTIVE_TASKS_OVERVIEW_PLAN.md
  - docs/design/20261023_06_SESSION_READERS_PLAN.md
  - docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md
---

# `flankr tasks`, one shared score, and last activity from the last message

## 1. Why

1. **The times were wrong.** On 2026-12-07 at 20:59 EST, 14 of the 24
   project folders on the Mac mini had their newest activity at the same
   second, 2026-12-02T08:36:11Z. Nobody worked in all of them then. At
   that moment something appended metadata records (`tools-used`,
   `derived-from`) to every Claude Code session file. The daemon takes an
   agent's last activity from the file's modification time
   (`sessions::Located::modified`, through `sessions::activity`'s
   `idle_ms`), so every one of those agents reports 2 December. The
   session read in full had its last message on 18 November. The order
   on Active tasks came out right only because both dates are more than
   three days old.
2. **Nothing outside the app shows the score.** The project score (the
   cards plan, 2026-12-07 08:54 EST amendment) is computed only in
   `apps/companion/src/overview/plan_list.rs`, `project_score`. Checking
   why a project ranks where it does meant a script over
   `flankr ctl agents.list`, and even that couldn't see the plans or the
   score.

## 2. Decisions

### 2.1 Last activity is the last message's time

1. For a Claude Code session (the `claude_code` reader,
   `src/sessions/claude.rs`), an agent's last activity is the newest
   `timestamp` of an entry whose `type` is `user` or `assistant`, in the
   session file or in any of its subagents' transcripts. Other record
   types (`system`, `attachment`, `tools-used`, `derived-from`,
   `summary` and any not yet seen) are not activity.
2. The reader finds it by reading the file from its end, in blocks of
   64 KiB, up to 1 MiB, and parsing whole lines. It caches the answer by
   path and modification time, so an unchanged file is not read again.
   When no such entry is found in the last 1 MiB, it falls back to the
   modification time, as today.
3. `SessionReader` gains `fn last_message(&self, at: &Located) ->
   Option<SystemTime>`, with a default implementation that returns
   `self.modified(at)`. Only the Claude Code reader overrides it.
   `codex` and `agy` keep the modification time.
4. `sessions::activity`'s `idle_ms` is measured from `last_message`
   (and each subagent's newest message), not from `modified`. So
   `agents.list`'s `idle_ms` and `last_activity` both use it.
5. Whether a turn is still running is unchanged: `transcript_working`
   and `Located::quiet` keep the modification time, because any write
   within 60 s still means the session is live. A burst of metadata can
   still make an agent count as working for up to 60 s. That's short, and
   not this plan's problem.
6. `AgentInfo` (libflankr_proto, `common.rs`) gains
   `#[serde(default, skip_serializing_if = "Option::is_none")]
   pub activity_source: Option<String>`, one of:
   - `"timer"`: the pane's on-screen timer advanced last
     (`agent_working`'s `advanced`);
   - `"message"`: the last message (item 1);
   - `"file"`: the file's modification time (item 2's fallback, or a
     reader with no `last_message` of its own).
   It is `None` when `last_activity` is `None`.

### 2.2 One score, in libflankr_proto

1. A new module, `libflankr_proto::tasks`, holds the arithmetic and its
   constants:

   ```rust
   pub const PRIORITY_BOOST_SECS: f64 = 86_400.0;
   pub const PLAN_FRESH_SECS: f64 = 3.0 * 24.0 * 60.0 * 60.0;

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

   #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
   pub struct Signal {
       pub kind: SignalKind,
       /// Seconds since 1970.
       pub at: f64,
       /// Whether PRIORITY_BOOST_SECS is added.
       pub boosted: bool,
   }

   /// The newest of `signals`, with the boost, and the index of the
   /// signal that gave it; `None` for none.
   pub fn score(signals: &[Signal]) -> Option<(f64, usize)>;

   /// Whether a score is on the active side of the line at `now`.
   pub fn active(score: f64, now: f64) -> bool; // now - score <= PLAN_FRESH_SECS
   ```

2. `flankr_companion::policy::PLAN_FRESH_SECS` becomes
   `pub use libflankr_proto::tasks::PLAN_FRESH_SECS`, so its path is
   unchanged. The app's `PRIORITY_BOOST_SECS` is removed in favour of
   the shared one.
3. The app's `project_score` keeps gathering what it knows, including
   swipes and its event history, but now as a list of `Signal`s, and
   calls `tasks::score`. The order it gives doesn't change.

### 2.3 `tasks.list`, on the local socket

1. A new method, `tasks.list`, is answered on the harness protocol (the
   local socket `flankr ctl` uses), not on the link. Params:
   `{ "all": bool }`, default `false`.
2. The daemon gathers the same inputs the app gets: the plan policy's
   overview (`overview_of` in `src/plugins/policy/mod.rs`) and the
   agents `agents.list` would return. From them it builds one row per
   project:
   - **Which projects:** every project root with a plan in the
     overview, as the app lists them. With `all`, also every folder
     where a non-shell agent runs and no plan is shown, with
     `listed: false`.
   - **Signals**, as the 08:54 EST amendment describes them:
     - each non-shell agent whose `foreground_cwd` or `cwd` lies in
       the root: `Working` at now, or else `LastActivity` at its
       `last_activity`;
     - each plan's `updated_at`: `PlanUpdated`;
     - each linked agent's `pending_question.ts`, and each link's
       `last_decision` of `ask`: `Asked`, boosted;
     - each plan with a task, or a link whose last decision is
       actionable: `Task` at that decision's `at`, else the plan's
       `updated_at`, boosted.
3. The result:

   ```rust
   pub struct TasksList {
       /// When it was computed, RFC 3339.
       pub at: String,
       pub rows: Vec<TaskRow>,
   }

   pub struct TaskRow {
       /// The root's folder name.
       pub project: String,
       pub root: String,
       /// The score, RFC 3339; None with no signal.
       pub score: Option<String>,
       /// Within PLAN_FRESH_SECS of `at`.
       pub active: bool,
       /// False for a folder only `all` added.
       pub listed: bool,
       /// The signal that set the score.
       pub decided_by: Option<SignalRow>,
       pub signals: Vec<SignalRow>,
       pub agents: u32,
       pub plans: u32,
       pub waiting: u32,
   }

   pub struct SignalRow {
       pub kind: SignalKind,
       /// RFC 3339, before the boost.
       pub at: String,
       pub boosted: bool,
       /// What gave it: a pane id, or a plan's path relative to the root.
       pub from: String,
       /// For `LastActivity`, the agent's `activity_source`.
       pub source: Option<String>,
   }
   ```

   These types live in `libflankr_proto::tasks`, beside `Signal`. Rows
   are ordered by score, newest first; rows with no score come last, by
   name.
4. **What the daemon doesn't know.**
   - Swipes are kept by each app, not the daemon. A card swiped in the
     app can rank lower there than in `flankr tasks`.
   - The app's confirmation events only count when the daemon's link
     records the same decision.
   `flankr tasks` says this in one line under its table.

### 2.4 `flankr tasks`

1. `flankr tasks [--listen <flankr.sock>] [--all] [--json]` calls
   `tasks.list` and prints the result.
2. Text output is one line per row, the active rows first, then a line
   of dashes, then the rest:

   ```
   flankr         now        working       claude · flankr-desktop   7 agents  3 plans
   rules          2h ago     plan updated  docs/design/…              2 agents  1 plan
   ---------------------------------------------- older than 3 days
   libhardline    5d ago     last message  claude                     4 agents  1 plan   1 waiting
   ```

   The columns are:
   - the project;
   - the score's age (`now` within a minute, else `Nm`, `Nh` or `Nd ago`);
   - the deciding signal, in words, with "(+1d)" when it was boosted;
   - where that signal came from;
   - the counts.

   A `last activity` signal whose source is `file` reads "file
   written", so a time that isn't a message is never shown as one.
3. `--json` prints `TasksList` as JSON, pretty-printed, and nothing
   else on stdout.
4. When the daemon isn't running, or is older and answers "unknown
   method", it exits with 1 and the same message `flankr ctl` gives.

## 3. Versions

| What | From | To | Why |
| --- | --- | --- | --- |
| libflankr_proto | 0.5.18 | 0.5.19 | Additive: the `tasks` module, and an appended optional field on `AgentInfo`. |
| The daemon | 0.12.8 | 0.12.9, then 0.12.10 | Patch (held): the message times (step 2), then `tasks.list` and `flankr tasks` (step 3). |
| flankr-companion | 0.8.20 | 0.8.21 | Patch (held): `PLAN_FRESH_SECS` re-exported, its path unchanged. |
| The app | 0.8.14 | 0.8.15 | Patch (held): the shared score, and a Fixed entry for the corrected times the daemon now sends. |

## 4. Steps

1. **libflankr_proto 0.5.19.** Add the `tasks` module (2.2 item 1 and
   2.3 item 3's types) and `AgentInfo::activity_source`. Tests:
   - `score` takes the newest signal after the boost and gives the
     deciding index;
   - `active` holds at exactly three days, and not a second after;
   - `TasksList` round-trips through JSON;
   - an `AgentInfo` without `activity_source` still parses.

   **Done when:** `cargo test -p libflankr_proto` passes, and the
   `VERSIONS.md` entry is written.

2. **The daemon 0.12.9: the last message's time.**
   - Add `SessionReader::last_message`, and the Claude Code reader's
     override with its cache (2.1 items 1 to 3).
   - `sessions::activity` uses it (item 4).
   - `agents.list` fills `activity_source` (item 6).
   - Tests:
     - a fixture session ending in `tools-used` and `derived-from`
       records gives its last `assistant` entry's time with source
       `message`;
     - one with no message in its last 1 MiB gives the modification
       time with source `file`;
     - a subagent's newer message wins.
   - `UPDATES.md` entry.

   **Done when:** on the Mac mini, after a restart, no agent in
   `flankr ctl agents.list` reports 2026-12-02T08:36:11Z unless its last
   message is then. The three agents checked by hand match their last
   messages. All of this is recorded in `out/active_tasks/LOG.md`.

3. **The daemon 0.12.10: `tasks.list` and `flankr tasks`.**
   - The method (2.3), the command (2.4), its usage line in
     `flankr --help`, and the `UPDATES.md` entry.
   - Tests:
     - the rows' order and `decided_by` for a fixture overview and
       agent list: a working agent, an old question boosted past an
       idle project, a stale project below the line;
     - `--all` adds an unlisted folder;
     - the text output for that fixture.

   **Done when:** `flankr tasks` and `flankr tasks --json` on the Mac
   mini list flankr first. The older projects appear below the line
   with their real last-message dates. Both outputs are saved under
   `out/active_tasks/`.

4. **flankr-companion 0.8.21, and the app 0.8.15.**
   - flankr-companion re-exports `PLAN_FRESH_SECS` (2.2 item 2).
   - The app's `project_score` builds `Signal`s and calls
     `tasks::score` (item 3).
   - A test checks that, for a fixture with no swipes, the app's
     project order equals the order `tasks.list` gives for the same
     overview and agents.
   - The `apps/UPDATES.md` entry, under Fixed: idle agents no longer
     show activity from when nothing was said.

   **Done when:** the tablet and the MacBook, on 0.8.15 with the daemon
   at 0.12.10, show Active tasks in the order `flankr tasks` prints,
   for projects with no swiped cards. The owner confirms this.

## 5. Open questions

1. Should `flankr tasks` take `--follow`, reprinting when the order
   changes? Recommended: not now; `watch flankr tasks` does it.
2. Should the codex and agy readers also read their last message's
   time? Recommended: not in this plan. Neither appended records in
   this case, and their formats differ.
3. Should a card show "file written" when its time came from the
   file? Recommended: no. After step 2 that is rare, and
   `flankr tasks` shows it.
4. Should the daemon learn the app's swipes, so the two orders always
   agree? Recommended: no. A swipe belongs to the device it was made
   on.

## Amendment — 2026-12-08 01:57 EST: approved, with only active projects and plans shown

The owner approved this plan on 2026-12-08 ("yes, approve it and start
step 1"), with the change they asked for: "we should only see active
tasks/plans if they've been changed recently enough to score above the
threshold". The status stays `Draft` until the commit that implements
step 1 sets `In implementation`. This amendment adds to the body as
follows, and replaces what it names.

1. **Active tasks shows only active projects** (adds 2.5). A project is
   listed only while `tasks::active(score, now)` holds for its score
   (2.2). The dotted divider, the inactive projects under it and the
   folds go: plan 20261116_02's decision 2.4 items 1 and 2 (the divider
   and the projects below it) and its 2026-12-06 23:21 EST amendment
   (projects fold, quiet ones start folded at the bottom) are replaced
   for the app by this item, and the code that keeps each project's fold
   is removed. A project comes back when a new signal (a message, a plan
   updated, a question asked, a task) makes its score active again. With
   no active project, the screen says "Nothing active in the last 3
   days."
2. **Plans are filtered the same way** (adds 2.5). Within a listed
   project, a plan is shown only while its own score is active: the
   newest of its `PlanUpdated` signal and the `Asked` and `Task` signals
   that belong to it, with their boost, so a plan waiting on a question
   stays for three days from the question plus the one-day boost. Older
   plans in an active project are not shown.
3. **`flankr tasks` lists only active projects** (replaces 2.3 item 2's
   "Which projects" and 2.4 item 2's layout). `tasks.list` with `all:
   false` returns only rows whose `active` holds. With `all: true` it
   also returns the projects that aren't active and the folders where a
   non-shell agent runs with no plan (`listed: false`). The text output
   prints the active rows; with `--all`, a line of dashes and then the
   rest. `--json` returns what `tasks.list` returned.
4. **Versions** (replaces section 3's table):

   | What | From | To | Why |
   | --- | --- | --- | --- |
   | libflankr_proto | 0.5.18 | 0.5.19 | Additive: the `tasks` module, and an appended optional field on `AgentInfo`. |
   | The daemon | 0.12.8 | 0.12.9, then 0.12.10 | Patch (held): the message times (step 2), then `tasks.list` and `flankr tasks` (step 3). |
   | flankr-companion | 0.8.20 | 0.8.21 | Patch (held): `PLAN_FRESH_SECS` re-exported, its path unchanged. |
   | The app | 0.8.17 | 0.8.18 | Patch (held): the shared score, the corrected times the daemon sends, and only active projects and plans shown. |

5. **Open questions** (section 5), settled as recommended: no
   `--follow`; the codex and agy readers keep the modification time; a
   card doesn't show "file written"; the daemon doesn't learn the app's
   swipes.
6. **Step 4** (adds to it): items 1 and 2 in the app, with tests that a
   project and a plan just over three days old aren't listed and that a
   new signal brings each back. Its **Done when:** adds: projects and
   plans older than three days don't appear.

## Amendment — 2026-12-08 01:59 EST: implementation started; the document is now immutable

Implementation has started with step 1, libflankr_proto 0.5.19, in the
commit that sets `status: In implementation`. This document is now
immutable: it changes only on the owner's explicit instruction.
Departures are recorded in `CHANGES.md`.

## Amendment — 2026-12-08 18:38 EST: a plan being built ranks first; plans otherwise keep their place

The owner asked for this on 2026-12-08: "a plan being worked on (has an
active agent working on it) ranks higher, but not being actively built
doesn't mean it should be ranked lower or excluded", and approved it
("yes, write the amendment and continue step 4"). It replaces item 2 of
the 2026-12-08 01:57 EST amendment ("Plans are filtered the same way").

1. **A plan's own signals include its linked agents** (replaces 01:57
   item 2's list of a plan's signals). A plan's own score is the
   newest of its `PlanUpdated` signal, the `Asked` and `Task` signals
   that belong to it, with their boost, and each of its linked agents'
   own signal as 2.2 gives it: `Working` at the present while the agent
   is working, else its `LastActivity`. Signals only add; a plan with
   no linked agent, or one whose agents are idle, is scored on the rest
   as before and is not lowered for it.
2. **A plan being built is shown first** (adds 2.5). Within a listed
   project, the plans with a linked agent working now come first; the
   others keep the order they have without this amendment. Being worked
   on only raises a plan; it never moves the others below where they
   would otherwise be.
3. **What hides a plan** (replaces 01:57 item 2's "Older plans in an
   active project are not shown"). A plan in a listed project is hidden
   only when its own score (item 1) is not active: none of its signals
   is within three days, counting the one-day boost. A new signal brings
   it back.
4. **`flankr tasks` counts plans the same way** (adds to 01:57 item 3).
   A row's `plans` counts the project's plans whose own score, as item
   1 gives it, is active.
5. **Versions** (adds to 01:57 item 4's table): the daemon also goes
   from 0.12.12 to 0.12.13, a patch (held), for item 4. The app stays
   at 0.8.18, which carries items 1 to 3.
6. **Step 4** (adds to it, beside 01:57 item 6): tests that a plan with
   a working agent is shown first, that a plan with no agent and a
   recent signal keeps its place, and that a plan with no signal in
   three days is hidden and comes back after a new one.
