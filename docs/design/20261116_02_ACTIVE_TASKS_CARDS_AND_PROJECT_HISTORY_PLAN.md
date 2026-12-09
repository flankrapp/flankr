---
title: Active tasks cards, project history and non-overlapping input layout
date: 2026-11-16
status: In implementation
covers:
  - "The Active tasks overview as a vertically scrolling sequence of session-log-style cards, with dynamic heights and one non-overlapping hit map for every card, expandable section and owner-input control"
  - "Policy text shown only while a policy decision is actionable, except that the last stop decision remains visible as the terminal outcome"
  - "The latest five eligible plans in each project, excluding Superseded and Consolidated plans and dropping older untouched plans after three days unless they are In implementation or have an active task"
  - "Active projects first, a dotted divider, inactive projects after it, and no project disclosure; the only inactive-task disclosure is for inactive tasks that still have allocated sessions under the project root"
  - "No change to the answer, confirmation, agent-focus or plan-policy actions used by the current Active tasks screen"
sources:
  - "Owner (2026-11-16): plan an improved active tasks screen using the scrolling card layout used in session log screens, preventing any overlap between expandable sections, input requests, etc. (screenshot in 3s, look at the bottom of the screen above the butons). cards that don't have an active policy (other than stop) don't need to show the policy. the last 5 plans for each project should be shown that aren't in superceded or consolidated-by status, unless they are untouched in 3 days and aren't being implemented (no active task references them). the inactive projects should be below a dotted line with the disclosure only used for inactive tasks which still have allocated sessions within the project/dirs"
  - "The current app at apps/companion/src/overview/plan_list.rs: fixed-height Item rows, EVENT_H buttons, project and inactive disclosures, one shared hit lookup, and PlanList's existing Scroll"
  - "The session-log implementation at apps/companion/src/agent.rs: Flow rows/fills/buttons, dynamic card_block heights, card expansion taps, viewport clipping, and the existing Scroll physics"
  - "The current policy data at crates/flankr-companion/src/policy.rs and src/plugins/policy/overview.rs: plan groups, project roots, linked panes, policy decisions, task flags, statuses and plan discovery"
related:
  - docs/design/20261114_01_ACTIVE_TASKS_OVERVIEW_PLAN.md
  - docs/design/20261112_03_ACTIVE_PLANS_HOME_VIEW_PLAN.md
  - docs/design/20261112_02_PLAN_POLICY_AGENT_PLAN.md
  - docs/design/20261022_03_HARNESS_PROTOCOL_PLAN.md
---

# Active tasks cards, project history and non-overlapping input layout

## 1. Why

Active tasks has become the overview, but its rows use fixed heights. A long
policy line, an expandable section, or an answer request can therefore meet
the next row or the bottom controls. The session log already solves the same
class of problem with a vertical flow of cards whose content determines its
height and whose controls are placed after the content. Active tasks should use
that layout model instead of adding more fixed row exceptions.

The overview also needs enough recent plan history to explain a project after
its current task is quiet. That history must not bury active work or turn every
old project into another disclosure tree.

## 2. Decisions

### 2.1 The screen is one scrolling card flow

1. Keep `PlanList` as the owner of the Active tasks state, `ListHit` as the
   action vocabulary, and `controls::scroll::Scroll` as the one scrolling and
   fling implementation. Replace its fixed-height `Item` composition with a
   card flow shaped like the session log's `Flow`: rows, fills, buttons, fold
   taps and a computed `height` in content coordinates.
2. Each project contributes a project heading, then plan cards. A plan card's
   layout cursor advances through its title, status, agent/session summary,
   policy line when eligible under 2.2, events, expandable details and answer
   or confirmation controls. Every block returns the y-coordinate after its
   own content; no block places a control at a fixed offset from a row whose
   text may wrap.
3. A card stores its content-space top and height plus its local rows, fills,
   buttons and expansion taps. The screen assembles the cards at their actual
   tops, translates them by the scroll offset, clips drawing to the viewport,
   and registers only controls whose translated rectangles intersect the
   viewport. A card's fold/expand tap is considered after its buttons and
   answer controls, matching the session log's hit priority.
4. Expanding or folding a card or one of its sections invalidates layout,
   recomputes every following top and the scroll extent, then rebuilds the hit
   map before the next input can be handled. The bottom controls remain the
   overview chrome; the list viewport ends above them and no list hit is
   created outside it.
5. Use the session log card geometry and spacing: rounded card fill and shadow,
   coloured leading edge, title followed by wrapped content, and action
   buttons below the content. Reuse the existing terminal glyph/spinner and
   theme colours. Do not duplicate scroll physics or introduce a second
   screen-level overlay for input requests.

**Done when:** a long plan title, multiline event, expanded details section,
and two adjacent answer/confirmation requests lay out as separate cards with
no intersecting card, button or fold rectangles; changing one expansion moves
every later card and its hit rectangles together; a scripted scroll at the
bottom leaves the last card above the overview buttons.

### 2.2 Policy visibility and input cards

1. Treat a policy decision as actionable while it can still cause an action in
   the current view: an `ask` decision with its Continue/Open controls, or a
   `continue` decision whose confirmation is unresolved. A resolved or stale
   `continue`/`ask` line is omitted from the plan card.
2. Keep the newest `stop` decision as a compact terminal outcome even when it
   has no live control. This is the exception to the omission rule, so a card
   can explain why work stopped without claiming that a stop is waiting for
   input.
3. Render an owner question or confirmation as an explicit card section with
   its wrapped request followed by its buttons. The section owns the complete
   vertical span of its text and controls. It uses the existing `Answer`,
   `Confirm` and `Continue` hits and does not share a rectangle with the plan
   fold tap or the bottom bar.
4. Keep the current answer/confirmation dispatch and pressed-state behaviour;
   this plan changes placement and visibility, not what an action sends.

**Done when:** inactive policy lines disappear from cards, a stopped task still
shows its stop reason, actionable policy and agent questions remain answerable,
and long input text never overlaps another section or the bottom buttons.

### 2.3 Which plans are shown

1. Extend the policy overview's plan metadata with an additive `updated_at`
   value in a machine-comparable form. The daemon derives it from the plan's
   newest amendment, falling back to the plan date/filename date when there is
   no amendment; it sends no plan body. The client treats a missing value as
   oldest, preserving compatibility with older daemons.
2. For each project root, first remove plans whose status base is `Superseded`
   or `Consolidated`. Sort the remaining plans by `updated_at` descending,
   then by path descending as a stable tie-breaker, and retain at most five.
3. A retained plan is hidden only when all of these hold: its update is older
   than three days, its status base is not `In implementation`, and its
   overview row has no active task reference. An active task reference is the
   policy task flag, not merely a historical agent or event. A plan in
   `In implementation` remains visible even with no current session, so its
   project history does not vanish while its agent is between turns.
4. The daemon's overview refresh replaces the cached plan metadata with the
   current project's plan set before applying this selection. Missing files
   must disappear; stale cache entries must not keep old cards alive.
5. Preserve each plan's project root and linked sessions. A linked policy pane
   is an allocated session for its plan. The client also uses the existing
   project-root directory test for sessions whose cwd is below the project
   root when deciding whether an inactive task has allocated sessions.

**Done when:** tests cover separate five-plan limits per project, status-base
exclusion, the three-day boundary, the In implementation exception, the active
task exception, stable ties, missing metadata from an older daemon, and cache
replacement after a plan disappears.

### 2.4 Project order and inactive-task disclosure

1. Classify a project as active when at least one retained plan has an active
   task, an actionable owner input, a working/recent allocated session, or an
   active policy decision. Keep active projects in the current activity order.
2. Draw a non-interactive dotted divider after the last active project when an
   inactive project follows. The divider is visual only and has no hit area.
3. Draw inactive project headings below the divider without a project-level
   disclosure. A project heading remains visible so its recent plan history
   can be found without opening a second container.
4. For an inactive project, show its retained plan cards in compact form. Use
   the one disclosure row only for the subset of inactive task cards that
   still have allocated sessions under the project root; the disclosure opens
   and closes that subset per project for the current app session. A plan with
   no allocated session is not placed behind that disclosure. Active cards are
   never put behind it.
5. Keep **Not on a plan** after project groups. Its sessions continue to use
   the existing agent/event actions, but it does not create a project
   disclosure or move above the dotted inactive-project boundary.

**Done when:** active projects precede inactive projects, exactly one dotted
separator appears when both classes exist, project headings themselves have no
inactive disclosure, and only inactive task cards with allocated sessions are
hidden by/opened through the disclosure.

## 3. Implementation steps

### Step 1 — freeze the card-flow contract and selection fixtures

Add the policy metadata and client-side fixture types needed to express
`updated_at`, retained plans, allocated sessions, active policy and project
classification. Keep the existing wire fields and action variants; new fields
are optional for older daemons.

**Done when:** selection and policy-display tests describe the requested
boundary cases without drawing code changes.

### Step 2 — replace fixed rows with dynamic task cards

Refactor `apps/companion/src/overview/plan_list.rs` around the card-flow layout
from 2.1. Keep the public `PlanList` methods used by `lib.rs`, but make layout,
drawing and hit testing consume computed card heights and clipped local
controls. Add expansion state for card sections and the per-project inactive
task disclosure.

**Done when:** the Active tasks screen's scripted layout tests prove disjoint
rectangles and stable hits after expansion, collapse, scroll and viewport
changes.

### Step 3 — apply plan history, policy and project placement

Update the policy overview producer and `flankr-companion::policy` join to
carry plan freshness and all eligible recent plans. Apply the five-plan and
three-day rules, omit non-actionable policy text except stop, and place
projects around the dotted divider with the restricted disclosure.

**Done when:** daemon and companion tests prove the same plan set and project
classification for active tasks, stale history, closed statuses and allocated
sessions.

### Step 4 — integrate the visual surface

Update app copy only where the new card labels or disclosure wording needs
reader-facing text. Preserve the existing answer, confirmation, continue,
focus, refresh and plan-policy calls. Bump the app and daemon versions and
append their user-facing changelog entries in the commits that move each
component onto the new overview contract.

**Done when:** the new screen builds with no protocol-action changes, and the
README decision row and plan status record the implemented steps.

### Step 5 — visual and interaction evidence

Run the existing scripted app tests with a project containing a long card,
expanded sections, an active question, a confirmation and a stopped policy.
Capture the bottom-of-screen state above the buttons and one scrolled inactive
project state on a device or the scripted renderer. Record the run under
`out/` with a dated evidence log; redact pairing URLs and session contents.

**Done when:** the evidence shows no card/section/input overlap, the bottom
controls remain clear, active projects are above the dotted line, and the
inactive-task disclosure contains only inactive tasks with allocated sessions.

## Amendment — 2026-12-06 20:43 EST: approved, to be built on the desktop line

The owner approved this plan, verbatim: "build it here, keep the commits
separate like we do with everything else, so they can cherry-pick easily".
The owner's earlier words, on the Mac test build's overlapping rows: "plan_list
should use the same ribbon of cards approach, so each element gets a
certain amount of vertical height".

1. It is built on the desktop line. Each step's work is in commits of one
   package each (the daemon, flankr-companion, the app), and documents in
   their own, so each can be cherry-picked onto main without the desktop
   work.
2. The ribbon is the session log's (`apps/companion/src/agent.rs`, the
   ribbon of the session outline plan's 23:54 EDT amendment), as decision
   2.1 says. Each card is laid out once, at its own height, and cached.
   Its top is the sum of the heights above it. Nothing is placed by a
   fixed offset from a row above it. The app's 0.8.6 fix of the rows'
   placement (`place` in `plan_list.rs`) is replaced by this.
3. Nothing else in the plan changes. Its status becomes
   `In implementation` in the commit that starts step 1.

## Amendment — 2026-12-06 20:48 EST: implementation started

Implementation has started with step 1, in flankr-companion 0.8.18. The
status is `In implementation`, and this document is now immutable; it
changes only on the owner's explicit instruction.

## Amendment — 2026-12-06 20:50 EST: a plan with no update time, and the five places

On the owner's instruction ("Yes, write those two changes as one
amendment"), after step 1 showed how decision 2.3 read literally would
behave.

1. **A missing `updated_at` (replaces decision 2.3 item 1's last
   sentence, "The client treats a missing value as oldest").** A plan
   whose row has no `updated_at` (from a daemon older than step 3) is
   treated as fresh: it is never hidden by the three-day rule. Among the
   others it still sorts as oldest, then by path. Read literally, every
   Draft plan with no task would be hidden for anyone with an older
   daemon, so they would see fewer plans than today.
2. **The five places (replaces decision 2.3 items 2 and 3's order).**
   For each project root, after removing `Superseded` and `Consolidated`
   plans:
   1. Every plan that is `In implementation`, or has an active task
      (the policy task flag), is shown, however many there are and
      however old.
   2. The remaining places, up to five in all, are filled from the
      other plans: newest `updated_at` first, ties by path descending,
      each hidden if older than three days (item 1 aside).
   3. When the plans of step 1 are five or more, no other plan is shown.

   Read literally, the five-plan cut came before the exceptions, so an
   `In implementation` plan or one with an active task could be dropped
   as the sixth newest.
3. **Step 1's rules change with it.** `place_plans` and its tests in
   flankr-companion follow items 1 and 2, in step 3's commits:
   `missing_updated_at_is_oldest` becomes a test that such a plan is
   kept, and a new test shows an `In implementation` plan kept as the
   sixth newest. Decision 2.3's Done when holds with these readings.

## Amendment — 2026-12-06 23:21 EST: projects fold, and quiet ones start folded at the bottom

On the owner's instruction, verbatim: "the full project should be
foldable, and older projects with no activity (after the recent fix)
should be folded by default and pushed down the list". Step 3 had read
"no project disclosure" as no fold on a project at all
(`CHANGES.md`, 2026-12-06 22:31 EST).

1. **Decision 2.4 item 3 and the covers line "no project disclosure"
   (replaced).** A project heading folds and unfolds its whole project:
   every card under it, the inactive-task disclosure included. The
   heading's arrow to the project's main agent stays, and its tap is
   apart from the fold's, as now.
2. **The default.** An active project (decision 2.4 item 1, after step
   3's rules) starts open. An inactive project starts folded. A fold the
   owner sets by tapping is kept per project root for the app's run and
   wins over the default. A project that becomes active is opened unless
   the owner folded it while it was active. "Not on a plan" folds the
   same way and starts open.
3. **Order below the divider (adds to decision 2.4 item 2).** Inactive
   projects are ordered by their newest activity, newest first: the
   latest of their plans' `updated_at` and their sessions' last
   activity. A project with neither goes last, by name. So the oldest
   quiet projects are at the bottom. Active projects keep their order
   above the divider.
4. **Done when (adds to decision 2.4's).**
   - A tap on a project heading folds and unfolds the whole project.
   - Inactive projects start folded and active ones open.
   - The owner's fold survives a refresh.
   - Inactive projects are ordered newest activity first.

   Each is shown by a test in the app's plan_list tests.

## Amendment — 2026-12-07 08:01 EST: stale questions, active order, and swiping a card to inactive

On the owner's instruction. The owner reported, verbatim: "the active
tasks tab is listing a game project which hasn't been modified in more
than a week as the first entry, just because it has an open question".
To the proposal of items 1 and 2 the owner said, verbatim: "yes, also
swiping off an active tasks card should move it to inactive and with
the open question just an indicator on the card, not something that
grabs notice".

1. **Owner input has an age limit (replaces "an actionable owner input"
   in decision 2.4 item 1).** A question, confirmation or policy "ask"
   waiting on the owner makes its card active only while the agent it
   waits on was last active within three days, the window decision 2.3
   uses for plan history. The last activity is the agent's newest
   activity time as `newest_activity` reads it (the 23:21 EST amendment,
   item 3). An agent with no activity time counts as older. An older
   waiting input leaves the card's activity to the other conditions
   (task, a working or recent session, an actionable policy decision).
2. **Active projects are ordered too (replaces "Keep active projects in
   the current activity order" in decision 2.4 item 1, and "Active
   projects keep their order above the divider" in the 23:21 EST
   amendment, item 3).** Active projects are ordered by their newest
   activity, newest first, by the same rule as inactive projects below
   the divider, with ties and projects with none by name.
3. **Swiping an active card makes it inactive (replaces, for plan cards,
   the 2026-11-13 01:07 EST amendment's item 3, a swiped task hidden).**
   A sideways swipe on a plan's card no longer hides it. The card stays
   where an inactive card goes: compact, behind its project's
   inactive-task disclosure when it has an allocated session, and its
   project counts as inactive if no other card of it is active, so the
   project folds and sorts below the divider by items 1 and 2 and the
   23:21 EST amendment. The swipe holds until something new happens on
   the card after it: a new waiting input, a new event row, a task state
   change, or an agent's activity time later than the swipe. Then the
   card is judged by item 1 and decision 2.4 again. A swipe on an
   inactive card does nothing. "N hidden · Show" no longer counts plan
   cards. Event rows keep their own swipe (the 01:07 EST amendment,
   item 2). Swipes are kept for the app's run, as hidden tasks were.
4. **A waiting input on an inactive card is an indicator (adds to
   decision 2.2).** On a card that is inactive, by item 1's age limit or
   by item 3's swipe, a waiting question, confirmation or ask is not
   drawn as its full row with its buttons. It is one dim line in the
   card's secondary ink, "? Asking" for a question and "? Confirm" for
   a confirmation or ask, at the card's normal text size, with no
   accent colour, no sound and no badge. A tap on it opens the agent,
   where it can be answered. An active card draws its waiting input as
   now.
5. **Done when (adds to decision 2.4's).** Tests in the app's plan_list
   tests show:
   - a project whose only activity is a question older than three days
     is inactive, sorts below the divider, starts folded, and its card
     shows the dim indicator and no buttons;
   - active projects are ordered newest activity first;
   - a swiped active card becomes inactive and stays listed, and its
     project moves below the divider when it was its only active card;
   - a new event or activity after the swipe makes the card active
     again.

## Amendment — 2026-12-07 08:04 EST: a waiting question as a dated event, and three days as priority

On the owner's instruction, verbatim: "we should see an event when the
question was asked, it's not just a state, this will tell us if it's
recent. the three day rule shouldn't be a hard rule, but a
prioritization on the active tasks pane". The owner agreed to the
proposal of items 1 to 4 below.

1. **A waiting question is an event (adds to decision 2.2).** A
   question waiting on the owner is drawn on its card as an event row
   with the time it was asked, "Asked · <question> · <time>", its time
   written as the card's other event rows write theirs. The time is the
   session's pending question's `ts` (`PendingQuestion::ts`, RFC 3339).
   A question known only from the agent's turn (`Turn::Asking`, no
   pending question) takes the agent's last activity time. Confirmations
   and policy asks keep their event rows and times as now.
2. **No hard three-day rule (replaces the 08:01 EST amendment's
   item 1).** A waiting question, confirmation or ask makes its card and
   project active, as decision 2.4 item 1 says, whatever its age. For
   the order of active projects (the 08:01 EST amendment, item 2), a
   waiting input counts as activity at the time it was asked, not at the
   present. So a project whose only activity is a question from a week
   ago sorts last among the active projects, still above the divider.
   `newest_activity` takes the asked times in with its other times.
3. **Older than three days, it is an indicator (replaces the 08:01 EST
   amendment's item 4 "by item 1's age limit").** A waiting input asked
   more than three days ago is drawn as item 4's dim line ("? Asking",
   "? Confirm"), without buttons, its tap opening the agent; item 1's
   event row still says when it was asked. A newer one is drawn in full
   with its buttons. On a swiped card (the 08:01 EST amendment, item 3)
   the dim line is drawn whatever its age.
4. **Swiping is unchanged:** the 08:01 EST amendment's item 3 stands.
5. **Done when (replaces the 08:01 EST amendment's item 5).** Tests in
   the app's plan_list tests show:
   - a waiting question's event row with its asked time;
   - a project whose only activity is a week-old question is active,
     sorts after an active project with recent activity, and its card
     shows the dim line and no buttons;
   - a question asked within three days is drawn in full with its
     buttons;
   - active projects are ordered newest activity first;
   - a swiped active card becomes inactive and stays listed, its project
     moves below the divider when it was its only active card, and its
     waiting input is the dim line;
   - a new event or activity after the swipe makes the card active
     again.

## Amendment — 2026-12-07 08:52 EST: a project is active when an agent in its folder is

On the owner's instruction. With the app 0.8.13 the owner reported,
verbatim: "still at top". A project was active only through its plan
cards (decision 2.4 item 1), so a project whose busy agents are linked
to no plan, and are listed under Not on a plan, stayed below the
divider, and the projects whose only activity was an old waiting
question were the only active ones and came first. The owner agreed,
"yes", to the proposal written here.

1. **Decision 2.4 item 1 (adds a condition).** A project is also active
   when an agent whose working folder lies in the project's root,
   whether linked to one of its plans or not, shells left out, was
   active within three days: its last activity, as `newest_activity`
   reads it (the 23:21 EST amendment, item 3), is no more than three
   days before the present. The agent's own card stays where it is
   (under Not on a plan when it is linked to no plan); only its
   project's activity changes.
2. **Nothing else changes.** Active projects are ordered newest activity
   first (the 08:01 EST amendment, item 2, with the 08:04 EST
   amendment's asked times), so a project with recent agents comes
   before one whose only activity is an old waiting question; both stay
   above the divider. Waiting inputs older than three days stay the dim
   line (the 08:04 EST amendment, item 3). A swiped card (the 08:01 EST
   amendment, item 3) does not make its project inactive while such an
   agent keeps it active.
3. **Done when (adds).** A test in the app's plan_list tests shows a
   project with no active plan card and an agent in its folder active
   within three days is active, and sorts before a project whose only
   activity is a week-old waiting question; with that agent last active
   four days ago, the project is inactive.

## Amendment — 2026-12-07 08:54 EST: one age and priority score per project

On the owner's instruction, verbatim: "it should be an overall
age/priority score", and, to the proposal written here, "yes, flankr and
flankr-desktop are actively being worked on. weite it". This replaces
the 08:52 EST amendment, which was not implemented, and the rules below
that it names.

1. **The score (replaces decision 2.4 item 1's classification, the 23:21
   EST amendment's item 3, the 08:01 EST amendment's item 2 and the
   08:04 EST amendment's item 2).** Each project's score is a time in
   seconds since 1970, its effective last activity: the newest of these
   signals of the project.

   | Signal | Counts as |
   | --- | --- |
   | An agent whose working folder lies in the project's root, linked to a plan or not, shells left out, working now | the present |
   | Such an agent otherwise | its last activity, as `newest_activity` reads it |
   | A plan's `updated_at` | that time |
   | A waiting question, confirmation or policy ask on one of its cards | the time it was asked (the 08:04 EST amendment, item 1) plus one day |
   | A plan card with an active task, or an actionable policy decision | its card's newest event time plus one day; with none, the plan's `updated_at` plus one day |

   The one day is `PRIORITY_BOOST_SECS = 86 400`. A swiped card's
   signals (the 08:01 EST amendment, item 3) count without it, until
   the swipe ends.
2. **Order.** Projects are ordered by score, newest first, ties and
   projects with no score by name, those with none last. Not on a plan
   stays last. Scores are kept as last sorted while a finger is down,
   as the order already is.
3. **The divider (replaces decision 2.4 item 2's "after the last active
   project").** A project is active when its score is no more than three
   days (`PLAN_FRESH_SECS`) before the present, and inactive otherwise.
   The dotted divider goes between the last active project and the
   first inactive one. Active projects start open and inactive ones
   folded, the owner's fold winning, as the 23:21 EST amendment's item 2
   says. A card's own activity (decision 2.4 item 4, the compact form
   and the inactive-task disclosure) is unchanged.
4. **Unchanged:** the dim line for a waiting input asked more than three
   days ago or on a swiped card (the 08:04 EST amendment, item 3), and
   the asked-time event row (its item 1).
5. **Done when (replaces the 08:52 EST amendment's item 3 and the 08:04
   EST amendment's item 5 bullets on order and activity).** Tests in the
   app's plan_list tests show:
   - a project with an agent working now, linked to no plan, sorts
     first and is active;
   - a project whose only activity is a week-old question, with its
     agent last active five days ago, is inactive, below the divider,
     folded, with the dim line;
   - a question asked yesterday puts its project above one whose agent
     was last active an hour ago;
   - a swiped card's question loses its day, and gets it back when the
     swipe ends;
   - with every project the same score, they are ordered by name.

## Amendment — 2026-12-07 08:55 EST: the waiting-input indicator's words and colour

On the owner's instruction, verbatim: "something like 1 question from
agent/Claude small text in yellow".

1. **The indicator's text and look (replaces the 08:01 EST amendment's
   item 4 "? Asking" and "? Confirm" wording, ink and size, as the 08:04
   EST amendment's item 3 uses them).** Where a card draws its waiting
   input as the indicator (asked more than three days ago, or on a
   swiped card), it is one line, "N question from <agent>" or "N
   questions from <agent>", with "confirmation" and "confirmations" for
   a confirmation or a policy ask, one line per agent. <agent> is the
   agent's shown name as the card names it (its `name`, else its kind,
   "Claude"). It is drawn at the list's small size (`DIM_PT`, 11 pt) in
   the yellow the app already uses for an agent waiting on the owner,
   with no buttons, no badge and no sound. Its tap opens the agent, as
   before. The Asked row (the 08:04 EST amendment, item 1) is unchanged.

## Amendment — 2026-12-08 19:24 EST: a worktree with plans of its own is its own project

The owner asked for this on 2026-12-08 ("flankr-desktop isn't named as
a project at all and we're working on open plans in it") and approved
it ("yes"). A long-lived worktree's branch can carry plans that never
reach the main checkout; under plan 20261112_02's decision 2.8 item 2
they were read from nowhere, so neither Active tasks nor `flankr tasks`
listed them, and the worktree's agents counted for the main project.
This amendment adds to 2.3 and 2.4, and replaces 20261112_02's 2.8
item 2 where a worktree has plans of its own; its decisions are still
judged against the main checkout's plans, as 2.8 item 2 says.

1. **A worktree with plans of its own is a project.** A worktree of a
   project (one `git worktree list --porcelain` names, past the first
   entry) whose `docs/design/` has plans whose file names the main
   checkout's `docs/design/` lacks is its own project: its root is the
   worktree's folder, its name the folder's last component (for
   example `flankr-desktop`).
2. **Its plans.** That project lists the plans missing from the main
   checkout, read from the worktree, with 2.3's rules. A pane in the
   worktree is linked (20261112_03, 2.2 item 2) against those plans as
   well as the main checkout's; a link to one of them puts the pane
   under the worktree's project.
3. **Plans in both stay with the main project**, read from the main
   checkout, as now. A plan whose worktree copy has newer amendments
   still shows the main checkout's copy; that is left for a later
   change.
4. **Other worktrees.** A worktree with no plans of its own stays part
   of its main project, as now.
5. **An agent's project is the deepest root that holds its folder.**
   An agent working in `/src/flankr/.claude/worktrees/flankr-desktop`
   counts for `flankr-desktop`, not for `flankr`, when both are
   projects. The daemon's `tasks.list` (plan 20261207_01, 2.3) and the
   app's project score (the 2026-12-07 08:54 EST amendment) use the
   same rule, so their orders still agree.
6. **Versions.** The daemon goes from 0.12.14 to 0.12.15 (patch, held):
   the policy reads a worktree's own plans, and `tasks.list` uses item
   5. The app goes from 0.8.18 to 0.8.19 (patch, held) for item 5. The
   shared order fixture (`tests/fixtures/tasks_order.json`) gains a
   worktree project inside another project's root.

**Done when:** on the Mac mini, `flankr tasks` lists `flankr-desktop`
with its own plans and agents, and `flankr` without them; and Active
tasks on the MacBook shows `flankr-desktop` as a project, in the same
order.

## Amendment — 2026-12-08 19:42 EST: an agent's folder is its herdr worktree; projects take their unlinked agents

The owner reported, on the MacBook: "Claude in flankr: flankr-desktop
is showing up in the not on a plan section, it should be grouped with
the active projects at the top", and approved this ("yes, approve it").
herdr gives an agent started in the main checkout that main checkout as
its `cwd`, and names the worktree it works in as `worktree`
(`AgentInfo::worktree`, plan 20261112_03's 21:58 EST amendment, item 4).
This amendment adds to the 2026-12-08 19:24 EST amendment, and replaces
2.4 item 5's rule that every agent on no plan is under Not on a plan.

1. **An agent's folder is its herdr worktree's path** when the daemon
   reports one, else its `cwd`. It is the folder the 19:24 EST
   amendment's item 5 takes the deepest project root of, in
   `tasks.list` and in the app's project score; and the policy links
   the agent's pane (20261112_03, 2.2 item 2) as a pane in that folder,
   so a pane working in a worktree with plans of its own is linked
   against them.
2. **A listed project takes its unlinked agents.** An agent on no plan
   whose folder lies in a listed project's root (the deepest, by item
   1) is shown under that project, as its session card, after the
   project's plans and goal cards. Not on a plan keeps only the agents
   in no listed project. This also moves an unlinked agent in a main
   checkout under its project.
3. **Versions.** The daemon goes from 0.12.17 to 0.12.18 (patch, held)
   for item 1; the app from 0.8.19 to 0.8.20 (patch, held) for items 1
   and 2. Where the grouping is in flankr-companion, it goes from 0.8.21
   to 0.8.22 (patch, held), raised with the owner before it is
   committed.

**Done when:** on the MacBook, this session's card (in
`flankr-desktop`) is under the `flankr-desktop` project at the top,
not under Not on a plan, and `flankr tasks` counts it for
`flankr-desktop`.

## Amendment — 2026-12-08 19:49 EST: a worktree is its own project only while a session is on it

The owner said, on 2026-12-08: "subagents working on a worktree stay in
the parent project" and "it's when the session is on a worktree (the
field we added to libherdr) that we count it as a different project",
and approved this ("yes, approve it"). It replaces item 1 of the
2026-12-08 19:24 EST amendment, and the part of its item 2 that lists a
worktree's plans under the worktree's own project.

1. **A worktree is its own project** only when both hold: a session's
   herdr worktree (`AgentInfo::worktree`, the field herdr's
   `worktree.list` fills, the 19:42 EST amendment's item 1) names it;
   and its `docs/design/` has plans whose file names the main
   checkout's lacks. Its root and name are as the 19:24 EST amendment's
   item 1 says, and its plans are those missing from the main checkout.
2. **Every other worktree stays in the parent project.** A worktree no
   session is on, such as one only subagents work in, is part of the
   project whose main checkout it belongs to. Its plans the main
   checkout lacks are listed under that parent project, so a plan a
   subagent drafts in a worktree shows where its parent session works.
3. **A worktree a session is on with no plans of its own** stays under
   its parent project too; a project with no plans is not listed (the
   overview carries projects only through their plans).
4. **Reading.** When the policy reads a project's plans, it reads the
   main checkout and each of its worktrees; a worktree's own plans go
   under the worktree's root when a session is on it, else under the
   main checkout's root. The daemon goes from 0.12.18 to 0.12.19
   (patch, held). The app is unchanged.

**Done when:** on the Mac mini, `flankr tasks` lists `flankr-desktop`
(a session is on it) and no project for a worktree only subagents use;
a plan only in such a worktree is counted under its parent project.
