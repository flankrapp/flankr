//! The Active tasks view (docs/design/20261112_03_ACTIVE_PLANS_HOME_VIEW_PLAN.md,
//! 2.3 to 2.5, with its amendments): the home screen's list of plans, in
//! place of the card grid while *Home view* is *Active tasks*.
//!
//! Grouped by project (the plan's 2026-11-13 01:52 EST amendment):
//!
//! - **A project's line**, its folder's name; only the active projects,
//!   whose score ([`libflankr_proto::tasks::score`]) is within three
//!   days, newest first, the order kept while a finger was down in the
//!   last [`RESORT_AFTER`]
//!   (docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md, the
//!   2026-12-08 01:57 EST amendment, item 1); with none, "Nothing active
//!   in the last 3 days." Its plans likewise only while their own score
//!   is active (item 2).
//! - **A plan's row** per plan of the project, 2 lines: its title and
//!   waiting marks (amber, confirmations; blue, questions), and, for a
//!   task (a plan Build was chosen on), the right-side glyph that turns
//!   its autocontinue on and off; then, dim, its stage (*Draft*, *step N
//!   of M* while built, *In implementation · idle*, *Implemented*), its
//!   agents as short labels ("claude · w7"), the policy's last word (or
//!   *not armed* in amber for a task), and *N open questions*. A tap
//!   opens the agent view of its agent; a plan with none folds.
//! - **Its subagents** under a plan being built, one line each; no agent
//!   row.
//! - **Its events** under them, oldest first, at most [`EVENTS_MAX`] per
//!   agent: its
//!   open question (Yes / No), its confirmations (Approve / Deny), and the
//!   policy's decisions (a waiting `continue`: Approve / Deny; `ask`:
//!   Continue and Open; `stop`: Open). Closed events older than
//!   [`CLOSED_KEPT`] go.
//! - **Not on a plan** last, with an agent line per pane (its name and
//!   worktree; its turn, running subagents and policy line) and its
//!   events; and with the plugin off or missing, one line at the top and
//!   every agent there.
//!
//! Laid out as a ribbon of cards, as the session log's
//! (docs/design/20261116_02_ACTIVE_TASKS_CARDS_AND_PROJECT_HISTORY_PLAN.md,
//! 2.1, and its 2026-12-06 20:43 EST amendment): each heading and each
//! plan's, agent's or goal's card is laid out once at y = 0, at the
//! height its content takes, and cached by its key; a card's top is the
//! sum of the heights above it. Inside a card each block starts where the
//! one above it ends, and a request's buttons come after its wrapped text.
//! Drawing is clipped to the viewport, and only the controls whose
//! rectangles meet it take taps; a card's buttons come before its row's
//! own taps (open, fold, expand).

use std::collections::{HashMap, HashSet};
use std::time::Duration;

use flankr_companion::policy::{
    CardActivity, CardPlace, PLAN_FRESH_SECS, PlanGroup, PlanPlacement, PlanQuestion,
    PolicyAgentLink, PolicyDecision, PolicyOverview, PolicyPlanGroup, PolicyShown, ProjectGroup,
    SUBAGENT_RECENT_SECS, SpecPrompt, SubagentRow, card_place, has_allocated_session,
    order_projects, policy_shown, shown_plans, spec_in_progress, spec_prompt_recipient,
    subagent_rows,
};
use libcontrols::{DrawContext, PopupItem, Rect};
use libflankr_proto::common::{AgentInfo, ChildInfo, Turn};
use libflankr_proto::tasks::{self, Signal, SignalKind};
use libmorph::TouchPhase;
use libmsdf::drawlist::DrawList;

use crate::agent::{Row, Terminal, draw_row, fill, line_h, term_h};
use crate::controls::scroll::{Scroll, Touched};
use crate::settings::copy;
use crate::settings::remote_details::draw_chevron;
use crate::theme::theme;

/// How long a row is quiet before it folds under **N inactive** (the
/// active tasks overview plan, 2.3 item 2): flankr-companion's
/// [`SUBAGENT_RECENT_SECS`], where the rule moved (plan 20261206_03,
/// 3.3).
pub const INACTIVE_AFTER: Duration = Duration::from_secs(SUBAGENT_RECENT_SECS);

/// The most event rows under one agent.
pub const EVENTS_MAX: usize = 6;
/// How long a closed event stays.
pub const CLOSED_KEPT: Duration = Duration::from_secs(30 * 60);

/// How long no finger has to be down before the projects are sorted
/// again by activity (the 21:58 EST amendment, item 3).
pub const RESORT_AFTER: Duration = Duration::from_secs(2);

/// Heights and sizes, in points (2.3 item 5).
const PROJECT_H: f32 = 30.0;
const CHILD_H: f32 = 16.0;
const SUBAGENT_H: f32 = 22.0;
const BUTTON_H: f32 = 30.0;
const BUTTON_W: f32 = 96.0;
/// A card's look (plan 20261116_02, 2.1 item 5), in points: the coloured
/// edge at its left, its padding inside, the gap under it, its corners,
/// and the space between a request's text and its buttons and between
/// buttons.
const EDGE: f32 = 4.0;
const CARD_PAD: f32 = 10.0;
const CARD_GAP: f32 = 8.0;
const CARD_RADIUS: f32 = 10.0;
const BUTTON_GAP: f32 = 6.0;
/// A heading's height: *Not on a plan*, a notice, *N hidden*.
const LINE_H: f32 = 30.0;
const TITLE_PT: f32 = 15.0;
const LINE_PT: f32 = 13.0;
const DIM_PT: f32 = 11.0;
const PAD: f32 = 12.0;
const INDENT: f32 = 16.0;
const GLYPH_W: f32 = 72.0;
/// The start of a card section's fold key: the section is its card's
/// plan's path after it.
const SECTION: &str = "section:";
/// A spec card's sections' fold keys (plan 20261206_03, 3.2 A and 3.3
/// item 3), its plan's path after them: under [`SECTION`], so they are
/// closed by default and kept per card for the app's run.
const SUBAGENTS_FINISHED: &str = "section:subagents:";
const OPEN_QUESTIONS: &str = "section:questions:";
/// A spec card's section heading's and question row's heights, in points.
const SECTION_HEAD_H: f32 = 20.0;
/// The start of a change prompt's menu items' ids (plan 20261206_03, 3.4
/// item 2): `spec:p:<prompt id>` for a prompt, `spec:q:<n>` for an open
/// question.
pub const SPEC_MENU: &str = "spec:";
/// The label a change prompt's message is sent with (3.4 item 6).
pub const SPEC_PROMPT_LABEL: &str = "spec_prompt";
/// The longest open question shown in the question menu, in characters.
const QUESTION_MENU_MAX: usize = 60;

/// A change to a spec being asked for (plan 20261206_03, 3.4): its plan,
/// the prompt and question chosen, and its confirmation section once it
/// is rendered.
#[derive(Clone, Debug, PartialEq)]
struct Change {
    path: String,
    prompt: Option<SpecPrompt>,
    question: Option<u32>,
    section: Option<ChangeSection>,
}

/// A change's confirmation section (3.4 items 4 and 5): what it shows,
/// and the agent it goes to, as its pane, shown name and whether it is
/// working.
#[derive(Clone, Debug, PartialEq)]
struct ChangeSection {
    shown: ChangeShown,
    recipient: Option<(String, String, bool)>,
}

#[derive(Clone, Debug, PartialEq)]
enum ChangeShown {
    /// `prompts.render` asked, not answered.
    Rendering,
    /// Its text, as `prompts.render` gave it.
    Text(String),
    /// Its error, shown in place of the text.
    Error(String),
}

/// What the app does next for a change prompt (plan 20261206_03, 3.4
/// items 2, 3 and 5).
#[derive(Clone, Debug, PartialEq)]
pub enum ChangeStep {
    /// Open this menu at the **Change…** button ([`PlanList::change_anchor`]).
    Menu(Vec<PopupItem>),
    /// Take the owner's note in the message card, headed with this chip.
    Note(String),
    /// Call the planning plugin's `prompts.render` with these params.
    Render(serde_json::Value),
    /// Nothing.
    Nothing,
}

/// What a tap in the list asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListHit {
    /// Fold or unfold: a whole project (`project:<root>`, `project:` for
    /// *Not on a plan*), a plan's group (its path), a project's inactive
    /// tasks with sessions (`inactive:<root>`), or a card's section
    /// (`section:<path>`).
    Fold(String),
    /// The task's glyph: autocontinue on (`true`) or off.
    Autocontinue {
        path: String,
        on: bool,
    },
    /// Open the agent view on this pane.
    Agent(String),
    /// Open the agent view on `pane_id` with its subagent `child_id`
    /// selected (plan 20261206_03, 3.3 item 5).
    Subagent {
        pane_id: String,
        child_id: String,
    },
    /// Open the planning plugin's plan page on this plan, by its path
    /// (plan 20261206_03, 3.2 A).
    PlanPage(String),
    /// A spec card's **Change…**, by its plan's path (plan 20261206_03,
    /// 3.4 item 1): the menu of its change prompts.
    Change(String),
    /// The change's confirmation section's **Send** and **Cancel** (3.4
    /// items 5 and 6).
    SpecPromptSend,
    SpecPromptCancel,
    /// A question's Yes or No.
    Answer {
        pane_id: String,
        yes: bool,
    },
    /// A confirmation's Approve or Deny.
    Confirm {
        confirm_id: u64,
        approve: bool,
    },
    /// An `ask` decision's Continue: `continue` sent to the pane.
    Continue(String),
    /// *Turn on Plan policy*: Settings.
    Settings,
    /// A pull to refresh let go past its threshold: `overview` and the
    /// agent list are asked again (the 2026-11-13 01:07 EST amendment).
    Refresh,
    /// *N hidden · Show*: everything swiped away shows again.
    ShowHidden,
}

/// Why the list has no plans of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// The plugin answered: groups by plan.
    #[default]
    ByPlan,
    /// The plugin is off (or its call failed).
    PluginOff,
    /// This flankr has no plan policy plugin.
    OlderFlankr,
}

/// One event of a pane, as kept.
#[derive(Clone, Debug, PartialEq)]
enum EventKind {
    Confirmation {
        confirm_id: u64,
        command: String,
        requester: String,
        outcome: Option<String>,
    },
    Decision(PolicyDecision),
}

#[derive(Clone, Debug, PartialEq)]
struct Event {
    kind: EventKind,
    /// "HH:MM", from the daemon's time when it gave one.
    time: Option<String>,
    /// From the daemon (`false`: the phone's receipt).
    daemon_time: bool,
    /// When it came, on the app's clock.
    came: Duration,
    /// When it closed, on the app's clock.
    closed: Option<Duration>,
    /// When it was asked, in seconds since 1970: the daemon's time, else
    /// the wall clock as it came (plan 20261116_02, the 2026-12-07 08:04
    /// EST amendment, items 2 and 3).
    asked: f64,
}

impl Event {
    /// Its identity, for a swipe: a confirmation's id, a decision's pane
    /// and serial.
    fn key(&self, pane: &str) -> String {
        match &self.kind {
            EventKind::Confirmation { confirm_id, .. } => format!("confirm/{confirm_id}"),
            EventKind::Decision(d) => format!("decision/{pane}/{}", d.summary_serial),
        }
    }

    fn open(&self, confirms: &HashMap<u64, Option<String>>) -> bool {
        match &self.kind {
            EventKind::Confirmation { outcome, .. } => outcome.is_none(),
            EventKind::Decision(d) => d
                .confirm_id
                .is_some_and(|id| confirms.get(&id).is_some_and(Option::is_none)),
        }
    }
}

/// "HH:MM" of an RFC 3339 time.
pub fn clock(ts: &str) -> Option<String> {
    let t = ts.get(11..16)?;
    (t.as_bytes()[2] == b':' && t.chars().filter(char::is_ascii_digit).count() == 4)
        .then(|| t.to_string())
}

/// One block of a card, in the card's coordinates (y from its top).
#[derive(Clone, Debug, Default, PartialEq)]
struct Item {
    rect: Rect,
    texts: Vec<(String, [f32; 2], f32, [f32; 4])>,
    fills: Vec<(Rect, [f32; 4], f32)>,
    /// Its buttons: tried before any row's tap of its card.
    hits: Vec<(Rect, ListHit)>,
    /// Its row's own taps (open its agent, fold, expand): tried after
    /// every button of its card (plan 20261116_02, 2.1 item 3).
    taps: Vec<(Rect, ListHit)>,
    /// What a sideways swipe on it hides, if anything.
    key: Option<Hide>,
    /// Its glyphs, from the terminal face's symbol page (2.1).
    glyphs: Vec<Glyph>,
    /// Its drawn chevrons (2.4): where each points from, open (down) or
    /// closed (right), and its ink.
    chevrons: Vec<([f32; 2], bool, [f32; 4])>,
}

/// One card of the ribbon (plan 20261116_02, 2.1 item 3): its blocks laid
/// out from y = 0, and its height, the gap under it included. Kept by its
/// key until the content changes ([`PlanList::relayout`]), the width or
/// scale does, or one of its own folds is tapped.
#[derive(Clone, Debug, Default, PartialEq)]
struct Card {
    height: f32,
    items: Vec<Item>,
    /// Its rows swiped away, left out of it.
    hidden: usize,
    /// The content's generation and the width and scale it was laid out
    /// at.
    generation: u64,
    laid_at: (f32, f32),
}

impl Card {
    /// The hit at `p`, in its coordinates: the smallest button there,
    /// else the smallest row's tap.
    fn hit_at(&self, p: [f32; 2]) -> Option<ListHit> {
        let smallest = |list: Vec<&(Rect, ListHit)>| {
            list.into_iter()
                .filter(|(r, _)| r.contains(p))
                .min_by(|a, b| (a.0.w * a.0.h).total_cmp(&(b.0.w * b.0.h)))
                .map(|(_, h)| h.clone())
        };
        smallest(self.items.iter().flat_map(|i| &i.hits).collect())
            .or_else(|| smallest(self.items.iter().flat_map(|i| &i.taps).collect()))
    }

    /// Whether one of its rows' taps is `hit`.
    fn has_tap(&self, hit: &ListHit) -> bool {
        self.items
            .iter()
            .any(|i| i.taps.iter().any(|(_, h)| h == hit))
    }
}

/// Where a card's content goes across the list: its panel's left and
/// width, and its text's.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Inner {
    panel_x: f32,
    panel_w: f32,
    x: f32,
    w: f32,
}

/// Whether `a` and `b` share any area (touching edges do not).
fn meets(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

/// A glyph of a row (the active tasks overview plan, 2.1): a kind's, at
/// the left of the row, or a mark after one of its texts.
#[derive(Clone, Debug, PartialEq)]
struct Glyph {
    text: String,
    at: [f32; 2],
    px: f32,
    colour: [f32; 4],
    /// Drawn after the row's text of this index, where the face puts its
    /// end, rather than at `at[0]`.
    after: Option<usize>,
    /// The row is working: the drawer's Braille spinner in place of the
    /// glyph (2.2 item 5).
    spin: bool,
}

/// The kinds of row (the active tasks overview plan, 2.1), each drawn
/// with its glyph from the terminal face's symbol page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A plan from the planning plugin: ☑.
    Plan,
    /// One of a pane's subagents: ⑂.
    Subagent,
    /// The policy's autocontinue on a plan's task: ↻.
    Autocontinue,
    /// An agent's own goal: ◎.
    Goal,
}

impl Kind {
    /// Its glyph.
    pub fn glyph(self) -> &'static str {
        match self {
            Kind::Plan => crate::titlebar::PLANS_GLYPH,
            Kind::Subagent => "\u{2442}",
            Kind::Autocontinue => "\u{21bb}",
            Kind::Goal => "\u{25ce}",
        }
    }
}

/// The column a kind's glyph takes at the left of a row, in points.
const KIND_W: f32 = 20.0;
/// The gap before a mark after a text, in points.
const MARK_GAP: f32 = 6.0;
/// The project title's arrow's touch area: the right of the row, in
/// points (2.5 item 2).
const ARROW_W: f32 = 48.0;
/// The chevron's column at the left of a collapsible row, in points.
const CHEVRON_W: f32 = 18.0;

/// A plan card swiped to inactive (plan 20261116_02, the 2026-12-07 08:01
/// EST amendment, item 3): its task state then, its event rows then, and
/// the wall clock then. It holds until something new happens on the card.
#[derive(Clone, Debug, PartialEq)]
struct Swipe {
    state: String,
    keys: HashSet<String>,
    at: f64,
}

/// A waiting input on a card (plan 20261116_02, the 2026-12-07 08:04 EST
/// amendment): a question, or a confirmation or policy ask.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Waiting {
    Question,
    Confirm,
}

/// What a swipe hides (the 2026-11-13 01:07 EST amendment, items 2 and 3).
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hide {
    /// An event row, by its identity.
    Event(String),
    /// A plan's card, by its path: made inactive (the 2026-12-07 08:01
    /// EST amendment, item 3), not hidden.
    Task(String),
}

/// A touch held on the list: where it came down, and whether the list
/// was at its top then (a pull to refresh can start).
#[derive(Clone, Copy, Debug, PartialEq)]
struct Gesture {
    id: u64,
    x0: f32,
    y0: f32,
    at_top: bool,
    pulling: bool,
}

/// Pull to refresh, as the agent view's: the movement counts at this
/// share, up to `PULL_MAX` points; let go past `PULL_ARM`, it refreshes.
const PULL_RESIST: f32 = 0.5;
const PULL_MAX: f32 = 96.0;
const PULL_ARM: f32 = 64.0;
/// The longest a refresh's line shows without an answer.
pub const REFRESH_MAX: Duration = Duration::from_secs(5);
/// How far a finger goes sideways for a swipe, in points.
const SWIPE: f32 = 72.0;

/// The list.
pub struct PlanList {
    viewport: Rect,
    s: f32,
    scroll: Scroll,
    grouping: Grouping,
    overview: Option<PolicyOverview>,
    agents: Vec<AgentInfo>,
    folded: HashSet<String>,
    /// By pane.
    events: HashMap<String, Vec<Event>>,
    /// Each confirmation seen, and its outcome once resolved.
    confirms: HashMap<u64, Option<String>>,
    /// The pane each confirmation is for.
    confirm_panes: HashMap<u64, String>,
    /// Buttons pressed, dim until their event changes.
    pressed: HashSet<String>,
    /// The cards laid out, by key (plan 20261116_02, the 20:43 EST
    /// amendment, item 2).
    cache: HashMap<String, Card>,
    /// The ribbon: the cards shown, top to bottom, and each one's top.
    order: Vec<String>,
    tops: Vec<f32>,
    /// The content's generation: a card laid out at another is laid out
    /// again.
    generation: u64,
    /// The cards' sections open (`section:<path>`), and the projects whose
    /// inactive tasks are open, by root (2.4 item 4), for this app session.
    expanded: HashSet<String>,
    disclosed: HashSet<String>,
    /// The change prompts `prompts.list` gave, by plan path, and the
    /// paths asked (plan 20261206_03, 3.4 item 1); the spec cards' paths
    /// as last laid out.
    prompts: HashMap<String, Vec<SpecPrompt>>,
    prompts_asked: HashSet<String>,
    spec_paths: Vec<String>,
    /// The change being asked for (3.4 items 2 to 6), one at a time, and
    /// each plan's last **Sent** line, its label and time, for the app's
    /// run (item 7).
    change: Option<Change>,
    change_sent: HashMap<String, (String, String)>,
    height: f32,
    /// How many cards were laid out (tests).
    #[cfg(test)]
    layouts: usize,
    now: Duration,
    dirty: bool,
    /// Event rows swiped away, by identity.
    hidden_events: HashSet<String>,
    /// Plan cards swiped to inactive (plan 20261116_02, the 2026-12-07
    /// 08:01 EST amendment, item 3), by path, for the app's run.
    swiped: HashMap<String, Swipe>,
    /// Each project's newest activity as last sorted, by root: kept while
    /// a finger was down in the last [`RESORT_AFTER`], as the order is.
    newest_kept: HashMap<String, Option<f64>>,
    /// How many are hidden in the layout.
    hidden: usize,
    gesture: Option<Gesture>,
    /// How far the list is pulled down, in pixels.
    pull: f32,
    /// A refresh asked, and how long ago.
    refreshing: Option<Duration>,
    /// The projects' order as last sorted, by root, and how long since a
    /// finger was down.
    projects_order: Vec<String>,
    since_touch: Duration,
    /// The wall clock in tests; the system's otherwise.
    wall: Option<f64>,
    /// The spinner's clock, and the frame last drawn while one spins.
    clock: Duration,
    frame: Option<usize>,
}

impl Default for PlanList {
    fn default() -> Self {
        Self::new()
    }
}

impl PlanList {
    pub fn new() -> Self {
        PlanList {
            viewport: Rect::new(0.0, 0.0, 0.0, 0.0),
            s: 1.0,
            scroll: Scroll::new(false),
            grouping: Grouping::PluginOff,
            overview: None,
            agents: Vec::new(),
            folded: HashSet::new(),
            events: HashMap::new(),
            confirms: HashMap::new(),
            confirm_panes: HashMap::new(),
            pressed: HashSet::new(),
            cache: HashMap::new(),
            order: Vec::new(),
            tops: Vec::new(),
            generation: 0,
            expanded: HashSet::new(),
            disclosed: HashSet::new(),
            prompts: HashMap::new(),
            prompts_asked: HashSet::new(),
            spec_paths: Vec::new(),
            change: None,
            change_sent: HashMap::new(),
            height: 0.0,
            #[cfg(test)]
            layouts: 0,
            now: Duration::ZERO,
            dirty: true,
            hidden_events: HashSet::new(),
            swiped: HashMap::new(),
            newest_kept: HashMap::new(),
            hidden: 0,
            gesture: None,
            pull: 0.0,
            refreshing: None,
            projects_order: Vec::new(),
            since_touch: RESORT_AFTER,
            wall: None,
            clock: Duration::ZERO,
            frame: None,
        }
    }

    pub fn set_viewport(&mut self, viewport: Rect, s: f32) {
        if viewport != self.viewport || s != self.s {
            self.viewport = viewport;
            self.s = s;
            // A new width or scale lays every card out again; a new
            // height only moves the end.
            self.rebuild();
        }
    }

    pub fn viewport(&self) -> Rect {
        self.viewport
    }

    /// The app's clock, for the events' ages.
    pub fn set_now(&mut self, now: Duration) {
        self.now = now;
    }

    /// The spinner's clock, the drawer's (the app's time since it
    /// started), before each draw (2.2 item 5): the list is drawn again
    /// only when a spinning row is in view and the frame moved on.
    pub fn set_clock(&mut self, clock: Duration) {
        self.clock = clock;
        let frame = self
            .spinning()
            .then(|| crate::drawer::spinner::frame_at(clock));
        if frame != self.frame {
            self.frame = frame;
            self.dirty = true;
        }
    }

    /// Whether a working row's spinner is in view.
    pub fn spinning(&self) -> bool {
        self.visible()
            .any(|(card, _)| card.items.iter().any(|i| i.glyphs.iter().any(|g| g.spin)))
    }

    /// The ribbon's cards, top to bottom, with their tops.
    fn ribbon(&self) -> impl Iterator<Item = (&Card, f32)> {
        self.order
            .iter()
            .zip(&self.tops)
            .filter_map(|(k, &top)| self.cache.get(k).map(|c| (c, top)))
    }

    /// The cards that meet the viewport, each with the y on the screen of
    /// its top.
    fn visible(&self) -> impl Iterator<Item = (&Card, f32)> {
        let v = self.viewport;
        let dy = v.y - self.scroll.offset();
        self.ribbon()
            .map(move |(c, top)| (c, top + dy))
            .filter(move |(c, y)| *y < v.y + v.h && *y + c.height > v.y)
    }

    /// The plugin's answer, or why there is none.
    pub fn set_overview(&mut self, overview: Option<PolicyOverview>, grouping: Grouping) {
        if overview != self.overview || grouping != self.grouping {
            self.overview = overview;
            self.grouping = grouping;
            self.relayout();
        }
    }

    pub fn grouping(&self) -> Grouping {
        self.grouping
    }

    pub fn set_agents(&mut self, agents: &[AgentInfo]) {
        if agents != self.agents.as_slice() {
            self.agents = agents.to_vec();
            self.relayout();
        }
    }

    /// A confirmation asked for `pane_id`.
    pub fn confirm_opened(
        &mut self,
        pane_id: &str,
        confirm_id: u64,
        command: &str,
        requester: &str,
        at: Option<&str>,
    ) {
        if self.confirms.contains_key(&confirm_id) {
            return;
        }
        self.confirms.insert(confirm_id, None);
        self.confirm_panes.insert(confirm_id, pane_id.to_string());
        let time = at.and_then(clock);
        let daemon_time = time.is_some();
        self.push(
            pane_id,
            Event {
                kind: EventKind::Confirmation {
                    confirm_id,
                    command: command.to_string(),
                    requester: requester.to_string(),
                    outcome: None,
                },
                time,
                daemon_time,
                came: self.now,
                closed: None,
                asked: at
                    .and_then(flankr_companion::cross::rfc3339_secs)
                    .unwrap_or_else(|| self.wall()),
            },
        );
    }

    /// A confirmation ended.
    pub fn confirm_resolved(&mut self, confirm_id: u64, outcome: &str) {
        self.confirms.insert(confirm_id, Some(outcome.to_string()));
        let now = self.now;
        for list in self.events.values_mut() {
            for e in list.iter_mut() {
                let ours = match &mut e.kind {
                    EventKind::Confirmation {
                        confirm_id: id,
                        outcome: o,
                        ..
                    } if *id == confirm_id => {
                        *o = Some(outcome.to_string());
                        true
                    }
                    EventKind::Decision(d) => d.confirm_id == Some(confirm_id),
                    _ => false,
                };
                if ours && e.closed.is_none() {
                    e.closed = Some(now);
                }
            }
        }
        self.pressed
            .retain(|k| !k.ends_with(&format!("/{confirm_id}")));
        self.relayout();
    }

    /// A policy decision; one per card, the newest replacing its serial's.
    pub fn decision(&mut self, d: PolicyDecision) {
        let pane = d.pane_id.clone();
        let time = clock(&d.at);
        if let Some(list) = self.events.get_mut(&pane) {
            list.retain(|e| !matches!(&e.kind, EventKind::Decision(o) if o.summary_serial == d.summary_serial));
        }
        let open = d
            .confirm_id
            .is_some_and(|id| self.confirms.get(&id).is_none_or(Option::is_none));
        if let Some(id) = d.confirm_id {
            self.confirms.entry(id).or_insert(None);
            self.confirm_panes.insert(id, pane.clone());
        }
        let now = self.now;
        let asked = flankr_companion::cross::rfc3339_secs(&d.at).unwrap_or_else(|| self.wall());
        self.push(
            &pane,
            Event {
                asked,
                kind: EventKind::Decision(d),
                daemon_time: time.is_some(),
                time,
                came: now,
                closed: (!open).then_some(now),
            },
        );
    }

    fn push(&mut self, pane: &str, e: Event) {
        let list = self.events.entry(pane.to_string()).or_default();
        list.push(e);
        let now = self.now;
        list.retain(|e| e.closed.is_none_or(|c| now.saturating_sub(c) < CLOSED_KEPT));
        let confirms = &self.confirms;
        while list.len() > EVENTS_MAX {
            match list.iter().position(|e| !e.open(confirms)) {
                Some(i) => {
                    list.remove(i);
                }
                None => break,
            }
        }
        self.relayout();
    }

    /// Notes a button pressed: it is dim until its event changes.
    pub fn pressed(&mut self, hit: &ListHit) {
        if let Some(key) = press_key(hit) {
            self.pressed.insert(key);
            self.relayout();
        }
    }

    /// The groups by project, the projects in `order` first: of the
    /// plugin's plans, those [`shown_plans`] keeps at the wall clock
    /// (plan 20261116_02, 2.3); a pane of a plan it leaves out is on no
    /// plan.
    fn projects(&self, order: &[String]) -> Vec<ProjectGroup> {
        match (&self.overview, self.grouping) {
            (Some(o), Grouping::ByPlan) => {
                let shown = PolicyOverview {
                    plans: shown_plans(&o.plans, self.wall())
                        .into_iter()
                        .cloned()
                        .collect(),
                    ..o.clone()
                };
                let mut projects = shown.by_project(&self.agents, order);
                self.home_unlinked(&mut projects);
                projects
            }
            _ => PolicyOverview::default().by_project(&self.agents, order),
        }
    }

    /// Moves each agent on no plan whose folder lies in an active named
    /// project (the deepest, [`Self::home_root`]) from Not on a plan to
    /// that project, as a plan-less group at its end (plan 20261116_02,
    /// the 2026-12-08 19:42 EST amendment, item 2). Not on a plan goes
    /// when it is left empty.
    fn home_unlinked(&self, projects: &mut Vec<ProjectGroup>) {
        let wall = self.wall();
        let Some(rest_at) = projects.iter().position(|p| p.project.is_none()) else {
            return;
        };
        let active: Vec<Option<String>> = projects
            .iter()
            .map(|p| {
                let root = p.project.as_ref()?.root.clone();
                self.project_score(p, wall)
                    .is_some_and(|t| tasks::active(t, wall))
                    .then_some(root)
            })
            .collect();
        let mut moved: Vec<(usize, (AgentInfo, Option<PolicyAgentLink>))> = Vec::new();
        for g in &mut projects[rest_at].plans {
            let mut kept = Vec::new();
            for (a, link) in g.agents.drain(..) {
                let to = self
                    .home_root(&a)
                    .and_then(|root| active.iter().position(|r| r.as_deref() == Some(root)));
                match to {
                    Some(i) => moved.push((i, (a, link))),
                    None => kept.push((a, link)),
                }
            }
            g.agents = kept;
        }
        for (i, pair) in moved {
            let plans = &mut projects[i].plans;
            match plans.last_mut().filter(|g| g.plan.is_none()) {
                Some(g) => g.agents.push(pair),
                None => plans.push(PlanGroup {
                    plan: None,
                    agents: vec![pair],
                }),
            }
        }
        if projects[rest_at].plans.iter().all(|g| g.agents.is_empty()) {
            projects.remove(rest_at);
        }
    }

    /// The content changed: every card is laid out again.
    fn relayout(&mut self) {
        self.generation += 1;
        self.rebuild();
    }

    /// `key`'s card: `None` while the one kept is current, else `build`'s
    /// blocks laid out anew (plan 20261116_02, the 20:43 EST amendment,
    /// item 2).
    fn card(&self, key: &str, build: impl FnOnce() -> (Vec<Item>, f32, usize)) -> Option<Card> {
        let at = (self.viewport.w, self.s);
        if self
            .cache
            .get(key)
            .is_some_and(|c| c.generation == self.generation && c.laid_at == at)
        {
            return None;
        }
        let (items, height, hidden) = build();
        Some(Card {
            height,
            items,
            hidden,
            generation: self.generation,
            laid_at: at,
        })
    }

    /// Puts the ribbon together: the cards to show, in order, each laid
    /// out again only when its own is not current, and their tops.
    fn rebuild(&mut self) {
        self.dirty = true;
        let s = self.s;
        let w = self.viewport.w;
        // Every card considered (laid out anew, or `None`: kept), and the
        // ones shown, in order.
        let mut cards: Vec<(String, Option<Card>)> = Vec::new();
        let mut shown: Vec<String> = Vec::new();
        // The pull's line, while pulled or refreshing.
        let pull_h = if self.refreshing.is_some() {
            PULL_ARM * s
        } else {
            self.pull
        };
        if pull_h > 0.0 {
            let text = if self.refreshing.is_some() {
                crate::agent::REFRESHING
            } else if self.pull >= PULL_ARM * s {
                crate::agent::RELEASE_TO_REFRESH
            } else {
                crate::agent::PULL_TO_REFRESH
            };
            let key = format!("pull:{pull_h}:{text}");
            let card = self.card(&key, || {
                let item = Item {
                    rect: Rect::new(0.0, 0.0, w, pull_h),
                    texts: vec![(
                        text.to_string(),
                        [PAD * s, (pull_h - line_h(DIM_PT * s)) * 0.5],
                        DIM_PT * s,
                        theme().dim,
                    )],
                    ..Default::default()
                };
                (vec![item], pull_h, 0)
            });
            shown.push(key.clone());
            cards.push((key, card));
        }
        if self.grouping != Grouping::ByPlan {
            let key = format!("notice:{:?}", self.grouping);
            let card = self.card(&key, || {
                let text = if self.grouping == Grouping::OlderFlankr {
                    copy::TASKS_OLDER_FLANKR.text
                } else {
                    copy::TASKS_TURN_ON.text
                };
                let mut item = self.line(text, LINE_PT, theme().accent, w);
                item.hits.push((item.rect, ListHit::Settings));
                let h = item.rect.h;
                (vec![item], h, 0)
            });
            shown.push(key.clone());
            cards.push((key, card));
        }
        // Sorted again by activity once no finger has been down for
        // RESORT_AFTER; else in the order kept.
        let resort = self.since_touch >= RESORT_AFTER || self.projects_order.is_empty();
        if resort {
            self.projects_order = self
                .projects(&[])
                .iter()
                .map(|p| p.key().to_string())
                .collect();
        }
        let projects = self.projects(&self.projects_order);
        let linked = projects
            .iter()
            .flat_map(|p| p.plans.iter())
            .filter(|g| g.plan.is_some())
            .count();
        if self.grouping == Grouping::ByPlan && linked == 0 {
            let key = "none".to_string();
            let card = self.card(&key, || {
                let item = self.line(copy::TASKS_NONE.text, LINE_PT, theme().dim, w);
                let h = item.rect.h;
                (vec![item], h, 0)
            });
            shown.push(key.clone());
            cards.push((key, card));
        }
        // A task swiped away stays hidden until a new event row or a
        // state change (the 2026-11-13 01:07 EST amendment, item 3).
        let mut back: Vec<String> = Vec::new();
        // Each goal row goes under the project its agent's folder lies in,
        // else under its agent in Not on a plan (2.1 item 2).
        let goals = self.goal_agents(&projects);
        let goal_home = |a: &AgentInfo| self.home_root(a).map(str::to_string);
        let homed: HashSet<String> = goals
            .iter()
            .filter(|(a, _)| goal_home(a).is_some())
            .map(|(a, _)| a.pane_id.clone())
            .collect();
        let wall = self.wall();
        // Each project's cards and where each goes (plan 20261116_02, 2.4
        // item 4), and whether the project is active (item 1).
        let mut placed: Vec<Placed> = Vec::new();
        let mut active: Vec<bool> = Vec::new();
        // Each project's score (the 2026-12-07 08:54 EST amendment, item 1).
        let mut newest: Vec<Option<f64>> = Vec::new();
        let mut spec_paths: Vec<String> = Vec::new();
        for project in &projects {
            let root = project.key();
            let mut heading = project.project.is_some();
            // Kept as last sorted while a finger was down (RESORT_AFTER).
            let score = match self.newest_kept.get(root) {
                Some(kept) if !resort => *kept,
                _ => self.project_score(project, wall),
            };
            newest.push(score);
            // Active when its score is within three days of the present
            // (the 08:54 EST amendment, item 3); only those are listed
            // (plan 20261207_01, the 01:57 EST amendment, item 1).
            active.push(score.is_some_and(|t| tasks::active(t, wall)));
            let mut units: Vec<(String, CardActivity)> = Vec::new();
            // The plans being built first, the rest in their order (plan
            // 20261207_01, the 18:38 EST amendment, item 2).
            let mut plans: Vec<&PlanGroup> = project.plans.iter().collect();
            plans.sort_by_key(|g| !self.plan_built(g));
            for g in plans {
                if g.plan.is_none() && (g.agents.is_empty() || project.project.is_some()) {
                    // A named project's agents on no plan come after its
                    // goal cards, below.
                    continue;
                }
                if let Some(p) = &g.plan {
                    // Only while the plan's own score is active (plan
                    // 20261207_01, the 18:38 EST amendment, item 3).
                    if !self.plan_active(g, wall) {
                        continue;
                    }
                    // A card swiped to inactive stays so until something new
                    // happens on it (the 2026-12-07 08:01 EST amendment,
                    // item 3).
                    let swiped = self.swipe_holds(g);
                    if !swiped && self.swiped.contains_key(&p.path) {
                        back.push(p.path.clone());
                    }
                    let mut activity = self.plan_activity(g, root);
                    if swiped {
                        activity = CardActivity {
                            allocated: activity.allocated,
                            ..CardActivity::default()
                        };
                    }
                    let compact = card_place(&activity) == CardPlace::Compact;
                    // Every plan here is one `place_plans` shows (plan
                    // 20261206_03, 2 item 1).
                    let spec = spec_in_progress(p, PlanPlacement::Shown, wall);
                    if spec {
                        spec_paths.push(p.path.clone());
                    }
                    let key = format!("plan:{}:{spec}:{swiped}:{compact}", p.path);
                    let card = self.card(&key, || {
                        self.plan_card(g, activity.active(), compact, spec, wall, w)
                    });
                    cards.push((key.clone(), card));
                    units.push((key, activity));
                    continue;
                }
                // Not on a plan: its line, then each agent as a card.
                heading = true;
                for (agent, link) in &g.agents {
                    let key = format!("session:{}", agent.pane_id);
                    let goal = goals
                        .iter()
                        .find(|(a, _)| a.pane_id == agent.pane_id && !homed.contains(&a.pane_id))
                        .map(|(_, goal)| goal.as_str());
                    let card = self.card(&key, || self.session_card(agent, link.as_ref(), goal, w));
                    cards.push((key.clone(), card));
                    units.push((key, self.session_activity(agent, link.as_ref())));
                }
            }
            // A named project's agents on no plan (the 2026-12-08 19:42 EST
            // amendment, item 2): each with its goal on its own card.
            let unlinked: Vec<&(AgentInfo, Option<PolicyAgentLink>)> = match &project.project {
                Some(_) => project
                    .plans
                    .iter()
                    .filter(|g| g.plan.is_none())
                    .flat_map(|g| g.agents.iter())
                    .collect(),
                None => Vec::new(),
            };
            // The project's goal cards, after its plans.
            if let Some(pr) = &project.project {
                for (a, goal) in &goals {
                    if goal_home(a).as_deref() == Some(pr.root.as_str())
                        && !unlinked.iter().any(|(u, _)| u.pane_id == a.pane_id)
                    {
                        let key = format!("goal:{}", a.pane_id);
                        let card = self.card(&key, || {
                            let inner = self.inner(w);
                            let item = self.goal_line(a, goal, inner, CARD_PAD * s);
                            let end = item.rect.y + item.rect.h;
                            let (items, h) = self.panel(vec![item], end, theme().band, inner);
                            (items, h, 0)
                        });
                        cards.push((key.clone(), card));
                        units.push((key, self.session_activity(a, None)));
                    }
                }
            }
            for (agent, link) in unlinked {
                let key = format!("session:{}", agent.pane_id);
                let goal = goals
                    .iter()
                    .find(|(a, _)| a.pane_id == agent.pane_id)
                    .map(|(_, goal)| goal.as_str());
                let card = self.card(&key, || self.session_card(agent, link.as_ref(), goal, w));
                cards.push((key.clone(), card));
                units.push((key, self.session_activity(agent, link.as_ref())));
            }
            placed.push((
                heading,
                units
                    .into_iter()
                    .map(|(k, a)| (k, card_place(&a)))
                    .collect(),
            ));
        }
        // The active projects, then Not on a plan (2.4 items 1 and 5), by
        // score, newest first, ties by name (the 08:54 EST amendment, item
        // 2); the inactive ones are not listed (plan 20261207_01, the
        // 01:57 EST amendment, item 1).
        let mut order = order_projects(&projects, &active);
        order_inactive(&mut order.order, &projects, &active, &newest);
        let all_active: Vec<bool> = active.iter().map(|a| !a).collect();
        order_inactive(&mut order.order, &projects, &all_active, &newest);
        if resort {
            self.newest_kept = projects
                .iter()
                .zip(&newest)
                .map(|(p, n)| (p.key().to_string(), *n))
                .collect();
        }
        let any_active = projects
            .iter()
            .zip(&active)
            .any(|(p, a)| p.project.is_some() && *a);
        if linked > 0 && !any_active {
            let key = "nothing".to_string();
            let card = self.card(&key, || {
                let item = self.line(copy::TASKS_NOTHING_ACTIVE.text, LINE_PT, theme().dim, w);
                let h = item.rect.h;
                (vec![item], h, 0)
            });
            shown.push(key.clone());
            cards.push((key, card));
        }
        for &i in &order.order {
            let (heading, units) = &placed[i];
            let project = &projects[i];
            if project.project.is_some() && !active[i] {
                continue;
            }
            let root = project.key();
            if *heading {
                let key = match &project.project {
                    Some(_) => format!("project:{root}"),
                    None => "rest".to_string(),
                };
                let card = self.card(&key, || {
                    let item = match &project.project {
                        Some(pr) => {
                            // Its arrow opens its main agent (2.5).
                            let main = self.main_agent(project);
                            self.project_line(pr, main, 0.0, w)
                        }
                        None => self.rest_line(w),
                    };
                    let h = item.rect.h;
                    (vec![item], h, 0)
                });
                shown.push(key.clone());
                cards.push((key, card));
            }
            // The active cards, the compact ones, then the one disclosure
            // for the inactive cards with allocated sessions (2.4 item 4).
            for want in [CardPlace::Active, CardPlace::Compact] {
                shown.extend(
                    units
                        .iter()
                        .filter(|(_, at)| *at == want)
                        .map(|(k, _)| k.clone()),
                );
            }
            let disclosed: Vec<&String> = units
                .iter()
                .filter(|(_, at)| *at == CardPlace::Disclosed)
                .map(|(k, _)| k)
                .collect();
            if !disclosed.is_empty() {
                let root = projects[i].key();
                let ikey = format!("inactive:{root}");
                // Closed by default; open for this app session once tapped.
                let open = self.disclosed.contains(root);
                let n = disclosed.len();
                let key = format!("{ikey}:{n}:{open}");
                let card = self.card(&key, || {
                    let item = self.inactive_line(n, &ikey, open, 0.0, w);
                    let h = item.rect.h;
                    (vec![item], h, 0)
                });
                shown.push(key.clone());
                cards.push((key, card));
                if open {
                    shown.extend(disclosed.into_iter().cloned());
                }
            }
        }
        self.spec_paths = spec_paths;
        // The new cards go in; of the rest, those still considered stay.
        let considered: HashSet<String> = cards.iter().map(|(k, _)| k.clone()).collect();
        for (key, card) in cards {
            if let Some(card) = card {
                #[cfg(test)]
                {
                    self.layouts += 1;
                }
                self.cache.insert(key, card);
            }
        }
        self.cache.retain(|k, _| considered.contains(k));
        // Plan cards are no longer hidden (the 2026-12-07 08:01 EST
        // amendment, item 3): only event rows count.
        let hidden = self.cache.values().map(|c| c.hidden).sum::<usize>();
        if hidden > 0 {
            let key = format!("hidden:{hidden}");
            if let Some(card) = self.card(&key, || {
                let text = format!("{hidden} hidden \u{b7} {}", copy::TASKS_SHOW.text);
                let mut item = self.line(&text, DIM_PT, theme().dim, w);
                item.taps.push((item.rect, ListHit::ShowHidden));
                let h = item.rect.h;
                (vec![item], h, 0)
            }) {
                #[cfg(test)]
                {
                    self.layouts += 1;
                }
                self.cache.insert(key.clone(), card);
            }
            shown.push(key);
        }
        for path in back {
            self.swiped.remove(&path);
        }
        // Each top is the sum of the heights above it.
        let mut y = 0.0;
        self.tops.clear();
        for key in &shown {
            self.tops.push(y);
            y += self.cache.get(key).map_or(0.0, |c| c.height);
        }
        self.order = shown;
        self.hidden = hidden;
        self.height = y;
        self.scroll.set_extent(y, self.viewport.h);
    }

    /// A plan's card (plan 20261116_02, 2.1 item 2): its header, its
    /// subagents, an active plan's quiet ones in a section of their own,
    /// then its agents' events, each block after the one above it, or,
    /// `compact`, its header alone; and how many of its rows were swiped
    /// away. A `spec` in progress (plan 20261206_03, 3.1) has its
    /// **Subagents** section in place of the subagent lines, and its
    /// **Open questions** after the events (2 item 2's order), compact or
    /// not.
    fn plan_card(
        &self,
        g: &PlanGroup,
        active: bool,
        compact: bool,
        spec: bool,
        wall: f64,
        w: f32,
    ) -> (Vec<Item>, f32, usize) {
        let s = self.s;
        let inner = self.inner(w);
        let Some(p) = &g.plan else {
            return (Vec::new(), 0.0, 0);
        };
        let mut blocks = Vec::new();
        let mut hidden = 0;
        let header = self.header(g, inner, CARD_PAD * s);
        let mut y = header.rect.y + header.rect.h;
        blocks.push(header);
        // A compact card is its header alone (plan 20261116_02, 2.4 item
        // 4).
        let open = !self.folded.contains(&p.path);
        if spec && !compact && open {
            // A spec's Subagents section (plan 20261206_03, 3.3 item 7).
            for item in self.subagents_section(g, &p.path, inner, y, wall) {
                y = item.rect.y + item.rect.h;
                blocks.push(item);
            }
        }
        if !compact && open {
            // A plan's subagents, then its agents' events: no agent row
            // (the 01:52 EST amendment, items 3 and 5); an active plan's
            // quiet subagents in a section that opens.
            let item = if spec {
                Item::default()
            } else {
                self.subagent_lines(g, inner, y, |c| !active || child_active(c, wall))
            };
            if item.rect.h > 0.0 {
                y += item.rect.h;
                blocks.push(item);
            }
            if active && !spec {
                let quiet = g
                    .agents
                    .iter()
                    .flat_map(|(a, _)| a.children.iter())
                    .filter(|c| shown_child(c) && !child_active(c, wall))
                    .count();
                if quiet > 0 {
                    let key = format!("{SECTION}{}", p.path);
                    let open = self.expanded.contains(&key);
                    let item = self.section_line(quiet, &key, open, inner, y);
                    y += item.rect.h;
                    blocks.push(item);
                    if open {
                        let item = self.subagent_lines(g, inner, y, |c| !child_active(c, wall));
                        y += item.rect.h;
                        blocks.push(item);
                    }
                }
            }
            for (agent, _) in &g.agents {
                let (items, n) = self.event_rows(agent, inner, y, self.swipe_holds(g));
                hidden += n;
                if let Some(last) = items.last() {
                    y = last.rect.y + last.rect.h;
                }
                blocks.extend(items);
            }
        }
        if spec && open {
            // Its open questions, after the events (plan 20261206_03, 2
            // item 2 and 3.2 A).
            for item in self.questions_section(p, inner, y) {
                y = item.rect.y + item.rect.h;
                blocks.push(item);
            }
            // Its Change…, its Sent line and its confirmation section,
            // last (2 item 2 and 3.4).
            for item in self.change_section(&p.path, inner, y) {
                y = item.rect.y + item.rect.h;
                blocks.push(item);
            }
        }
        let (confirms, questions) = self.waiting(g);
        let edge = if questions > 0 {
            theme().question
        } else if confirms > 0 {
            theme().accent
        } else if p.task {
            theme().green
        } else {
            theme().band
        };
        let (items, h) = self.panel(blocks, y, edge, inner);
        (items, h, hidden)
    }

    /// An agent's card under **Not on a plan**: its line, its goal when no
    /// project took it, and its events.
    fn session_card(
        &self,
        a: &AgentInfo,
        link: Option<&PolicyAgentLink>,
        goal: Option<&str>,
        w: f32,
    ) -> (Vec<Item>, f32, usize) {
        let s = self.s;
        let inner = self.inner(w);
        let mut blocks = Vec::new();
        let item = self.agent_line(a, link, inner, CARD_PAD * s);
        let mut y = item.rect.y + item.rect.h;
        blocks.push(item);
        if let Some(goal) = goal {
            let item = self.goal_line(a, goal, inner, y);
            y += item.rect.h;
            blocks.push(item);
        }
        let (items, hidden) = self.event_rows(a, inner, y, false);
        if let Some(last) = items.last() {
            y = last.rect.y + last.rect.h;
        }
        blocks.extend(items);
        let edge = if a.focused {
            theme().accent
        } else {
            theme().band
        };
        let (items, h) = self.panel(blocks, y, edge, inner);
        (items, h, hidden)
    }

    /// Where a card's panel and text go at width `w`.
    fn inner(&self, w: f32) -> Inner {
        let s = self.s;
        let panel_x = PAD * s;
        let panel_w = (w - 2.0 * PAD * s).max(0.0);
        Inner {
            panel_x,
            panel_w,
            x: panel_x + (EDGE + CARD_PAD) * s,
            w: (panel_w - (EDGE + 2.0 * CARD_PAD) * s).max(0.0),
        }
    }

    /// A card's panel around `blocks`, which end at `end` (2.1 item 5): its
    /// shadow, panel and coloured edge first, then the blocks; and the
    /// card's height, the gap under it included.
    fn panel(&self, blocks: Vec<Item>, end: f32, edge: [f32; 4], inner: Inner) -> (Vec<Item>, f32) {
        let s = self.s;
        let h = end + CARD_PAD * s;
        let (x, w) = (inner.panel_x, inner.panel_w);
        let mut items = vec![Item {
            rect: Rect::new(x, 0.0, w, h),
            fills: vec![
                (
                    Rect::new(x + 2.0 * s, 3.0 * s, w, h),
                    theme().shadow,
                    CARD_RADIUS * s,
                ),
                (Rect::new(x, 0.0, w, h), theme().card, CARD_RADIUS * s),
                (Rect::new(x, 0.0, EDGE * s, h), edge, 2.0 * s),
            ],
            ..Default::default()
        }];
        items.extend(blocks);
        (items, h + CARD_GAP * s)
    }

    /// A heading's line across the list: `text` at `pt` points, wrapped.
    fn line(&self, text: &str, pt: f32, colour: [f32; 4], w: f32) -> Item {
        let s = self.s;
        let px = pt * s;
        let pad = (LINE_H * s - line_h(px)).max(0.0) * 0.5;
        let mut y = pad;
        let mut texts = Vec::new();
        for l in crate::agent::wrap_hard(text, crate::agent::columns(w - 2.0 * PAD * s, px)) {
            texts.push((l, [PAD * s, y], px, colour));
            y += line_h(px);
        }
        Item {
            rect: Rect::new(0.0, 0.0, w, y + pad),
            texts,
            ..Default::default()
        }
    }

    /// The identities of a group's event rows now.
    fn event_keys(&self, g: &PlanGroup) -> HashSet<String> {
        let mut keys = HashSet::new();
        for (a, _) in &g.agents {
            if let Some(list) = self.events.get(&a.pane_id) {
                keys.extend(list.iter().map(|e| e.key(&a.pane_id)));
            }
            if let Some(q) = question_of(a) {
                keys.insert(question_key(&a.pane_id, &q));
            }
        }
        keys
    }

    /// How many rows and tasks are hidden.
    pub fn hidden(&self) -> usize {
        self.hidden
    }

    /// The refresh's answer came: its line goes.
    pub fn refreshed(&mut self) {
        if self.refreshing.take().is_some() {
            self.rebuild();
        }
    }

    /// Hides what `key` names.
    fn hide(&mut self, key: Hide) {
        match key {
            // The indicator's line hides every input it counts.
            Hide::Event(k) => {
                self.hidden_events
                    .extend(k.split(KEYS_JOIN).map(str::to_string));
            }
            // An active card goes inactive; a swipe on an inactive one does
            // nothing (the 2026-12-07 08:01 EST amendment, item 3).
            Hide::Task(path) => {
                if self.swiped.contains_key(&path) {
                    return;
                }
                let projects = self.projects(&self.projects_order);
                let Some((root, g)) = projects.iter().find_map(|pr| {
                    pr.plans
                        .iter()
                        .find(|g| g.plan.as_ref().is_some_and(|p| p.path == path))
                        .map(|g| (pr.key(), g))
                }) else {
                    return;
                };
                if !self.plan_activity(g, root).active() {
                    return;
                }
                let swipe = Swipe {
                    state: task_state(g.plan.as_ref().unwrap(), g),
                    keys: self.event_keys(g),
                    at: self.wall(),
                };
                self.swiped.insert(path, swipe);
            }
        }
        self.relayout();
    }

    /// A plan card's header at `y` (plan 20261116_02, 2.1 item 2): ☑, its
    /// title wrapped and its marks after the title's last line, the
    /// waiting marks and the task's glyph at the right, then its stage line
    /// wrapped under the title. A tap on it, its glyph aside, opens its
    /// agent, or with none folds it.
    fn header(&self, g: &PlanGroup, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let (title_px, dim_px) = (TITLE_PT * s, DIM_PT * s);
        let mut texts = Vec::new();
        let mut fills = Vec::new();
        let mut hits = Vec::new();
        let key = g.plan.as_ref().map_or(String::new(), |p| p.path.clone());
        let right = inner.x + inner.w;
        let glyph = g.plan.as_ref().filter(|p| p.task).map(|p| {
            let r = Rect::new(right - GLYPH_W * s, y, GLYPH_W * s, 28.0 * s);
            (r, p.autocontinue, p.path.clone())
        });
        // A plan's row starts with ☑, and its title ends in ↻ while its
        // task's autocontinue is on and ◎ while an agent's goal names it
        // (the active tasks overview plan, 2.1 item 1).
        let marks = g
            .plan
            .as_ref()
            .map(|p| plan_marks(p, g))
            .unwrap_or_default();
        let lead = KIND_W * s;
        // The waiting marks: amber confirmations, blue questions.
        let (confirms, questions) = self.waiting(g);
        let waiting = usize::from(confirms > 0) + usize::from(questions > 0);
        let glyph_w = glyph.as_ref().map_or(0.0, |(r, _, _)| r.w + 8.0 * s);
        let title_w = inner.w
            - lead
            - marks.len() as f32 * (TITLE_PT + MARK_GAP) * s
            - glyph_w
            - waiting as f32 * 22.0 * s;
        let title = match &g.plan {
            Some(p) => p
                .title
                .clone()
                .unwrap_or_else(|| p.path.rsplit('/').next().unwrap_or("").to_string()),
            None => copy::TASKS_NOT_ON_A_PLAN.text.to_string(),
        };
        let mut glyphs = vec![Glyph {
            text: Kind::Plan.glyph().to_string(),
            at: [inner.x, y],
            px: title_px,
            colour: theme().fg,
            after: None,
            // An agent on it still producing (2.2 item 5).
            spin: g.agents.iter().any(|(a, _)| agent_works(a)),
        }];
        let mut ty = y;
        let mut last = (0, y);
        for line in crate::agent::wrap_hard(&title, crate::agent::columns(title_w, title_px)) {
            last = (texts.len(), ty);
            texts.push((line, [inner.x + lead, ty], title_px, theme().fg));
            ty += line_h(title_px);
        }
        let mut after = String::new();
        for k in marks {
            glyphs.push(Glyph {
                text: format!("{after}{}", k.glyph()),
                at: [inner.x + lead, last.1],
                px: title_px,
                colour: theme().fg,
                after: Some(last.0),
                spin: false,
            });
            // A second mark after the first, a cell on.
            after.push(' ');
            after.push(' ');
        }
        let mut mx = right - glyph_w;
        for (n, colour) in [(questions, theme().question), (confirms, theme().accent)] {
            if n > 0 {
                mx -= 22.0 * s;
                fills.push((
                    Rect::new(mx, y + 4.0 * s, 18.0 * s, 18.0 * s),
                    colour,
                    9.0 * s,
                ));
                texts.push((
                    n.to_string(),
                    [mx + 5.0 * s, y + 5.0 * s],
                    dim_px,
                    theme().bg,
                ));
            }
        }
        if let Some(p) = &g.plan {
            let line = header_line(p, g, |d| {
                self.decision_shown(d, true) != PolicyShown::Hidden
            });
            if !line.is_empty() {
                ty += 2.0 * s;
                let cols = crate::agent::columns(inner.w - lead, dim_px);
                for l in crate::agent::wrap_hard(&line, cols) {
                    texts.push((l, [inner.x + lead, ty], dim_px, header_colour(p)));
                    ty += line_h(dim_px);
                }
            }
        }
        let mut bottom = ty;
        let mut tap_w = inner.panel_w;
        if let Some((r, on, path)) = glyph {
            fills.push((r, if on { theme().green } else { theme().band }, 14.0 * s));
            let label = if on {
                copy::TASKS_AUTO_ON.text
            } else {
                copy::TASKS_AUTO_OFF.text
            };
            texts.push((
                label.to_string(),
                [r.x + 10.0 * s, r.y + 6.0 * s],
                dim_px,
                theme().fg,
            ));
            hits.push((r, ListHit::Autocontinue { path, on: !on }));
            bottom = bottom.max(r.y + r.h);
            // The row's tap stops short of the glyph's column.
            tap_w = r.x - 4.0 * s - inner.panel_x;
        }
        let bottom = bottom + 4.0 * s;
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, bottom - y);
        // A plan's row opens its agent's view (the 01:52 EST amendment,
        // item 3); one with no agent folds.
        let open = g
            .plan
            .as_ref()
            .and(g.agents.first())
            .map(|(a, _)| ListHit::Agent(a.pane_id.clone()));
        let tap = Rect::new(inner.panel_x, y, tap_w, rect.h);
        let hide = g.plan.as_ref().map(|p| Hide::Task(p.path.clone()));
        Item {
            rect,
            texts,
            fills,
            hits,
            taps: vec![(tap, open.unwrap_or(ListHit::Fold(key)))],
            key: hide,
            glyphs,
            ..Default::default()
        }
    }

    /// A project's heading: its folder's name; its arrow opens its main
    /// agent. Projects no longer fold (plan 20261207_01, the 01:57 EST
    /// amendment, item 1).
    fn project_line(
        &self,
        p: &flankr_companion::policy::PolicyProject,
        main: Option<String>,
        y: f32,
        w: f32,
    ) -> Item {
        let s = self.s;
        let h = PROJECT_H * s;
        let rect = Rect::new(0.0, y, w, h);
        let name = if p.name.is_empty() {
            copy::TASKS_THIS_PROJECT.text.to_string()
        } else {
            p.name.clone()
        };
        // The arrow at the right edge, the right-pointing chevron in the
        // secondary ink, with the right ARROW_W of the row its own: it
        // opens the project's main agent (2.5); none without an agent.
        let arrow_w = if main.is_some() { ARROW_W * s } else { 0.0 };
        let mut chevrons = Vec::new();
        let mut taps = Vec::new();
        if let Some(pane) = main {
            chevrons.push(([w - PAD * s - 6.0 * s, y + h * 0.5], false, theme().dim));
            taps.push((
                Rect::new(w - ARROW_W * s, y, ARROW_W * s, h),
                ListHit::Agent(pane),
            ));
        }
        Item {
            rect,
            texts: vec![(
                ellipsis(&name, w - 2.0 * PAD * s - arrow_w, LINE_PT * s),
                [PAD * s, y + (h - line_h(LINE_PT * s)) * 0.5],
                LINE_PT * s,
                theme().accent,
            )],
            fills: vec![(Rect::new(0.0, y, w, h), theme().card, 0.0)],
            taps,
            key: None,
            chevrons,
            ..Default::default()
        }
    }

    /// *Not on a plan*'s heading; it no longer folds (plan 20261207_01,
    /// the 01:57 EST amendment, item 1).
    fn rest_line(&self, w: f32) -> Item {
        self.line(copy::TASKS_NOT_ON_A_PLAN.text, TITLE_PT, theme().fg, w)
    }

    /// A plan's subagents that `keep` takes, one line each, at `y`.
    fn subagent_lines(
        &self,
        g: &PlanGroup,
        inner: Inner,
        y: f32,
        keep: impl Fn(&ChildInfo) -> bool,
    ) -> Item {
        let s = self.s;
        let x = inner.x;
        let mut texts = Vec::new();
        let mut glyphs = Vec::new();
        let mut at = y;
        for (a, _) in &g.agents {
            for c in a.children.iter().filter(|c| shown_child(c) && keep(c)) {
                // ⑂, then its words (2.1 item 3); the spinner while it
                // works (2.2 items 3 and 5).
                glyphs.push(Glyph {
                    text: Kind::Subagent.glyph().to_string(),
                    at: [x, at + 2.0 * s],
                    px: LINE_PT * s,
                    colour: theme().fg,
                    after: None,
                    spin: child_works(c),
                });
                texts.push((
                    ellipsis(&c.short, inner.w - KIND_W * s, LINE_PT * s),
                    [x + KIND_W * s, at + 2.0 * s],
                    LINE_PT * s,
                    theme().fg,
                ));
                at += SUBAGENT_H * s;
            }
        }
        Item {
            rect: Rect::new(inner.panel_x, y, inner.panel_w, at - y),
            texts,
            glyphs,
            ..Default::default()
        }
    }

    /// A spec card's change blocks at `y` (plan 20261206_03, 3.4): the
    /// action row's **Change…** while `prompts.list` gave it prompts; the
    /// **Sent** line of the last change sent; and the open change's
    /// confirmation section: **Send to <agent>** (or that there is none),
    /// the full rendered text wrapped (or its error), the dim lines, and
    /// **Send** (with a text and an agent) and **Cancel**.
    fn change_section(&self, path: &str, inner: Inner, y: f32) -> Vec<Item> {
        let s = self.s;
        let (bw, bh, gap) = (BUTTON_W * s, BUTTON_H * s, BUTTON_GAP * s);
        let mut items = Vec::new();
        let mut at = y;
        if self.prompts.get(path).is_some_and(|p| !p.is_empty()) {
            let r = Rect::new(inner.x, at + gap, bw, bh);
            let item = Item {
                rect: Rect::new(inner.panel_x, at, inner.panel_w, bh + 2.0 * gap),
                fills: vec![(r, theme().band, 8.0 * s)],
                texts: vec![(
                    copy::TASKS_CHANGE.text.to_string(),
                    [r.x + 12.0 * s, r.y + (bh - line_h(LINE_PT * s)) * 0.5],
                    LINE_PT * s,
                    theme().fg,
                )],
                hits: vec![(r, ListHit::Change(path.to_string()))],
                ..Default::default()
            };
            at += item.rect.h;
            items.push(item);
        }
        if let Some((label, time)) = self.change_sent.get(path) {
            let text = copy::TASKS_CHANGE_SENT
                .fill(None, &[("label", label.as_str()), ("time", time.as_str())])
                .trim()
                .to_string();
            let item = self.wrapped(&text, DIM_PT, theme().dim, inner, at);
            at += item.rect.h;
            items.push(item);
        }
        let Some(section) = self
            .change
            .as_ref()
            .filter(|c| c.path == path)
            .and_then(|c| c.section.as_ref())
        else {
            return items;
        };
        let top = at;
        let mut texts = Vec::new();
        let mut ty = at + 6.0 * s;
        let mut put = |text: &str, pt: f32, colour: [f32; 4], ty: &mut f32| {
            let px = pt * s;
            for l in crate::agent::wrap_hard(text, crate::agent::columns(inner.w, px)) {
                texts.push((l, [inner.x, *ty], px, colour));
                *ty += line_h(px);
            }
        };
        let heading = match &section.recipient {
            Some((_, name, _)) => copy::TASKS_CHANGE_TO
                .fill(None, &[("agent", name.as_str())])
                .trim()
                .to_string(),
            None => copy::TASKS_CHANGE_NO_AGENT.text.to_string(),
        };
        put(&heading, LINE_PT, theme().fg, &mut ty);
        ty += 2.0 * s;
        match &section.shown {
            ChangeShown::Rendering => {}
            ChangeShown::Text(text) => put(text, DIM_PT, theme().fg, &mut ty),
            ChangeShown::Error(e) => put(e, DIM_PT, theme().accent, &mut ty),
        }
        ty += 2.0 * s;
        put(copy::TASKS_CHANGE_NOTE.text, DIM_PT, theme().dim, &mut ty);
        if section.recipient.as_ref().is_some_and(|r| r.2) {
            put(
                copy::TASKS_CHANGE_WORKING.text,
                DIM_PT,
                theme().dim,
                &mut ty,
            );
        }
        let mut buttons = Vec::new();
        if section.recipient.is_some() && matches!(section.shown, ChangeShown::Text(_)) {
            buttons.push((copy::TASKS_CHANGE_SEND.text, ListHit::SpecPromptSend));
        }
        buttons.push((copy::CANCEL.text, ListHit::SpecPromptCancel));
        let mut fills = Vec::new();
        let mut hits = Vec::new();
        let (mut bx, mut by) = (inner.x, ty + gap);
        for (label, hit) in buttons {
            if bx > inner.x && bx + bw > inner.x + inner.w {
                bx = inner.x;
                by += bh + gap;
            }
            let r = Rect::new(bx, by, bw, bh);
            fills.push((r, theme().band, 8.0 * s));
            texts.push((
                label.to_string(),
                [r.x + 12.0 * s, r.y + (bh - line_h(LINE_PT * s)) * 0.5],
                LINE_PT * s,
                theme().fg,
            ));
            hits.push((r, hit));
            bx += bw + gap;
        }
        let end = by + bh + 6.0 * s;
        items.push(Item {
            rect: Rect::new(inner.panel_x, top, inner.panel_w, end - top),
            texts,
            fills,
            hits,
            ..Default::default()
        });
        items
    }

    /// `text` wrapped to the card's width at `y`, in one block.
    fn wrapped(&self, text: &str, pt: f32, colour: [f32; 4], inner: Inner, y: f32) -> Item {
        let s = self.s;
        let px = pt * s;
        let mut texts = Vec::new();
        let mut ty = y + 2.0 * s;
        for l in crate::agent::wrap_hard(text, crate::agent::columns(inner.w, px)) {
            texts.push((l, [inner.x, ty], px, colour));
            ty += line_h(px);
        }
        Item {
            rect: Rect::new(inner.panel_x, y, inner.panel_w, ty + 2.0 * s - y),
            texts,
            ..Default::default()
        }
    }

    /// The spec cards whose change prompts are to be asked for with
    /// `prompts.list` (plan 20261206_03, 3.4 item 1): those laid out and
    /// not yet asked; each is asked once until [`Self::reask_prompts`].
    pub fn take_prompt_asks(&mut self) -> Vec<String> {
        let paths: Vec<String> = self
            .spec_paths
            .iter()
            .filter(|p| !self.prompts_asked.contains(*p))
            .cloned()
            .collect();
        self.prompts_asked.extend(paths.iter().cloned());
        paths
    }

    /// The overview's refresh: every spec card's prompts are asked again.
    pub fn reask_prompts(&mut self) {
        self.prompts_asked.clear();
    }

    /// `prompts.list`'s answer for `path`: its prompts, or none on an
    /// error, which draws no **Change…**.
    pub fn prompts_listed(&mut self, path: &str, result: Result<&serde_json::Value, &str>) {
        let prompts = match result {
            Ok(v) => SpecPrompt::of(v),
            Err(e) => {
                log::warn!("active tasks: prompts.list for {path}: {e}");
                Vec::new()
            }
        };
        if self.prompts.get(path) != Some(&prompts) {
            self.prompts.insert(path.to_string(), prompts);
            self.relayout();
        }
    }

    /// The plan row of `path`, as the plugin gave it.
    fn plan_row(&self, path: &str) -> Option<&PolicyPlanGroup> {
        self.overview
            .as_ref()?
            .plans
            .iter()
            .find(|p| p.path == path)
    }

    /// A tap on `path`'s **Change…** (3.4 item 2): the menu of its `plan`
    /// prompts, a divider, then its `question` prompts, drawn disabled
    /// while the plan has no open question.
    pub fn change_tapped(&mut self, path: &str) -> ChangeStep {
        let prompts = self.prompts.get(path).cloned().unwrap_or_default();
        if prompts.is_empty() {
            return ChangeStep::Nothing;
        }
        let has_questions = self.plan_row(path).is_some_and(|p| !p.questions.is_empty());
        let item = |p: &SpecPrompt| PopupItem::action(format!("{SPEC_MENU}p:{}", p.id), &p.label);
        let plan: Vec<PopupItem> = prompts
            .iter()
            .filter(|p| p.scope.is_empty() || p.scope == "plan")
            .map(item)
            .collect();
        let question: Vec<PopupItem> = prompts
            .iter()
            .filter(|p| p.scope == "question")
            .map(|p| item(p).with_enabled(has_questions))
            .collect();
        let mut items = plan;
        if !question.is_empty() {
            if !items.is_empty() {
                items.push(PopupItem::separator());
            }
            items.extend(question);
        }
        self.change = Some(Change {
            path: path.to_string(),
            prompt: None,
            question: None,
            section: None,
        });
        self.relayout();
        ChangeStep::Menu(items)
    }

    /// The **Change…** button of the change being asked for, on the
    /// screen: the menus' anchor.
    pub fn change_anchor(&self) -> Option<Rect> {
        let path = self.change.as_ref()?.path.clone();
        self.hits()
            .into_iter()
            .find(|(_, h)| *h == ListHit::Change(path.clone()))
            .map(|(r, _)| r)
    }

    /// An item of the change menus chosen, its id after [`SPEC_MENU`]:
    /// a `question` prompt opens the menu of the plan's open questions
    /// (`N. lead`); then the note, or the render.
    pub fn change_chosen(&mut self, id: &str) -> ChangeStep {
        let Some(change) = &mut self.change else {
            return ChangeStep::Nothing;
        };
        if let Some(pid) = id.strip_prefix("p:") {
            let path = change.path.clone();
            let Some(prompt) = self
                .prompts
                .get(&path)
                .and_then(|list| list.iter().find(|p| p.id == pid))
                .cloned()
            else {
                return ChangeStep::Nothing;
            };
            let question = prompt.scope == "question";
            if let Some(c) = &mut self.change {
                c.prompt = Some(prompt);
                c.question = None;
            }
            if question {
                let items = self
                    .plan_row(&path)
                    .map(|p| {
                        p.questions
                            .iter()
                            .map(|q| {
                                let words = q
                                    .lead
                                    .as_deref()
                                    .map(str::trim)
                                    .filter(|l| !l.is_empty())
                                    .unwrap_or(q.text.trim());
                                let label = format!("{}. {words}", q.n);
                                let label = if label.chars().count() > QUESTION_MENU_MAX {
                                    let kept: String =
                                        label.chars().take(QUESTION_MENU_MAX - 1).collect();
                                    format!("{}\u{2026}", kept.trim_end())
                                } else {
                                    label
                                };
                                PopupItem::action(format!("{SPEC_MENU}q:{}", q.n), label)
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if items.is_empty() {
                    return ChangeStep::Nothing;
                }
                return ChangeStep::Menu(items);
            }
            return self.change_next();
        }
        if let Some(n) = id.strip_prefix("q:").and_then(|n| n.parse().ok()) {
            change.question = Some(n);
            return self.change_next();
        }
        ChangeStep::Nothing
    }

    /// After the prompt (and its question) is chosen: the note when the
    /// prompt takes one (3.4 item 3), else the render.
    fn change_next(&mut self) -> ChangeStep {
        let Some(change) = &self.change else {
            return ChangeStep::Nothing;
        };
        let Some(prompt) = &change.prompt else {
            return ChangeStep::Nothing;
        };
        if prompt.note {
            let title = self
                .plan_row(&change.path)
                .and_then(|p| p.title.clone())
                .unwrap_or_else(|| change.path.rsplit('/').next().unwrap_or("").to_string());
            return ChangeStep::Note(
                copy::TASKS_CHANGE_CHIP
                    .fill(None, &[("plan", title.as_str())])
                    .trim()
                    .to_string(),
            );
        }
        self.change_render(None)
    }

    /// The owner's note, submitted from the message card: the render.
    pub fn note_given(&mut self, note: &str) -> ChangeStep {
        self.change_render(Some(note))
    }

    /// Opens the confirmation section, rendering, with its agent (3.4
    /// item 4), and gives `prompts.render`'s params.
    fn change_render(&mut self, note: Option<&str>) -> ChangeStep {
        let Some(change) = &self.change else {
            return ChangeStep::Nothing;
        };
        let Some(prompt) = &change.prompt else {
            return ChangeStep::Nothing;
        };
        let mut params = serde_json::json!({ "path": change.path, "id": prompt.id });
        if let Some(n) = change.question {
            params["question"] = serde_json::json!(n);
        }
        if let Some(note) = note {
            params["note"] = serde_json::json!(note);
        }
        let recipient = self.recipient(&change.path);
        if let Some(c) = &mut self.change {
            c.section = Some(ChangeSection {
                shown: ChangeShown::Rendering,
                recipient,
            });
        }
        self.relayout();
        ChangeStep::Render(params)
    }

    /// The agent a change to `path` goes to (3.4 item 4), by
    /// [`spec_prompt_recipient`]: its pane, shown name and whether it is
    /// working.
    fn recipient(&self, path: &str) -> Option<(String, String, bool)> {
        let projects = self.projects(&self.projects_order);
        let (project, g) = projects.iter().find_map(|pr| {
            pr.plans
                .iter()
                .find(|g| g.plan.as_ref().is_some_and(|p| p.path == path))
                .map(|g| (pr, g))
        })?;
        let a = spec_prompt_recipient(g, project, &self.agents)?;
        Some((
            a.pane_id.clone(),
            flankr_companion::cross::shown_name(a),
            agent_works(a),
        ))
    }

    /// `prompts.render`'s answer: its text, or its error, in the section.
    pub fn rendered(&mut self, result: Result<&serde_json::Value, &str>) {
        let Some(section) = self
            .change
            .as_mut()
            .and_then(|c| c.section.as_mut())
            .filter(|s| s.shown == ChangeShown::Rendering)
        else {
            return;
        };
        section.shown = match result {
            Ok(v) => match v.get("text").and_then(|t| t.as_str()) {
                Some(t) if !t.is_empty() => ChangeShown::Text(t.to_string()),
                _ => ChangeShown::Error("prompts.render gave no text".to_string()),
            },
            Err(e) => ChangeShown::Error(e.to_string()),
        };
        self.relayout();
    }

    /// **Send** (3.4 items 6 and 7): the message to send, the rendered
    /// text unchanged, to its agent; the section closes and the plan's
    /// **Sent** line shows `time`. `None` without a text or an agent.
    pub fn change_send(&mut self, time: &str) -> Option<flankr_companion::Input> {
        let change = self.change.as_ref()?;
        let section = change.section.as_ref()?;
        let (ChangeShown::Text(text), Some((pane_id, _, _))) = (&section.shown, &section.recipient)
        else {
            return None;
        };
        let input = flankr_companion::Input::SendMessage {
            pane_id: pane_id.clone(),
            text: text.clone(),
            label: SPEC_PROMPT_LABEL.to_string(),
        };
        let label = change
            .prompt
            .as_ref()
            .map(|p| p.label.clone())
            .unwrap_or_default();
        self.change_sent
            .insert(change.path.clone(), (label, time.to_string()));
        self.change = None;
        self.relayout();
        Some(input)
    }

    /// **Cancel**, or the note's card closed unsent: the change ends and
    /// nothing is sent.
    pub fn change_cancel(&mut self) {
        if self.change.take().is_some() {
            self.relayout();
        }
    }

    /// A spec card's **Subagents** section at `y` (plan 20261206_03, 3.3):
    /// its heading; the live rows, working ones with the spinner; then
    /// **N finished**, closed by default, and, open, the finished rows.
    /// Nothing when no linked agent has a subagent (item 6).
    fn subagents_section(
        &self,
        g: &PlanGroup,
        path: &str,
        inner: Inner,
        y: f32,
        wall: f64,
    ) -> Vec<Item> {
        let s = self.s;
        let rows = subagent_rows(g, wall);
        if rows.live.is_empty() && rows.finished_total == 0 {
            return Vec::new();
        }
        let mut items = vec![self.section_head(copy::TASKS_SUBAGENTS.text, inner, y)];
        let mut at = y + SECTION_HEAD_H * s;
        for row in &rows.live {
            let item = self.subagent_row(g, row, inner, at);
            at += item.rect.h;
            items.push(item);
        }
        if rows.finished_total > 0 {
            let key = format!("{SUBAGENTS_FINISHED}{path}");
            let open = self.expanded.contains(&key);
            let text = copy::TASKS_SUBAGENTS_FINISHED
                .fill(None, &[("n", &rows.finished_total.to_string())])
                .trim()
                .to_string();
            let item = self.fold_line(&text, &key, open, inner, at);
            at += item.rect.h;
            items.push(item);
            if open {
                for row in &rows.finished {
                    let item = self.subagent_row(g, row, inner, at);
                    at += item.rect.h;
                    items.push(item);
                }
            }
        }
        items
    }

    /// A section's dim heading line at `y`, with no tap.
    fn section_head(&self, text: &str, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let h = SECTION_HEAD_H * s;
        Item {
            rect: Rect::new(inner.panel_x, y, inner.panel_w, h),
            texts: vec![(
                ellipsis(text, inner.w, DIM_PT * s),
                [inner.x, y + (h - line_h(DIM_PT * s)) * 0.5],
                DIM_PT * s,
                theme().dim,
            )],
            ..Default::default()
        }
    }

    /// One subagent row at `y` (plan 20261206_03, 3.3 item 4): ⑂, or the
    /// spinner while it works, and `<short> · <doing> · <elapsed>` cut to
    /// the card's width; a row not working, or asking (3.2 B), in the
    /// secondary ink. A tap opens its parent's view with it selected.
    fn subagent_row(&self, g: &PlanGroup, row: &SubagentRow, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let h = SUBAGENT_H * s;
        let asking = g
            .agents
            .iter()
            .filter(|(a, _)| a.pane_id == row.pane_id)
            .flat_map(|(a, _)| a.children.iter())
            .any(|c| c.id == row.child_id && matches!(c.turn, Some(Turn::Asking { .. })));
        let colour = if row.working && !asking {
            theme().fg
        } else {
            theme().dim
        };
        let elapsed = row.elapsed_secs.map(elapsed_text).unwrap_or_default();
        let text = [row.short.as_str(), row.doing.as_str(), elapsed.as_str()]
            .iter()
            .filter(|t| !t.trim().is_empty())
            .map(|t| t.trim())
            .collect::<Vec<_>>()
            .join(" \u{b7} ");
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, h);
        Item {
            rect,
            texts: vec![(
                ellipsis(&text, inner.w - KIND_W * s, LINE_PT * s),
                [inner.x + KIND_W * s, y + 2.0 * s],
                LINE_PT * s,
                colour,
            )],
            taps: vec![(
                rect,
                ListHit::Subagent {
                    pane_id: row.pane_id.clone(),
                    child_id: row.child_id.clone(),
                },
            )],
            glyphs: vec![Glyph {
                text: Kind::Subagent.glyph().to_string(),
                at: [inner.x, y + 2.0 * s],
                px: LINE_PT * s,
                colour,
                after: None,
                spin: row.working,
            }],
            ..Default::default()
        }
    }

    /// A spec card's **Open questions · N** section at `y` (plan
    /// 20261206_03, 3.2 A): closed by default; open, one row per
    /// unanswered item, a tap opening the plan page. Nothing with no
    /// items (an older daemon's, or none left).
    fn questions_section(&self, p: &PolicyPlanGroup, inner: Inner, y: f32) -> Vec<Item> {
        if p.questions.is_empty() {
            return Vec::new();
        }
        let n = (p.open_questions.unwrap_or(0) as usize).max(p.questions.len());
        let key = format!("{OPEN_QUESTIONS}{}", p.path);
        let open = self.expanded.contains(&key);
        let text = copy::TASKS_OPEN_QUESTIONS_SECTION
            .fill(None, &[("n", &n.to_string())])
            .trim()
            .to_string();
        let head = self.fold_line(&text, &key, open, inner, y);
        let mut at = head.rect.y + head.rect.h;
        let mut items = vec![head];
        if open {
            for q in &p.questions {
                let item = self.question_row(q, &p.path, inner, at);
                at += item.rect.h;
                items.push(item);
            }
        }
        items
    }

    /// One open question's row at `y` (3.2 A): `N.` and its lead, else
    /// its text's first words, in two lines at most, then a dim
    /// *recommended* when it has a recommendation.
    fn question_row(&self, q: &PlanQuestion, path: &str, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let px = LINE_PT * s;
        let x = inner.x + CHEVRON_W * s;
        let cols = crate::agent::columns(inner.w - CHEVRON_W * s, px);
        let words = q
            .lead
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .unwrap_or(q.text.trim());
        let mut lines = crate::agent::wrap_hard(&format!("{}. {words}", q.n), cols);
        if lines.len() > 2 {
            lines.truncate(2);
            let kept: String = lines[1].chars().take(cols.saturating_sub(1)).collect();
            lines[1] = format!("{}\u{2026}", kept.trim_end());
        }
        let mut texts = Vec::new();
        let mut ty = y + 2.0 * s;
        for l in &lines {
            texts.push((l.clone(), [x, ty], px, theme().fg));
            ty += line_h(px);
        }
        if q.recommended {
            let word = copy::TASKS_QUESTION_RECOMMENDED.text;
            let last = lines.last().map_or(0, |l| l.chars().count());
            if last + 1 + word.chars().count() <= cols {
                // After the last line, a space on.
                let lx = x + (last + 1) as f32 * px * 0.5;
                texts.push((word.to_string(), [lx, ty - line_h(px)], px, theme().dim));
            } else {
                texts.push((word.to_string(), [x, ty], px, theme().dim));
                ty += line_h(px);
            }
        }
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, ty + 2.0 * s - y);
        Item {
            rect,
            texts,
            taps: vec![(rect, ListHit::PlanPage(path.to_string()))],
            ..Default::default()
        }
    }

    /// An agent's own goal that names no plan (2.1 item 2): ◎ and the
    /// goal's first line wrapped, the spinner while its agent works; a tap
    /// opens the agent.
    fn goal_line(&self, a: &AgentInfo, goal: &str, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let px = LINE_PT * s;
        let x = inner.x;
        let mut texts = Vec::new();
        let mut ty = y + 2.0 * s;
        for l in crate::agent::wrap_hard(goal, crate::agent::columns(inner.w - KIND_W * s, px)) {
            texts.push((l, [x + KIND_W * s, ty], px, theme().fg));
            ty += line_h(px);
        }
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, ty + 2.0 * s - y);
        Item {
            rect,
            texts,
            taps: vec![(rect, ListHit::Agent(a.pane_id.clone()))],
            glyphs: vec![Glyph {
                text: Kind::Goal.glyph().to_string(),
                at: [x, y + 2.0 * s],
                px,
                colour: theme().fg,
                after: None,
                spin: agent_works(a),
            }],
            ..Default::default()
        }
    }

    /// The agents whose goal names no plan here: none of the plans has
    /// them linked by their goal.
    fn goal_agents(&self, projects: &[ProjectGroup]) -> Vec<(AgentInfo, String)> {
        let by_goal: HashSet<&str> = projects
            .iter()
            .flat_map(|p| p.plans.iter())
            .filter(|g| g.plan.is_some())
            .flat_map(|g| g.agents.iter())
            .filter(|(_, l)| l.as_ref().is_some_and(|l| l.linked_by == "goal"))
            .map(|(a, _)| a.pane_id.as_str())
            .collect();
        self.agents
            .iter()
            .filter(|a| a.agent != "shell" && !by_goal.contains(a.pane_id.as_str()))
            .filter_map(|a| {
                let goal = a.goal.as_deref()?.trim();
                (!goal.is_empty())
                    .then(|| (a.clone(), goal.lines().next().unwrap_or("").to_string()))
            })
            .collect()
    }

    /// The **N inactive** row (2.3): its chevron, right while closed;
    /// a tap opens and closes it.
    fn inactive_line(&self, n: usize, key: &str, open: bool, y: f32, w: f32) -> Item {
        let s = self.s;
        let h = 28.0 * s;
        let rect = Rect::new(0.0, y, w, h);
        Item {
            rect,
            texts: vec![(
                copy::TASKS_INACTIVE
                    .fill(None, &[("n", &n.to_string())])
                    .trim()
                    .to_string(),
                [(PAD + CHEVRON_W) * s, y + (h - line_h(DIM_PT * s)) * 0.5],
                DIM_PT * s,
                theme().dim,
            )],
            taps: vec![(rect, ListHit::Fold(key.to_string()))],
            chevrons: vec![([PAD * s + 6.0 * s, y + h * 0.5], open, theme().dim)],
            ..Default::default()
        }
    }

    /// A card's section's fold row at `y` (plan 20261116_02, 2.1 item 2):
    /// *N inactive* and its chevron, right while closed; a tap opens and
    /// closes it.
    fn section_line(&self, n: usize, key: &str, open: bool, inner: Inner, y: f32) -> Item {
        let text = copy::TASKS_INACTIVE
            .fill(None, &[("n", &n.to_string())])
            .trim()
            .to_string();
        self.fold_line(&text, key, open, inner, y)
    }

    /// A card's fold row at `y`: `text` after its chevron, right while
    /// closed; a tap on it opens and closes `key`.
    fn fold_line(&self, text: &str, key: &str, open: bool, inner: Inner, y: f32) -> Item {
        let s = self.s;
        let h = 24.0 * s;
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, h);
        Item {
            rect,
            texts: vec![(
                ellipsis(text, inner.w - CHEVRON_W * s, DIM_PT * s),
                [inner.x + CHEVRON_W * s, y + (h - line_h(DIM_PT * s)) * 0.5],
                DIM_PT * s,
                theme().dim,
            )],
            taps: vec![(rect, ListHit::Fold(key.to_string()))],
            chevrons: vec![([inner.x + 6.0 * s, y + h * 0.5], open, theme().dim)],
            ..Default::default()
        }
    }

    /// The wall clock, in seconds since 1970, for `last_activity`'s age.
    fn wall(&self) -> f64 {
        self.wall.unwrap_or_else(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |d| d.as_secs_f64())
        })
    }

    /// Sets the wall clock the ages are taken at (tests).
    #[cfg(test)]
    pub fn set_wall(&mut self, secs: f64) {
        self.wall = Some(secs);
        self.relayout();
    }

    /// Whether something of `a` waits on the owner (2.3 item 3): its
    /// question, a confirmation open on its pane, or the policy's `ask`.
    fn waits(&self, a: &AgentInfo, link: Option<&PolicyAgentLink>) -> bool {
        question_of(a).is_some()
            || self.confirm_panes.iter().any(|(id, p)| {
                *p == a.pane_id && self.confirms.get(id).is_some_and(Option::is_none)
            })
            || link
                .and_then(|l| l.last_decision.as_ref())
                .is_some_and(|d| d.decision == "ask")
            || self.events.get(&a.pane_id).is_some_and(|l| {
                l.iter()
                    .rev()
                    .find_map(|e| match &e.kind {
                        EventKind::Decision(d) => Some(d.decision == "ask"),
                        _ => None,
                    })
                    .unwrap_or(false)
            })
    }

    /// How `d` shows (plan 20261116_02, 2.2), `newest` being whether it is
    /// its pane's newest decision.
    fn decision_shown(&self, d: &PolicyDecision, newest: bool) -> PolicyShown {
        let open = d
            .confirm_id
            .is_some_and(|id| self.confirms.get(&id).is_some_and(Option::is_none));
        policy_shown(d, newest, open)
    }

    /// Whether a decision of `a`'s can still cause an action (2.2 item 1):
    /// its link's last, or one of its events'.
    fn policy_actionable(&self, a: &AgentInfo, link: Option<&PolicyAgentLink>) -> bool {
        let newest = self.newest_decision(&a.pane_id);
        link.and_then(|l| l.last_decision.as_ref())
            .is_some_and(|d| self.decision_shown(d, true) == PolicyShown::Actionable)
            || self.events.get(&a.pane_id).is_some_and(|list| {
                list.iter().any(|e| match &e.kind {
                    EventKind::Decision(d) => {
                        self.decision_shown(d, newest == Some(d.summary_serial))
                            == PolicyShown::Actionable
                    }
                    _ => false,
                })
            })
    }

    /// The serial of the newest decision kept for `pane`.
    fn newest_decision(&self, pane: &str) -> Option<u64> {
        self.events
            .get(pane)?
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::Decision(d) => Some((e.came, d.summary_serial)),
                _ => None,
            })
            .max_by_key(|(came, _)| *came)
            .map(|(_, serial)| serial)
    }

    /// Whether `g`'s card is swiped to inactive and stays so (the
    /// 2026-12-07 08:01 EST amendment, item 3): nothing new since the
    /// swipe, no new event row or waiting input, the same task state, and
    /// no agent of it active after the swipe.
    fn swipe_holds(&self, g: &PlanGroup) -> bool {
        let Some(p) = &g.plan else {
            return false;
        };
        let Some(swipe) = self.swiped.get(&p.path) else {
            return false;
        };
        swipe.state == task_state(p, g)
            && self.event_keys(g).is_subset(&swipe.keys)
            && !g.agents.iter().any(|(a, _)| {
                flankr_companion::policy::last_activity_secs(a).is_some_and(|t| t > swipe.at)
            })
    }

    /// When `a`'s waiting question was asked (the 2026-12-07 08:04 EST
    /// amendment, item 1): its pending question's `ts`, else, for a turn
    /// asking, the agent's last activity; as "HH:MM" and in seconds.
    fn question_asked(&self, a: &AgentInfo) -> (Option<String>, Option<f64>) {
        if let Some(q) = a.session.as_ref().and_then(|s| s.pending_question.as_ref()) {
            return (clock(&q.ts), flankr_companion::cross::rfc3339_secs(&q.ts));
        }
        let wall = self.wall();
        (
            a.last_activity.as_deref().and_then(clock),
            age_secs(a, wall).map(|t| wall - t),
        )
    }

    /// When the open confirmation `id` on `pane` was asked.
    fn confirm_asked(&self, pane: &str, id: u64) -> Option<f64> {
        self.events.get(pane)?.iter().find_map(|e| match &e.kind {
            EventKind::Confirmation { confirm_id, .. } if *confirm_id == id => Some(e.asked),
            EventKind::Decision(d) if d.confirm_id == Some(id) => Some(e.asked),
            _ => None,
        })
    }

    /// `a`'s waiting inputs and when each was asked: its question, its
    /// open confirmations, and its policy's waiting ask (the link's last
    /// decision, or its newest decision event).
    fn waiting_inputs(
        &self,
        a: &AgentInfo,
        link: Option<&PolicyAgentLink>,
    ) -> Vec<(Waiting, Option<f64>)> {
        let mut out = Vec::new();
        if question_of(a).is_some() {
            out.push((Waiting::Question, self.question_asked(a).1));
        }
        for (id, p) in &self.confirm_panes {
            if *p == a.pane_id && self.confirms.get(id).is_some_and(Option::is_none) {
                out.push((Waiting::Confirm, self.confirm_asked(p, *id)));
            }
        }
        let newest = self.newest_decision(&a.pane_id);
        let event_ask = self.events.get(&a.pane_id).and_then(|l| {
            l.iter().find_map(|e| match &e.kind {
                EventKind::Decision(d)
                    if d.decision == "ask" && newest == Some(d.summary_serial) =>
                {
                    Some(e.asked)
                }
                _ => None,
            })
        });
        if let Some(t) = event_ask {
            out.push((Waiting::Confirm, Some(t)));
        } else if let Some(d) = link
            .and_then(|l| l.last_decision.as_ref())
            .filter(|d| d.decision == "ask")
        {
            out.push((
                Waiting::Confirm,
                flankr_companion::cross::rfc3339_secs(&d.at),
            ));
        }
        out
    }

    /// Whether a waiting input asked at `asked` is drawn as the dim line
    /// (the 2026-12-07 08:04 EST amendment, item 3): on a swiped card, or
    /// asked more than three days ago. One with no time is drawn in full.
    fn input_dim(&self, asked: Option<f64>, swiped: bool) -> bool {
        swiped || asked.is_some_and(|t| self.wall() - t > PLAN_FRESH_SECS)
    }

    /// What makes a plan's card and its project active (plan 20261116_02,
    /// 2.4 item 1), and whether it has an allocated session under `root`.
    fn plan_activity(&self, g: &PlanGroup, root: &str) -> CardActivity {
        let wall = self.wall();
        CardActivity {
            task: g.plan.as_ref().is_some_and(|p| p.task),
            owner_input: g.agents.iter().any(|(a, l)| self.waits(a, l.as_ref())),
            session_active: g.agents.iter().any(|(a, _)| recent(a, wall)),
            policy_actionable: g
                .agents
                .iter()
                .any(|(a, l)| self.policy_actionable(a, l.as_ref())),
            allocated: has_allocated_session(g, root),
        }
    }

    /// The same for an agent's own card: its session is allocated.
    fn session_activity(&self, a: &AgentInfo, link: Option<&PolicyAgentLink>) -> CardActivity {
        CardActivity {
            task: false,
            owner_input: self.waits(a, link),
            session_active: recent(a, self.wall()),
            policy_actionable: self.policy_actionable(a, link),
            allocated: true,
        }
    }

    /// `project`'s score, in seconds since 1970 (plan 20261116_02, the
    /// 2026-12-07 08:54 EST amendment, item 1), as [`tasks::score`] gives
    /// it (plan 20261207_01, 2.2 item 3): the newest of its sessions
    /// (every agent whose directory lies in its root and its plans'
    /// agents, shells left out), the present for one working now, else
    /// its last activity; its plans' `updated_at`; and each plan's
    /// [`Self::plan_signals`]. `None` with none, and for *Not on a plan*.
    fn project_score(&self, project: &ProjectGroup, wall: f64) -> Option<f64> {
        let root = project.project.as_ref()?.root.as_str();
        let at = |kind, at| Signal {
            kind,
            at,
            boosted: false,
        };
        let mut signals: Vec<Signal> = self
            .overview
            .iter()
            .flat_map(|o| o.plans.iter())
            .filter(|p| p.project.as_ref().is_some_and(|pr| pr.root == root))
            .filter_map(|p| p.updated_secs())
            .map(|t| at(SignalKind::PlanUpdated, t))
            .collect();
        let sessions = project
            .plans
            .iter()
            .flat_map(|g| g.agents.iter().map(|(a, _)| a))
            .chain(
                self.agents
                    .iter()
                    .filter(|a| !root.is_empty() && self.home_root(a) == Some(root)),
            )
            .filter(|a| a.agent != "shell");
        for a in sessions {
            if agent_works(a) {
                signals.push(at(SignalKind::Working, wall));
            } else if let Some(t) = age_secs(a, wall) {
                signals.push(at(SignalKind::LastActivity, wall - t));
            }
        }
        for g in &project.plans {
            signals.extend(self.plan_signals(g));
        }
        tasks::score(&signals).map(|(score, _)| score)
    }

    /// The project `a` works in: the deepest project root that holds its
    /// folder (plan 20261116_02, the 2026-12-08 19:24 EST amendment, item
    /// 5, with 19:42 EST's item 1), so an agent in a worktree that is a project of its own counts
    /// for it, not for the repository around it.
    fn home_root(&self, a: &AgentInfo) -> Option<&str> {
        // Its folder: its herdr worktree, else its cwd (the 2026-12-08
        // 19:42 EST amendment, item 1).
        let folder = a
            .worktree
            .as_ref()
            .map(|w| w.path.as_str())
            .filter(|p| !p.is_empty())
            .or(a.cwd.as_deref())?;
        let inside = |root: &str| {
            let root = root.trim_end_matches('/');
            folder == root
                || folder
                    .strip_prefix(root)
                    .is_some_and(|rest| rest.starts_with('/'))
        };
        self.overview
            .iter()
            .flat_map(|o| o.plans.iter())
            .filter_map(|p| p.project.as_ref())
            .map(|p| p.root.as_str())
            .filter(|root| !root.is_empty() && inside(root))
            .max_by_key(|root| root.trim_end_matches('/').len())
    }

    /// The agent a project title's arrow opens: of its plans' agents and
    /// every agent whose project is this one by [`Self::home_root`] (its
    /// herdr worktree, else its cwd; the deepest root), shells left out,
    /// the one with the newest `last_activity`, else the least `idle_ms`
    /// (plan 20261114_01's step 5, with plan 20261116_02's 2026-12-08
    /// 19:24 and 19:42 EST amendments). `None` for Not on a plan and a
    /// project with no agent.
    fn main_agent(&self, project: &ProjectGroup) -> Option<String> {
        let root = project.project.as_ref().map(|p| p.root.as_str())?;
        let mut found: Vec<&AgentInfo> = Vec::new();
        let linked = project
            .plans
            .iter()
            .flat_map(|g| g.agents.iter().map(|(a, _)| a));
        let here = self
            .agents
            .iter()
            .filter(|a| !root.is_empty() && self.home_root(a) == Some(root));
        for a in linked.chain(here) {
            if a.agent != "shell" && !found.iter().any(|f| f.pane_id == a.pane_id) {
                found.push(a);
            }
        }
        found
            .into_iter()
            .min_by(|a, b| {
                use std::cmp::Ordering::{Equal, Greater, Less};
                let last = flankr_companion::policy::last_activity_secs;
                match (last(a), last(b)) {
                    (Some(x), Some(y)) => y.total_cmp(&x),
                    (Some(_), None) => Less,
                    (None, Some(_)) => Greater,
                    (None, None) => match (a.idle_ms, b.idle_ms) {
                        (Some(x), Some(y)) => x.cmp(&y),
                        (Some(_), None) => Less,
                        (None, Some(_)) => Greater,
                        (None, None) => Equal,
                    },
                }
            })
            .map(|a| a.pane_id.clone())
    }

    /// A plan card's own signals (plan 20261207_01, the 01:57 EST
    /// amendment, item 2): its `updated_at`; its waiting inputs at their
    /// asked times; and, with an active task or an actionable policy
    /// decision, its newest event's time, else its `updated_at`. The last
    /// two are boosted by [`tasks::PRIORITY_BOOST_SECS`], except on a card whose
    /// swipe holds.
    fn plan_signals(&self, g: &PlanGroup) -> Vec<Signal> {
        let boosted = !self.swipe_holds(g);
        let mut signals = Vec::new();
        if let Some(t) = g.plan.as_ref().and_then(|p| p.updated_secs()) {
            signals.push(Signal {
                kind: SignalKind::PlanUpdated,
                at: t,
                boosted: false,
            });
        }
        for (a, link) in &g.agents {
            signals.extend(
                self.waiting_inputs(a, link.as_ref())
                    .into_iter()
                    .filter_map(|(_, t)| t)
                    .map(|t| Signal {
                        kind: SignalKind::Asked,
                        at: t,
                        boosted,
                    }),
            );
        }
        let Some(p) = &g.plan else {
            return signals;
        };
        let actionable = g
            .agents
            .iter()
            .any(|(a, l)| self.policy_actionable(a, l.as_ref()));
        if p.task || actionable {
            let newest_event = g
                .agents
                .iter()
                .filter_map(|(a, _)| self.events.get(&a.pane_id))
                .flatten()
                .map(|e| e.asked)
                .reduce(f64::max);
            if let Some(t) = newest_event.or_else(|| p.updated_secs()) {
                signals.push(Signal {
                    kind: SignalKind::Task,
                    at: t,
                    boosted,
                });
            }
        }
        signals
    }

    /// Whether `g`'s plan is listed: its own score within three days of
    /// `wall` (plan 20261207_01, the 18:38 EST amendment, items 1 and 3):
    /// [`Self::plan_signals`] and each linked agent's own signal, the
    /// present for one working now, else its last activity.
    fn plan_active(&self, g: &PlanGroup, wall: f64) -> bool {
        let mut signals = self.plan_signals(g);
        for (a, _) in g.agents.iter().filter(|(a, _)| a.agent != "shell") {
            let (kind, at) = if agent_works(a) {
                (SignalKind::Working, wall)
            } else if let Some(t) = age_secs(a, wall) {
                (SignalKind::LastActivity, wall - t)
            } else {
                continue;
            };
            signals.push(Signal {
                kind,
                at,
                boosted: false,
            });
        }
        tasks::score(&signals).is_some_and(|(t, _)| tasks::active(t, wall))
    }

    /// Whether `g` is a plan with a linked agent working now (plan
    /// 20261207_01, the 18:38 EST amendment, item 2).
    fn plan_built(&self, g: &PlanGroup) -> bool {
        g.plan.is_some()
            && g.agents
                .iter()
                .any(|(a, _)| a.agent != "shell" && agent_works(a))
    }

    /// The confirmations and questions waiting on `g`'s card that are
    /// drawn in full: a dim one has no badge (the 2026-12-07 08:01 EST
    /// amendment, item 4).
    fn waiting(&self, g: &PlanGroup) -> (usize, usize) {
        let swiped = self.swipe_holds(g);
        let mut confirms = 0;
        let mut questions = 0;
        for (a, _) in &g.agents {
            confirms += self
                .confirm_panes
                .iter()
                .filter(|(id, p)| {
                    *p == &a.pane_id
                        && self.confirms.get(id).is_some_and(Option::is_none)
                        && !self.input_dim(self.confirm_asked(p, **id), swiped)
                })
                .count();
            if question_of(a).is_some() && !self.input_dim(self.question_asked(a).1, swiped) {
                questions += 1;
            }
        }
        (confirms, questions)
    }

    fn agent_line(
        &self,
        a: &AgentInfo,
        link: Option<&PolicyAgentLink>,
        inner: Inner,
        y: f32,
    ) -> Item {
        let s = self.s;
        let running: Vec<String> = a
            .children
            .iter()
            .filter(|c| !c.finished)
            .map(|c| c.short.clone())
            .collect();
        let x = inner.x + KIND_W * s;
        let text_w = inner.w - KIND_W * s;
        let mut name = a.name.clone().unwrap_or_else(|| a.agent.clone());
        if let Some(b) = worktree_shown(a, link) {
            name = format!("{name} \u{b7} {b}");
        }
        let mut ty = y;
        let mut texts = vec![(
            ellipsis(&name, text_w, LINE_PT * s),
            [x, ty],
            LINE_PT * s,
            theme().fg,
        )];
        ty += line_h(LINE_PT * s) + 2.0 * s;
        let mut second = turn_word(a);
        if let Some(n) = a.subagents_running.filter(|n| *n > 0) {
            second.push_str(&format!(" \u{b7} {n} running"));
        }
        if let Some(d) = link
            .and_then(|l| l.last_decision.as_ref())
            .filter(|d| self.decision_shown(d, true) != PolicyShown::Hidden)
        {
            second.push_str(&format!(
                " \u{b7} {}{}",
                crate::agent::POLICY_LEAD,
                self.decision_line(d)
            ));
        }
        let cols = crate::agent::columns(text_w, DIM_PT * s);
        for l in crate::agent::wrap_hard(&second, cols) {
            texts.push((l, [x, ty], DIM_PT * s, theme().dim));
            ty += line_h(DIM_PT * s);
        }
        for c in &running {
            texts.push((
                ellipsis(c, text_w - INDENT * s, DIM_PT * s),
                [x + INDENT * s, ty],
                DIM_PT * s,
                theme().dim,
            ));
            ty += CHILD_H * s;
        }
        let rect = Rect::new(inner.panel_x, y, inner.panel_w, ty + 4.0 * s - y);
        // An agent with no kind of its own spins in its lead while it
        // works (2.2 item 5).
        let glyphs = if agent_works(a) {
            vec![Glyph {
                text: String::new(),
                at: [inner.x, y],
                px: LINE_PT * s,
                colour: theme().fg,
                after: None,
                spin: true,
            }]
        } else {
            Vec::new()
        };
        Item {
            rect,
            texts,
            taps: vec![(rect, ListHit::Agent(a.pane_id.clone()))],
            key: None,
            glyphs,
            ..Default::default()
        }
    }

    /// A decision's words, with its confirmation's state for a continue.
    fn decision_line(&self, d: &PolicyDecision) -> String {
        let mut line = d.line();
        if let Some(id) = d.confirm_id {
            let word = match self.confirms.get(&id) {
                Some(Some(o)) if o == "sent" => copy::POLICY_SENT.text,
                Some(Some(_)) => copy::POLICY_DECLINED.text,
                _ => copy::POLICY_WAITING.text,
            };
            line = format!("{line} \u{2014} {word}");
        }
        line
    }

    /// `a`'s events and its open question from `y` down, oldest first,
    /// each a section of the card (plan 20261116_02, 2.2 item 3): its time,
    /// its text wrapped, then its buttons under the text, the section
    /// owning the whole span; and how many were left out, swiped away.
    ///
    /// The waiting inputs on a `swiped` card, or asked more than three
    /// days ago, are the indicator after the rows, "1 question from
    /// Claude", with no buttons; its tap opens the agent (the 2026-12-07
    /// 08:01 EST amendment, item 4, 08:04 EST, item 3, and 08:55 EST). A question is an event row, "Asked ·
    /// <question> · <time>" (08:04 EST, item 1).
    fn event_rows(
        &self,
        a: &AgentInfo,
        inner: Inner,
        mut y: f32,
        swiped: bool,
    ) -> (Vec<Item>, usize) {
        let s = self.s;
        let x = inner.x;
        let mut rows: Vec<RowSpec> = Vec::new();
        // The waiting inputs drawn as the indicator, by their keys.
        let mut dim_confirms: Vec<String> = Vec::new();
        let mut dim_questions: Vec<String> = Vec::new();
        let mut kept: Vec<&Event> = self
            .events
            .get(&a.pane_id)
            .map(|l| l.iter().collect())
            .unwrap_or_default();
        kept.sort_by_key(|e| e.came);
        let newest = self.newest_decision(&a.pane_id);
        for e in &kept {
            // A resolved or stale decision is left out; the newest stop
            // stays as the outcome (plan 20261116_02, 2.2).
            if let EventKind::Decision(d) = &e.kind
                && self.decision_shown(d, newest == Some(d.summary_serial)) == PolicyShown::Hidden
            {
                continue;
            }
            let open = e.open(&self.confirms);
            // A waiting confirmation or ask, dim: its one line.
            let waiting = match &e.kind {
                EventKind::Confirmation { .. } => open,
                EventKind::Decision(d) => {
                    (d.decision == "continue" && open)
                        || (d.decision == "ask" && newest == Some(d.summary_serial))
                }
            };
            if waiting && self.input_dim(Some(e.asked), swiped) {
                dim_confirms.push(e.key(&a.pane_id));
                continue;
            }
            let (label, colour, buttons) = match &e.kind {
                EventKind::Confirmation {
                    confirm_id,
                    command,
                    requester,
                    outcome,
                } => {
                    let who = if requester == flankr_companion::policy::PRINCIPAL_ID {
                        copy::POLICY_REQUESTER.text.to_string()
                    } else {
                        requester.clone()
                    };
                    let mut text = format!("{} \u{b7} {who}: {command}", copy::TASKS_APPROVAL.text);
                    if let Some(o) = outcome {
                        text.push_str(&format!(" \u{2014} {o}"));
                    }
                    let b = if open {
                        vec![
                            (
                                copy::TASKS_APPROVE.text.to_string(),
                                ListHit::Confirm {
                                    confirm_id: *confirm_id,
                                    approve: true,
                                },
                            ),
                            (
                                copy::TASKS_DENY.text.to_string(),
                                ListHit::Confirm {
                                    confirm_id: *confirm_id,
                                    approve: false,
                                },
                            ),
                        ]
                    } else {
                        Vec::new()
                    };
                    (text, theme().accent, b)
                }
                EventKind::Decision(d) => {
                    let text = format!("{}{}", crate::agent::POLICY_LEAD, self.decision_line(d));
                    let b = match (d.decision.as_str(), d.confirm_id) {
                        ("continue", Some(id)) if open => vec![
                            (
                                copy::TASKS_APPROVE.text.to_string(),
                                ListHit::Confirm {
                                    confirm_id: id,
                                    approve: true,
                                },
                            ),
                            (
                                copy::TASKS_DENY.text.to_string(),
                                ListHit::Confirm {
                                    confirm_id: id,
                                    approve: false,
                                },
                            ),
                        ],
                        ("ask", _) => vec![
                            (
                                copy::TASKS_CONTINUE.text.to_string(),
                                ListHit::Continue(a.pane_id.clone()),
                            ),
                            (
                                copy::TASKS_OPEN.text.to_string(),
                                ListHit::Agent(a.pane_id.clone()),
                            ),
                        ],
                        ("stop", _) => vec![(
                            copy::TASKS_OPEN.text.to_string(),
                            ListHit::Agent(a.pane_id.clone()),
                        )],
                        _ => Vec::new(),
                    };
                    (text, if open { theme().fg } else { theme().dim }, b)
                }
            };
            rows.push((
                e.time.clone(),
                e.daemon_time,
                label,
                colour,
                buttons,
                e.key(&a.pane_id),
            ));
        }
        // The open question, as an event with the time it was asked: it
        // goes last, as the newest.
        if let Some(q) = question_of(a) {
            let (time, asked) = self.question_asked(a);
            let mut text = format!("{} \u{b7} {q}", copy::TASKS_ASKED.text);
            if let Some(t) = time {
                text.push_str(&format!(" \u{b7} {t}"));
            }
            // Drawn dim, its Asked row stays, in the secondary ink with no
            // buttons, and it is counted in the indicator (08:55 EST).
            if self.input_dim(asked, swiped) {
                dim_questions.push(question_key(&a.pane_id, &q));
                rows.push((
                    None,
                    true,
                    text,
                    theme().dim,
                    Vec::new(),
                    question_key(&a.pane_id, &q),
                ));
            } else {
                rows.push((
                    None,
                    true,
                    text,
                    theme().question,
                    vec![
                        (
                            copy::TASKS_YES.text.to_string(),
                            ListHit::Answer {
                                pane_id: a.pane_id.clone(),
                                yes: true,
                            },
                        ),
                        (
                            copy::TASKS_NO.text.to_string(),
                            ListHit::Answer {
                                pane_id: a.pane_id.clone(),
                                yes: false,
                            },
                        ),
                    ],
                    question_key(&a.pane_id, &q),
                ));
            }
        }
        let mut out = Vec::new();
        let mut hidden = 0;
        let px = DIM_PT * s;
        let (bw, bh, gap) = (BUTTON_W * s, BUTTON_H * s, BUTTON_GAP * s);
        for (time, daemon_time, text, colour, buttons, key) in rows {
            if self.hidden_events.contains(&key) {
                hidden += 1;
                continue;
            }
            let top = y;
            let mut ty = top + 4.0 * s;
            let mut texts = Vec::new();
            let lead = match &time {
                Some(t) => {
                    texts.push((
                        t.clone(),
                        [x, ty],
                        px,
                        if daemon_time {
                            theme().dim
                        } else {
                            theme().band
                        },
                    ));
                    40.0 * s
                }
                None => 0.0,
            };
            let cols = crate::agent::columns(inner.w - lead, px);
            for l in crate::agent::wrap_hard(&text, cols)
                .into_iter()
                .filter(|l| !l.is_empty())
            {
                texts.push((l, [x + lead, ty], px, colour));
                ty += line_h(px);
            }
            let mut fills = Vec::new();
            let mut hits = Vec::new();
            let mut end = ty;
            // The buttons after the text, wrapping to a new row when the
            // card is too narrow for the next.
            let (mut bx, mut by) = (x, ty + gap);
            for (label, hit) in buttons {
                if bx > x && bx + bw > x + inner.w {
                    bx = x;
                    by += bh + gap;
                }
                let r = Rect::new(bx, by, bw, bh);
                let dim = press_key(&hit).is_some_and(|k| self.pressed.contains(&k));
                fills.push((r, if dim { theme().bg } else { theme().band }, 8.0 * s));
                texts.push((
                    label,
                    [r.x + 12.0 * s, r.y + (bh - line_h(LINE_PT * s)) * 0.5],
                    LINE_PT * s,
                    if dim { theme().dim } else { theme().fg },
                ));
                hits.push((r, hit));
                bx += bw + gap;
                end = by + bh;
            }
            let end = end + 4.0 * s;
            out.push(Item {
                rect: Rect::new(inner.panel_x, top, inner.panel_w, end - top),
                texts,
                fills,
                hits,
                key: Some(Hide::Event(key)),
                ..Default::default()
            });
            y = end;
        }
        // The waiting inputs drawn as the indicator: one small line in the
        // waiting colour, "1 question from Claude", for this agent, with
        // no buttons; its tap opens the agent (the 2026-12-07 08:55 EST
        // amendment). One left out by a swipe counts as hidden.
        let mut keys: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let agent = flankr_companion::cross::shown_name(a);
        // A hidden question is counted once, by its Asked row.
        for (list, one, many, counted) in [
            (
                dim_questions,
                &copy::TASKS_INDICATOR_QUESTION,
                &copy::TASKS_INDICATOR_QUESTIONS,
                true,
            ),
            (
                dim_confirms,
                &copy::TASKS_INDICATOR_CONFIRMATION,
                &copy::TASKS_INDICATOR_CONFIRMATIONS,
                false,
            ),
        ] {
            let (gone, shown): (Vec<String>, Vec<String>) = list
                .into_iter()
                .partition(|k| self.hidden_events.contains(k));
            if !counted {
                hidden += gone.len();
            }
            if shown.is_empty() {
                continue;
            }
            let n = shown.len().to_string();
            let words = if shown.len() == 1 { one } else { many };
            lines.push(
                words
                    .fill(None, &[("n", n.as_str()), ("agent", agent.as_str())])
                    .trim()
                    .to_string(),
            );
            keys.extend(shown);
        }
        if !lines.is_empty() {
            let top = y;
            let mut ty = top + 4.0 * s;
            let mut texts = Vec::new();
            let cols = crate::agent::columns(inner.w, px);
            for line in &lines {
                for l in crate::agent::wrap_hard(line, cols)
                    .into_iter()
                    .filter(|l| !l.is_empty())
                {
                    texts.push((l, [x, ty], px, theme().accent));
                    ty += line_h(px);
                }
            }
            let end = ty + 4.0 * s;
            let rect = Rect::new(inner.panel_x, top, inner.panel_w, end - top);
            out.push(Item {
                rect,
                texts,
                taps: vec![(rect, ListHit::Agent(a.pane_id.clone()))],
                key: Some(Hide::Event(keys.join(KEYS_JOIN))),
                ..Default::default()
            });
        }
        (out, hidden)
    }

    /// The hit at `(x, y)` on the screen: in the card there, a button
    /// before its row's tap (plan 20261116_02, 2.1 item 3).
    pub fn hit_at(&self, x: f32, y: f32) -> Option<ListHit> {
        let (card, cy) = self.card_at(x, y)?;
        card.hit_at([x, cy])
    }

    /// The card at `(x, y)` on the screen, and `y` in its coordinates.
    fn card_at(&self, x: f32, y: f32) -> Option<(&Card, f32)> {
        if !self.viewport.contains([x, y]) {
            return None;
        }
        let cy = y - self.viewport.y + self.scroll.offset();
        let i = self.tops.partition_point(|&t| t <= cy).checked_sub(1)?;
        let card = self.cache.get(self.order.get(i)?)?;
        let local = cy - self.tops[i];
        (local < card.height).then_some((card, local))
    }

    /// A touch: a drag scrolls; a pull down from the top past
    /// `PULL_ARM` refreshes; a sideways swipe hides the row or task under
    /// it; a tap gives its hit (and folds a group, or shows the hidden,
    /// itself).
    pub fn touch(
        &mut self,
        id: u64,
        phase: TouchPhase,
        x: f32,
        y: f32,
        now: Duration,
    ) -> Option<ListHit> {
        let s = self.s;
        self.since_touch = Duration::ZERO;
        if phase == TouchPhase::Started {
            self.gesture = Some(Gesture {
                id,
                x0: x,
                y0: y,
                at_top: self.scroll.offset() <= 0.5,
                pulling: false,
            });
        }
        let scrolled = self.scroll.touch(id, phase, x, y, now, s);
        let Some(mut g) = self.gesture.filter(|g| g.id == id) else {
            return self.scrolled(scrolled, x, y);
        };
        let (dx, dy) = (x - g.x0, y - g.y0);
        match phase {
            TouchPhase::Moved => {
                if g.at_top && self.refreshing.is_none() && dy > 0.0 && dy > dx.abs() {
                    g.pulling = true;
                    self.pull = (dy * PULL_RESIST).min(PULL_MAX * s);
                    self.rebuild();
                } else if g.pulling {
                    self.pull = 0.0;
                    self.rebuild();
                }
                self.gesture = Some(g);
                None
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.gesture = None;
                let pulled = std::mem::take(&mut self.pull);
                if g.pulling {
                    let armed = phase == TouchPhase::Ended && pulled >= PULL_ARM * s;
                    if armed {
                        self.refreshing = Some(Duration::ZERO);
                    }
                    self.rebuild();
                    return armed.then_some(ListHit::Refresh);
                }
                if phase == TouchPhase::Ended && dx.abs() >= SWIPE * s && dx.abs() > 2.0 * dy.abs()
                {
                    if let Some(key) = self.key_at(g.x0, g.y0) {
                        self.hide(key);
                    }
                    return None;
                }
                self.scrolled(scrolled, x, y)
            }
            _ => self.scrolled(scrolled, x, y),
        }
    }

    fn scrolled(&mut self, touched: Touched, x: f32, y: f32) -> Option<ListHit> {
        match touched {
            Touched::Scrolled => {
                self.dirty = true;
                None
            }
            Touched::Tap => {
                let hit = self.hit_at(x, y)?;
                match &hit {
                    ListHit::Fold(key) => {
                        // A project's inactive tasks, a card's section, or
                        // a fold.
                        let set = if let Some(root) = key.strip_prefix("inactive:") {
                            (&mut self.disclosed, root.to_string())
                        } else if key.starts_with(SECTION) {
                            (&mut self.expanded, key.clone())
                        } else {
                            (&mut self.folded, key.clone())
                        };
                        if !set.0.remove(&set.1) {
                            set.0.insert(set.1);
                        }
                        // Only the card the tap is on is laid out again;
                        // the ones after it move.
                        self.cache.retain(|_, c| !c.has_tap(&hit));
                        self.rebuild();
                    }
                    ListHit::ShowHidden => {
                        self.hidden_events.clear();
                        self.relayout();
                    }
                    _ => {}
                }
                Some(hit)
            }
            Touched::Nothing => None,
        }
    }

    /// What a swipe starting at `(x, y)` on the screen hides.
    fn key_at(&self, x: f32, y: f32) -> Option<Hide> {
        let (card, cy) = self.card_at(x, y)?;
        card.items
            .iter()
            .filter(|i| i.key.is_some() && i.rect.contains([x, cy]))
            .min_by(|a, b| (a.rect.w * a.rect.h).total_cmp(&(b.rect.w * b.rect.h)))
            .and_then(|i| i.key.clone())
    }

    pub fn tick(&mut self, dt: Duration) -> bool {
        // The projects sorted again once no finger has been down for a
        // while, if their order moved.
        let was = self.since_touch;
        self.since_touch += dt;
        let mut cleared = false;
        if was < RESORT_AFTER && self.since_touch >= RESORT_AFTER {
            let projects = self.projects(&[]);
            let order: Vec<String> = projects.iter().map(|p| p.key().to_string()).collect();
            // Or if a score kept while the finger was down moved: it
            // sets which projects are listed (plan 20261207_01).
            let wall = self.wall();
            let moved = projects.iter().any(|p| {
                self.newest_kept.get(p.key()).copied().flatten() != self.project_score(p, wall)
            });
            if order != self.projects_order || moved {
                self.rebuild();
                cleared = true;
            }
        }
        // A refresh's line goes after `REFRESH_MAX` without an answer.
        if let Some(t) = self.refreshing.as_mut() {
            *t += dt;
            if *t >= REFRESH_MAX {
                self.refreshing = None;
                self.rebuild();
                cleared = true;
            }
        }
        let moved = self.scroll.tick(dt, self.s) || cleared;
        if moved {
            self.dirty = true;
        }
        moved
    }

    /// Draws the list, clipped to its viewport: the cards that meet it,
    /// each at its top less the scroll; its glyphs in the terminal face
    /// when it is given (2.1), else in the context's font.
    pub fn draw(&self, list: &mut DrawList, ctx: &DrawContext, term: Option<&Terminal>) {
        let s = self.s;
        let v = self.viewport;
        list.push_clip([v.x, v.y], [v.w, v.h]);
        for (card, top) in self.visible() {
            for item in &card.items {
                let r = item.rect;
                if r.y + top + r.h < v.y || r.y + top > v.y + v.h {
                    continue;
                }
                for (f, colour, radius) in &item.fills {
                    fill(list, Rect::new(f.x, f.y + top, f.w, f.h), *colour, *radius);
                }
                for (text, at, px, colour) in &item.texts {
                    let ty = at[1] + top;
                    if ty + line_h(*px) < v.y || ty > v.y + v.h {
                        continue;
                    }
                    ctx.draw_text(list, text, [at[0], ty], *px, *colour);
                }
                for g in &item.glyphs {
                    let ty = g.at[1] + top;
                    if ty + line_h(g.px) < v.y || ty > v.y + v.h {
                        continue;
                    }
                    let x = match g.after.and_then(|i| item.texts.get(i)) {
                        Some((text, at, px, _)) => {
                            at[0] + ctx.text_advance(text, *px) + MARK_GAP * s
                        }
                        None => g.at[0],
                    };
                    let text = if g.spin {
                        crate::drawer::spinner::glyph_at(self.clock).to_string()
                    } else {
                        g.text.clone()
                    };
                    let row = Row {
                        text,
                        x: 0.0,
                        y: 0.0,
                        px: g.px,
                        color: g.colour,
                        mono: true,
                    };
                    // The face's line sits as the text's does.
                    let dy = (line_h(g.px) - term_h(g.px)) * 0.5;
                    let dy = if term.is_some() { dy } else { 0.0 };
                    draw_row(list, ctx, term, &row, [x, ty + dy]);
                }
                for (at, open, colour) in &item.chevrons {
                    let c = [at[0], at[1] + top];
                    if c[1] < v.y || c[1] > v.y + v.h {
                        continue;
                    }
                    draw_chevron(list, c, *open, s, *colour);
                }
            }
        }
        list.push_clip_end();
    }

    /// The texts laid out, top to bottom (tests).
    pub fn texts(&self) -> Vec<String> {
        self.ribbon()
            .flat_map(|(c, _)| c.items.iter())
            .flat_map(|i| i.texts.iter().map(|t| t.0.clone()))
            .collect()
    }

    /// The glyphs laid out, top to bottom (tests).
    pub fn glyphs(&self) -> Vec<String> {
        self.ribbon()
            .flat_map(|(c, _)| c.items.iter())
            .flat_map(|i| {
                i.glyphs.iter().map(|g| {
                    if g.spin {
                        crate::drawer::spinner::glyph_at(self.clock).to_string()
                    } else {
                        g.text.trim().to_string()
                    }
                })
            })
            .collect()
    }

    /// The chevrons laid out, top to bottom: open (down) or not (tests).
    pub fn chevrons(&self) -> Vec<bool> {
        self.ribbon()
            .flat_map(|(c, _)| c.items.iter())
            .flat_map(|i| i.chevrons.iter().map(|c| c.1))
            .collect()
    }

    /// The controls that take taps, on the screen: of each card that
    /// meets the viewport, its buttons, then its rows' taps, each only
    /// where it meets the viewport (plan 20261116_02, 2.1 item 3).
    pub fn hits(&self) -> Vec<(Rect, ListHit)> {
        let v = self.viewport;
        let mut out = Vec::new();
        for (card, top) in self.visible() {
            let on_screen = |(r, h): &(Rect, ListHit)| {
                let r = Rect::new(r.x, r.y + top, r.w, r.h);
                meets(r, v).then(|| (r, h.clone()))
            };
            out.extend(
                card.items
                    .iter()
                    .flat_map(|i| &i.hits)
                    .filter_map(on_screen),
            );
            out.extend(
                card.items
                    .iter()
                    .flat_map(|i| &i.taps)
                    .filter_map(on_screen),
            );
        }
        out
    }

    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }
}

/// An event row before it is placed: its time, whether the daemon gave
/// it, its text and colour, and its buttons.
/// And the identity a swipe hides it by.
type RowSpec = (
    Option<String>,
    bool,
    String,
    [f32; 4],
    Vec<(String, ListHit)>,
    String,
);

/// Joins the keys of the waiting inputs one indicator line counts, in
/// its [`Hide::Event`].
const KEYS_JOIN: &str = "\u{1f}";

/// A project's cards as placed (plan 20261116_02, 2.4): whether it has a
/// heading (its own, or *Not on a plan*'s), and each card's key and
/// place.
type Placed = (bool, Vec<(String, CardPlace)>);

/// Sorts the inactive projects' places in `order` (indices into
/// `projects`) by `newest` activity, newest first; those with none last,
/// by name (the 23:21 EST amendment, item 3). The active projects and
/// *Not on a plan* keep their places.
fn order_inactive(
    order: &mut [usize],
    projects: &[ProjectGroup],
    active: &[bool],
    newest: &[Option<f64>],
) {
    let inactive = |i: usize| projects[i].project.is_some() && !active[i];
    let at: Vec<usize> = (0..order.len()).filter(|&n| inactive(order[n])).collect();
    let mut sorted: Vec<usize> = at.iter().map(|&n| order[n]).collect();
    let name = |i: usize| {
        projects[i]
            .project
            .as_ref()
            .map(|p| (p.name.clone(), p.root.clone()))
    };
    sorted.sort_by(|&a, &b| match (newest[a], newest[b]) {
        (Some(x), Some(y)) => y.total_cmp(&x).then_with(|| name(a).cmp(&name(b))),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => name(a).cmp(&name(b)),
    });
    for (n, i) in at.into_iter().zip(sorted) {
        order[n] = i;
    }
}

/// A question row's identity: its pane and its text.
fn question_key(pane: &str, question: &str) -> String {
    format!("question/{pane}/{question}")
}

/// A task's state, for its swipe (the 2026-11-13 01:07 EST amendment,
/// item 3): armed, autocontinue, status and current step; whether any of
/// its agents asks is in its event rows.
fn task_state(p: &PolicyPlanGroup, _g: &PlanGroup) -> String {
    format!(
        "{}|{}|{}|{:?}",
        p.armed,
        p.autocontinue,
        p.status.as_deref().unwrap_or(""),
        p.current_step
    )
}

fn press_key(hit: &ListHit) -> Option<String> {
    match hit {
        ListHit::Confirm { confirm_id, .. } => Some(format!("confirm/{confirm_id}")),
        ListHit::Answer { pane_id, .. } => Some(format!("answer/{pane_id}")),
        ListHit::Continue(pane) => Some(format!("continue/{pane}")),
        _ => None,
    }
}

/// The pane's open question, from its session.
fn question_of(a: &AgentInfo) -> Option<String> {
    if let Some(Turn::Asking { question }) = &a.turn {
        return Some(question.clone());
    }
    a.session
        .as_ref()
        .and_then(|s| s.pending_question.as_ref())
        .map(|q| q.text.clone())
}

/// The turn word as the card shows it.
fn turn_word(a: &AgentInfo) -> String {
    match &a.turn {
        Some(Turn::Asking { .. }) => copy::TASKS_ASKING.text.to_string(),
        Some(Turn::Stopped { .. }) => "Stopped".to_string(),
        Some(Turn::Working { line }) if !line.trim().is_empty() => {
            line.lines().next().unwrap_or("").trim().to_string()
        }
        Some(Turn::Working { .. }) => "Working".to_string(),
        None => a.status.clone(),
    }
}

/// A plan row's dim line (the 2026-11-13 01:52 EST amendment, items 2,
/// 3 and 6): its stage (*step N of M* while an agent builds it, *In
/// implementation · idle* with none, else its status), its agents as
/// short labels, the policy's last word (or *not armed* for a task not
/// armed), and *N open questions*.
pub fn header_line(
    p: &PolicyPlanGroup,
    g: &PlanGroup,
    shown: impl Fn(&PolicyDecision) -> bool,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    let status = p.status.clone().unwrap_or_default();
    let building = !g.agents.is_empty();
    let implementing = status.starts_with("In implementation");
    match (building, implementing, p.current_step, p.steps_total) {
        (true, true, Some(n), Some(t)) => parts.push(format!("step {n} of {t}")),
        (false, true, _, _) => {
            parts.push(status.clone());
            parts.push(copy::TASKS_IDLE.text.to_string());
        }
        _ if !status.is_empty() => parts.push(status.clone()),
        _ => {}
    }
    for (a, link) in &g.agents {
        parts.push(agent_label(a, link.as_ref()));
    }
    if p.task && !p.armed {
        parts.push(copy::TASKS_NOT_ARMED.text.to_string());
    } else {
        let newest = g
            .agents
            .iter()
            .filter_map(|(_, l)| l.as_ref()?.last_decision.as_ref())
            .max_by(|a, b| a.at.cmp(&b.at));
        // Only while it can cause an action, or a stop (plan 20261116_02,
        // 2.2).
        if let Some(d) = newest.filter(|d| shown(d)) {
            let mut w = format!("policy: {}", d.decision);
            if let Some(t) = clock(&d.at) {
                w.push_str(&format!(" {t}"));
            }
            parts.push(w);
        }
    }
    match p.open_questions.unwrap_or(0) {
        0 => {}
        1 => parts.push(copy::TASKS_OPEN_QUESTION.text.to_string()),
        n => parts.push(
            copy::TASKS_OPEN_QUESTIONS
                .fill(None, &[("n", &n.to_string())])
                .trim()
                .to_string(),
        ),
    }
    parts.join(" \u{b7} ")
}

/// The name an agent's worktree is shown by: its folder's name, which
/// tells worktrees apart where herdr labels each with the repository's
/// name; else its branch, else herdr's label.
fn worktree_name(path: &str, branch: Option<&String>, label: Option<&String>) -> Option<String> {
    let folder = path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
    (!folder.is_empty())
        .then(|| folder.to_string())
        .or_else(|| branch.cloned())
        .or_else(|| label.cloned())
}

/// The worktree `a` is on, by [`worktree_name`]: the policy link's, else
/// the agent's own.
fn worktree_shown(a: &AgentInfo, link: Option<&PolicyAgentLink>) -> Option<String> {
    link.and_then(|l| l.worktree.as_ref())
        .and_then(|wt| worktree_name(&wt.path, wt.branch.as_ref(), wt.label.as_ref()))
        .or_else(|| {
            a.worktree
                .as_ref()
                .and_then(|wt| worktree_name(&wt.path, wt.branch.as_ref(), wt.label.as_ref()))
        })
}

/// An agent as a plan row names it: its kind and its worktree's label
/// or branch, "claude · w7".
fn agent_label(a: &AgentInfo, link: Option<&PolicyAgentLink>) -> String {
    let tree = worktree_shown(a, link);
    let kind = a.agent.to_lowercase();
    match tree {
        Some(t) => format!("{kind} \u{b7} {t}"),
        None => kind,
    }
}

/// Whether `a` is still producing (2.2): the daemon's `working`; from an
/// older daemon, which sends no `last_activity`, herdr's `working`.
pub fn agent_works(a: &AgentInfo) -> bool {
    a.working || (a.last_activity.is_none() && a.status == "working")
}

/// Whether `a` is working, or produced within [`INACTIVE_AFTER`] of
/// `wall` (2.3 item 2).
fn recent(a: &AgentInfo, wall: f64) -> bool {
    agent_works(a) || age_secs(a, wall).is_some_and(|t| t <= INACTIVE_AFTER.as_secs_f64())
}

/// Seconds since `a` last produced, at `wall`: from its `last_activity`,
/// else (an older daemon) its `idle_ms`; `None` when neither is known.
fn age_secs(a: &AgentInfo, wall: f64) -> Option<f64> {
    flankr_companion::policy::last_activity_secs(a)
        .map(|t| (wall - t).max(0.0))
        .or_else(|| a.idle_ms.map(|ms| ms as f64 / 1000.0))
}

/// Whether subagent `c` is listed at all: running, or, from a daemon that
/// says when it last produced, finished (an older one's finished stay
/// out, as before).
fn shown_child(c: &ChildInfo) -> bool {
    !c.finished || child_works(c) || c.last_activity.is_some()
}

/// Whether subagent `c`'s line is active at `wall` (2.3 item 2): working,
/// or written within [`INACTIVE_AFTER`]; from an older daemon, not
/// finished.
fn child_active(c: &ChildInfo, wall: f64) -> bool {
    child_works(c)
        || match c
            .last_activity
            .as_deref()
            .and_then(flankr_companion::cross::rfc3339_secs)
        {
            Some(t) => wall - t <= INACTIVE_AFTER.as_secs_f64(),
            None => !c.finished,
        }
}

/// A subagent's elapsed time (plan 20261206_03, 3.3 item 4): `Ns`, `Nm`
/// or `Nh Mm`.
fn elapsed_text(secs: u64) -> String {
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => format!("{}h {}m", secs / 3600, secs % 3600 / 60),
    }
}

/// Whether subagent `c` is still producing (2.2 item 3): the daemon's
/// `working`; from an older daemon, not finished.
pub fn child_works(c: &ChildInfo) -> bool {
    c.working || (c.last_activity.is_none() && !c.finished)
}

/// The marks after a plan's title (2.1 item 1): ↻ while its task's
/// autocontinue is on, ◎ while an agent's goal names it.
fn plan_marks(p: &PolicyPlanGroup, g: &PlanGroup) -> Vec<Kind> {
    let mut marks = Vec::new();
    if p.task && p.autocontinue {
        marks.push(Kind::Autocontinue);
    }
    if g.agents
        .iter()
        .any(|(_, l)| l.as_ref().is_some_and(|l| l.linked_by == "goal"))
    {
        marks.push(Kind::Goal);
    }
    marks
}

fn header_colour(p: &PolicyPlanGroup) -> [f32; 4] {
    if p.task && !p.armed {
        theme().accent
    } else {
        theme().dim
    }
}

/// `text` cut with an ellipsis to fit `w` at `px` (an estimate of the
/// face's advance, as the agent view's columns).
fn ellipsis(text: &str, w: f32, px: f32) -> String {
    let cols = crate::agent::columns(w.max(px), px).max(4);
    if text.chars().count() <= cols {
        return text.to_string();
    }
    let kept: String = text.chars().take(cols - 1).collect();
    format!("{}\u{2026}", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn agent(pane: &str, extra: serde_json::Value) -> AgentInfo {
        let mut v = json!({"pane_id": pane, "agent": "claude", "status": "idle", "focused": false, "name": format!("Claude {pane}")});
        for (k, x) in extra.as_object().unwrap() {
            v[k] = x.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    fn overview() -> PolicyOverview {
        serde_json::from_value(json!({
            "plans": [
                {"path": "docs/design/20261112_02_A_PLAN.md", "title": "Plan policy agent",
                 "project": {"root": "/r/flankr", "name": "flankr"},
                 "status": "In implementation", "armed": true, "task": true, "autocontinue": true,
                 "steps_total": 9, "current_step": 3, "updated_at": "2026-11-14T19:00:00Z",
                 "agents": [{"pane_id": "p1", "linked_by": "pinned",
                             "worktree": {"path": "/r/w", "branch": "plan/20261112_02"},
                             "last_decision": {"pane_id": "p1", "decision": "continue", "step": 4,
                                               "reason": "Done.", "confirm_id": 7,
                                               "summary_serial": 9, "at": "2026-11-12T21:30:00-05:00"}}]},
                {"path": "docs/design/20261112_03_B_PLAN.md", "title": "Active plans",
                 "project": {"root": "/r/flankr", "name": "flankr"}, "open_questions": 3,
                 "status": "Draft", "armed": false, "task": false, "steps_total": 5,
                 "updated_at": "2026-11-14T19:00:00Z",
                 "agents": [{"pane_id": "p2", "linked_by": "gemini"}]}
            ],
            "unlinked": ["p3"], "paused": false
        }))
        .unwrap()
    }

    /// Every card starts where the one above it ends, and inside a card
    /// every block where the one above it ends, its text and controls in
    /// its own span; no two controls on the screen meet, and a tap at each
    /// gives it; an agent's question and its buttons come right under the
    /// block above them (the owner's report of 2026-12-06 20:23 EST; plan
    /// 20261116_02, 2.1).
    #[test]
    fn rows_are_stacked_without_overlap() {
        let l = list();
        assert!(l.order.len() > 3);
        check_layout(&l);
        let l = crowded();
        check_layout(&l);
        // The asking agent's question sits right under the block above it,
        // in its plan's card.
        let (card, _) = card_with(&l, "Shall I go on?");
        let blocks = blocks(card);
        let q = blocks
            .iter()
            .position(|i| i.texts.iter().any(|t| t.0.contains("Shall I go on?")))
            .unwrap();
        let above = blocks[q - 1].rect;
        assert!((blocks[q].rect.y - (above.y + above.h)).abs() < 0.01);
    }

    /// The card with a text containing `needle`, and its top.
    fn card_with<'a>(l: &'a PlanList, needle: &str) -> (&'a Card, f32) {
        l.ribbon()
            .find(|(c, _)| {
                c.items
                    .iter()
                    .any(|i| i.texts.iter().any(|t| t.0.contains(needle)))
            })
            .unwrap_or_else(|| panic!("no card with {needle}"))
    }

    /// A card's blocks: what has text or controls (its panel aside).
    fn blocks(card: &Card) -> Vec<&Item> {
        card.items
            .iter()
            .filter(|i| !i.texts.is_empty() || !i.hits.is_empty() || !i.taps.is_empty())
            .collect()
    }

    /// The ribbon's invariants (plan 20261116_02, 2.1): each top the sum
    /// of the heights above it; in each card, blocks in order, none past
    /// the card's end, each text line and control inside its block; on the
    /// screen, controls only where they meet the viewport, no two meeting,
    /// and a tap at each giving it.
    fn check_layout(l: &PlanList) {
        let mut y = 0.0;
        for (card, top) in l.ribbon() {
            assert!((top - y).abs() < 0.01, "top {top}, the heights above {y}");
            y += card.height;
            let mut end = 0.0f32;
            for item in blocks(card) {
                let r = item.rect;
                assert!(r.y >= end - 0.01, "{:?} starts above {end}", item.texts);
                assert!(
                    r.y + r.h <= card.height + 0.01,
                    "{:?} past its card",
                    item.texts
                );
                end = r.y + r.h;
                for (t, at, px, _) in &item.texts {
                    assert!(
                        at[1] >= r.y - 0.5 && at[1] + line_h(*px) <= r.y + r.h + 0.5,
                        "{t:?} at {} out of its block {r:?}",
                        at[1]
                    );
                }
                for (c, h) in item.hits.iter().chain(&item.taps) {
                    assert!(
                        c.y >= r.y - 0.01 && c.y + c.h <= r.y + r.h + 0.01,
                        "{h:?} out of its block"
                    );
                }
            }
        }
        assert!((y - l.height).abs() < 0.01);
        let v = l.viewport;
        let hits = l.hits();
        for (i, (a, ha)) in hits.iter().enumerate() {
            assert!(meets(*a, v), "{ha:?} off the viewport");
            for (b, hb) in &hits[i + 1..] {
                assert!(!meets(*a, *b), "{ha:?} {a:?} meets {hb:?} {b:?}");
            }
            let (top, bottom) = (a.y.max(v.y), (a.y + a.h).min(v.y + v.h));
            let c = [a.x + a.w * 0.5, (top + bottom) * 0.5];
            assert_eq!(l.hit_at(c[0], c[1]).as_ref(), Some(ha), "at {c:?}");
        }
    }

    /// A plan title that wraps.
    const LONG_TITLE: &str = "Active tasks cards, project history and non-overlapping input \
        layout, with every section of every card wrapped to the width it has and nothing cut \
        short at the right edge";
    /// A command that wraps.
    const LONG_COMMAND: &str = "please run the whole test suite again with the desktop \
        features and then report back every failure you see, each with its file and line";

    /// `list` with a long title, a long confirmation on p1, two
    /// confirmations next to p2's question, and an old subagent of p1's in
    /// its plan's section.
    fn crowded() -> PlanList {
        let mut l = list();
        let mut o = overview();
        o.plans[0].title = Some(LONG_TITLE.into());
        l.set_overview(Some(o), Grouping::ByPlan);
        let mut agents = l.agents.clone();
        agents[0].children.push(
            serde_json::from_value(json!({"id": "a3", "short": "old helper",
                "description": "z", "finished": true, "last_activity": "2026-11-14T19:00:00Z"}))
            .unwrap(),
        );
        l.set_agents(&agents);
        l.confirm_opened("p1", 30, LONG_COMMAND, "paired:phone", None);
        l.confirm_opened("p2", 40, "continue", "plugin:policy", None);
        l.confirm_opened("p2", 41, "git push", "paired:phone", None);
        l
    }

    /// A tap at `c` on the screen.
    fn tap(l: &mut PlanList, c: [f32; 2]) -> Option<ListHit> {
        l.touch(31, TouchPhase::Started, c[0], c[1], Duration::ZERO);
        l.touch(31, TouchPhase::Ended, c[0], c[1], Duration::from_millis(40))
    }

    /// Plan 20261116_02, 2.1 item 2 and 2.2 item 3: a long title and a long
    /// request wrap inside their card, whole, and the request's buttons
    /// come under its last line.
    #[test]
    fn long_titles_and_requests_wrap_inside_their_cards() {
        let l = crowded();
        check_layout(&l);
        let (card, _) = card_with(&l, "Active tasks cards");
        let header = blocks(card)[0];
        let px = TITLE_PT * l.s;
        let title: Vec<&str> = header
            .texts
            .iter()
            .filter(|t| t.2 == px && t.3 == theme().fg && t.0.len() > 2)
            .map(|t| t.0.as_str())
            .collect();
        assert!(title.len() > 2, "{title:?}");
        assert_eq!(title.join(" "), LONG_TITLE, "whole, not cut");
        assert!(
            !l.texts().iter().any(|t| t.contains('\u{2026}')),
            "no ellipsis"
        );
        // ↻ follows the title's last line.
        let mark = header.glyphs.iter().find(|g| g.after.is_some()).unwrap();
        let last = &header.texts[mark.after.unwrap()];
        assert_eq!(last.0, *title.last().unwrap());
        assert_eq!(mark.at[1], last.1[1]);
        // The long request: several lines, then Approve and Deny under them.
        let section = card
            .items
            .iter()
            .find(|i| i.texts.iter().any(|t| t.0.contains("please run")))
            .unwrap();
        let lines: Vec<&(String, [f32; 2], f32, [f32; 4])> = section
            .texts
            .iter()
            .filter(|t| t.2 == DIM_PT * l.s)
            .collect();
        assert!(lines.len() > 1, "{lines:?}");
        let text_end = lines
            .iter()
            .map(|t| t.1[1] + line_h(t.2))
            .fold(0.0, f32::max);
        assert_eq!(section.hits.len(), 2);
        for (r, _) in &section.hits {
            assert!(r.y >= text_end, "the buttons under the text");
        }
        assert!(!meets(section.hits[0].0, section.hits[1].0));
    }

    /// 2.2 item 3: two requests and a question next to each other are
    /// three sections, one after another, each owning its text and
    /// buttons; each button gives its own answer.
    #[test]
    fn adjacent_requests_are_separate_sections() {
        let mut l = crowded();
        let (card, _) = card_with(&l, "Shall I go on?");
        let sections: Vec<&Item> = card
            .items
            .iter()
            .filter(|i| matches!(i.key, Some(Hide::Event(_))))
            .collect();
        assert_eq!(sections.len(), 3, "two confirmations and the question");
        for pair in sections.windows(2) {
            let (a, b) = (pair[0].rect, pair[1].rect);
            assert!((b.y - (a.y + a.h)).abs() < 0.01, "one after another");
            assert!(!meets(a, b));
        }
        let wanted = [
            ListHit::Confirm {
                confirm_id: 40,
                approve: true,
            },
            ListHit::Confirm {
                confirm_id: 41,
                approve: false,
            },
            ListHit::Answer {
                pane_id: "p2".into(),
                yes: true,
            },
            ListHit::Answer {
                pane_id: "p2".into(),
                yes: false,
            },
        ];
        for hit in wanted {
            let r = rect_of(&l, &hit);
            assert_eq!(tap(&mut l, r.center()), Some(hit));
        }
        check_layout(&l);
    }

    /// 2.1 item 4: opening a card's section lays out that card alone; every
    /// card after it moves down by what it grew, with its controls; closing
    /// it puts everything back.
    #[test]
    fn a_section_opens_and_the_cards_after_it_move_with_their_hits() {
        let mut l = crowded();
        let path = "docs/design/20261112_02_A_PLAN.md";
        // A spec card's finished subagents (plan 20261206_03, 3.3 item 3).
        let key = format!("{SUBAGENTS_FINISHED}{path}");
        let helper = |l: &PlanList| l.texts().iter().any(|t| t.starts_with("old helper"));
        let before = l.hits();
        let tops = l.tops.clone();
        let at = l
            .order
            .iter()
            .position(|k| k.starts_with(&format!("plan:{path}:")))
            .unwrap();
        assert!(!helper(&l), "closed");
        assert!(l.texts().contains(&"2 finished".to_string()));
        let fold = rect_of(&l, &ListHit::Fold(key.clone()));
        let laid = l.layouts;
        assert_eq!(tap(&mut l, fold.center()), Some(ListHit::Fold(key.clone())));
        assert_eq!(l.layouts - laid, 1, "only its card is laid out again");
        assert!(helper(&l), "open");
        check_layout(&l);
        let grew = l.tops[at + 1] - tops[at + 1];
        assert!(grew > 0.0);
        for (i, (&old, &new)) in tops.iter().zip(&l.tops).enumerate() {
            let moved = if i > at { grew } else { 0.0 };
            assert!((new - old - moved).abs() < 0.01, "card {i}");
        }
        // The controls after the section, in its card and in every card
        // after it, moved with it; those above did not.
        let section_end = fold.y + fold.h;
        // The finished rows' own taps aside, which came with them.
        let after: Vec<(Rect, ListHit)> = l
            .hits()
            .into_iter()
            .filter(|(_, h)| before.iter().any(|(_, b)| b == h))
            .collect();
        assert_eq!(l.hits().len(), before.len() + 2, "two finished rows");
        assert_eq!(after.len(), before.len());
        for ((r, h), (now, x)) in before.iter().zip(&after) {
            assert_eq!(h, x);
            let dy = if r.y >= section_end { grew } else { 0.0 };
            assert!((now.y - r.y - dy).abs() < 0.01, "{h:?}");
        }
        // Closed again: as it was.
        let fold = rect_of(&l, &ListHit::Fold(key.clone()));
        tap(&mut l, fold.center());
        assert_eq!(l.hits(), before);
        assert_eq!(l.tops, tops);
    }

    /// 2.1 item 4 and its Done when: scrolled to the end, the last card
    /// ends inside the viewport, above what is under it; scrolling lays
    /// nothing out; only controls that meet the viewport take taps, and a
    /// tap at each still gives it.
    #[test]
    fn scrolled_to_the_end_the_last_card_is_inside_the_viewport() {
        let mut l = crowded();
        let v = Rect::new(0.0, 100.0, 1080.0, 700.0);
        l.set_viewport(v, 2.0);
        assert!(l.height > v.h * 1.5, "{}", l.height);
        check_layout(&l);
        let laid = l.layouts;
        for id in 0..6 {
            drag(
                &mut l,
                40 + id,
                [500.0, v.y + v.h - 20.0],
                [500.0, v.y + 20.0],
            );
            l.tick(Duration::from_secs(5));
        }
        assert_eq!(l.layouts, laid, "scrolling lays nothing out");
        assert!(
            (l.scroll.offset() - l.scroll.max()).abs() < 0.5,
            "at the end"
        );
        let (last, top) = l.visible().last().unwrap();
        let end = l.viewport.y - l.scroll.offset() + l.tops.last().unwrap();
        assert!((top - end).abs() < 0.01, "the ribbon's last card");
        let bottom = top + last.height;
        assert!(bottom <= v.y + v.h + 0.5, "{bottom} in {v:?}");
        assert!(top >= v.y, "the last card whole on the screen");
        check_layout(&l);
        // Nothing above the viewport takes a tap.
        assert_eq!(l.hit_at(500.0, v.y - 1.0), None);
        assert_eq!(l.hit_at(500.0, v.y + v.h + 1.0), None);
        let mut dl = DrawList::new();
        l.draw(&mut dl, &DrawContext::default(), None);
        assert!(!dl.instances.is_empty());
    }

    /// A new height keeps every card as laid out; a new width lays every
    /// one out again, the long title on more lines, and the controls stay
    /// apart and each where it is.
    #[test]
    fn a_viewport_change_keeps_hits_stable() {
        let mut l = crowded();
        let lines = |l: &PlanList| {
            let (card, _) = card_with(l, "Active tasks");
            blocks(card)[0]
                .texts
                .iter()
                .filter(|t| t.2 == TITLE_PT * l.s && t.0.len() > 2)
                .count()
        };
        let wide = lines(&l);
        let laid = l.layouts;
        l.set_viewport(Rect::new(0.0, 100.0, 1080.0, 1200.0), 2.0);
        assert_eq!(l.layouts, laid, "a new height lays nothing out");
        check_layout(&l);
        l.set_viewport(Rect::new(0.0, 100.0, 700.0, 1200.0), 2.0);
        assert_eq!(l.layouts - laid, l.cache.len(), "every card again");
        assert!(lines(&l) > wide);
        check_layout(&l);
        let r = rect_of(
            &l,
            &ListHit::Confirm {
                confirm_id: 41,
                approve: true,
            },
        );
        assert_eq!(
            tap(&mut l, r.center()),
            Some(ListHit::Confirm {
                confirm_id: 41,
                approve: true
            })
        );
    }

    fn list() -> PlanList {
        let mut l = PlanList::new();
        l.set_viewport(Rect::new(0.0, 100.0, 1080.0, 1600.0), 2.0);
        l.set_agents(&[
            agent(
                "p1",
                json!({"subagents_running": 1, "focused": true, "idle_ms": 1000,
                "children": [
                    {"id": "a1", "short": "overview screen", "description": "x",
                     "last_activity": "2026-11-14T20:00:00Z"},
                    {"id": "a2", "short": "done one", "description": "y", "finished": true}
                ]}),
            ),
            agent(
                "p2",
                json!({"turn": {"state": "asking", "question": "Shall I go on?"}}),
            ),
            agent("p3", json!({"idle_ms": 5000})),
            agent("p4", json!({"agent": "shell"})),
        ]);
        l.set_overview(Some(overview()), Grouping::ByPlan);
        // A minute after the fixtures' last_activity.
        l.set_wall(wall("2026-11-14T20:01:00Z"));
        l
    }

    fn wall(ts: &str) -> f64 {
        flankr_companion::cross::rfc3339_secs(ts).unwrap()
    }

    /// Opens every **N inactive** section by a tap on it.
    fn open_inactive(l: &mut PlanList) {
        while let Some(r) = l
            .hits()
            .into_iter()
            .find(|(_, h)| {
                matches!(h, ListHit::Fold(k) if k
                    .strip_prefix("inactive:")
                    .is_some_and(|root| !l.disclosed.contains(root)))
            })
            .map(|(r, _)| r)
        {
            let c = r.center();
            l.touch(77, TouchPhase::Started, c[0], c[1], Duration::ZERO);
            l.touch(77, TouchPhase::Ended, c[0], c[1], Duration::from_millis(40));
        }
    }

    /// Whether project `root`'s heading (`""` for Not on a plan) is
    /// listed.
    fn project_listed(l: &PlanList, root: &str) -> bool {
        let key = if root.is_empty() {
            "rest".to_string()
        } else {
            format!("project:{root}")
        };
        l.order.contains(&key)
    }

    #[test]
    fn headers_say_the_plan_at_a_glance() {
        // The 2026-11-13 01:52 EST amendment: projects, then each plan's
        // row in its stage, its subagents, and no agent row.
        let l = list();
        let t = l.texts();
        assert_eq!(t[0], "flankr", "{t:?}");
        // The arrow's chevron pointing right, with no fold before it
        // (plan 20261207_01, the 01:57 EST amendment, item 1), then a spec
        // card's **1 finished**, closed (plan 20261206_03, 3.3 item 3).
        assert_eq!(l.chevrons(), [false, false], "{:?}", l.chevrons());
        let a = t.iter().position(|x| x == "Plan policy agent").unwrap();
        let b = t.iter().position(|x| x == "Active plans").unwrap();
        assert!(
            a < b,
            "the plan an agent moved in most recently first: {t:?}"
        );
        // The policy's continue waits on no confirmation the app knows:
        // no line (plan 20261116_02, 2.2 item 1).
        assert!(
            t.contains(&"step 3 of 9 \u{b7} claude \u{b7} w".to_string()),
            "{t:?}"
        );
        assert!(
            t.contains(&"Draft \u{b7} claude \u{b7} 3 open questions".to_string()),
            "{t:?}"
        );
        assert!(t.contains(&"overview screen \u{b7} x".to_string()), "{t:?}");
        assert!(!t.iter().any(|x| x.contains("done one")), "finished");
        assert!(
            !t.iter().any(|x| x.starts_with("Claude p1")),
            "no agent row under a plan: {t:?}"
        );
        assert!(t.contains(&"Not on a plan".to_string()));
        assert!(t.contains(&"Claude p3".to_string()));
        assert!(!t.iter().any(|x| x.contains("p4")), "no shell");
        // The plan's row opens its agent's view.
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::Agent("p1".into()))
        );
        // The task's glyph, autocontinue on: a tap turns it off.
        assert!(l.hits().iter().any(|(_, h)| *h
            == ListHit::Autocontinue {
                path: "docs/design/20261112_02_A_PLAN.md".into(),
                on: false
            }));
        // No glyph on a plan that is no task.
        assert!(!l.hits().iter().any(
            |(_, h)| matches!(h, ListHit::Autocontinue { path, .. } if path.contains("_03_"))
        ));
        // The question's mark and its Yes, under the plan's row.
        assert!(l.hits().iter().any(|(_, h)| *h
            == ListHit::Answer {
                pane_id: "p2".into(),
                yes: true
            }));
        // Its confirmation open, the continue can cause an action: its line.
        let mut l = l;
        l.confirm_opened("p1", 7, "continue", "plugin:policy", None);
        assert!(
            l.texts().contains(
                &"step 3 of 9 \u{b7} claude \u{b7} w \u{b7} policy: continue 21:30".to_string()
            ),
            "{:?}",
            l.texts()
        );
    }

    /// Plan 20261116_02, 2.4 item 4: a plan with no session and no task
    /// is a compact card, its header alone, shown with no disclosure.
    #[test]
    fn idle_and_drafts_without_agents_are_one_row() {
        let mut o = overview();
        o.plans[1].agents.clear();
        o.plans[0].agents.clear();
        o.plans[0].task = false;
        o.plans[0].current_step = None;
        let mut l = list();
        l.set_overview(Some(o), Grouping::ByPlan);
        let t = l.texts();
        assert!(
            t.contains(&"In implementation \u{b7} idle".to_string()),
            "{t:?}"
        );
        assert!(
            t.contains(&"Draft \u{b7} 3 open questions".to_string()),
            "{t:?}"
        );
        assert!(!t.iter().any(|x| x.ends_with("inactive")), "{t:?}");
        assert!(!l.glyphs().contains(&"\u{2442}".to_string()), "no children");
        // A row with no agent folds.
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::Fold("docs/design/20261112_02_A_PLAN.md".into()))
        );
        check_layout(&l);
    }

    #[test]
    fn projects_are_sorted_again_only_after_two_seconds_without_a_touch() {
        let mut o = overview();
        o.plans[1].project = Some(flankr_companion::policy::PolicyProject {
            root: "/r/other".into(),
            name: "other".into(),
        });
        let mut l = list();
        l.set_overview(Some(o), Grouping::ByPlan);
        let first = |l: &PlanList| l.texts()[0].clone();
        assert_eq!(first(&l), "flankr", "p1 moved most recently");
        // A finger down; then p2 moves more recently.
        l.touch(9, TouchPhase::Started, 5.0, 2000.0, Duration::ZERO);
        l.touch(9, TouchPhase::Cancelled, 5.0, 2000.0, Duration::ZERO);
        let mut agents = l.agents.clone();
        agents[1].idle_ms = Some(10);
        l.set_agents(&agents);
        assert_eq!(first(&l), "flankr", "kept under the finger");
        l.tick(RESORT_AFTER);
        assert_eq!(first(&l), "other");
    }

    /// A plan's row opens its agent; a tap on a project's name does
    /// nothing, its fold gone (plan 20261207_01, the 01:57 EST amendment,
    /// item 1).
    #[test]
    fn taps_open_the_agent_and_not_the_projects_name() {
        let mut l = list();
        let row = l
            .hits()
            .into_iter()
            .find(|(_, h)| *h == ListHit::Agent("p1".into()))
            .unwrap()
            .0;
        let c = [row.x + 20.0, row.y + 10.0];
        assert_eq!(
            l.touch(1, TouchPhase::Started, c[0], c[1], Duration::ZERO),
            None
        );
        assert_eq!(
            l.touch(1, TouchPhase::Ended, c[0], c[1], Duration::from_millis(50)),
            Some(ListHit::Agent("p1".into()))
        );
        // A tap on the heading's name: nothing, and nothing folds.
        let (_, top) = l.ribbon().next().unwrap();
        let y = l.viewport.y + top + 10.0;
        assert_eq!(tap(&mut l, [40.0, y]), None);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
        assert!(
            !l.hits()
                .iter()
                .any(|(_, h)| matches!(h, ListHit::Fold(k) if k.starts_with("project:")))
        );
    }

    #[test]
    fn events_in_order_and_kept_open() {
        let mut l = list();
        l.set_now(Duration::from_secs(1));
        l.confirm_opened(
            "p1",
            7,
            "continue",
            "plugin:policy",
            Some("2026-11-12T21:31:00-05:00"),
        );
        l.set_now(Duration::from_secs(2));
        l.decision(serde_json::from_value(json!({"pane_id": "p1", "decision": "continue", "step": 4, "reason": "Done.", "confirm_id": 7, "summary_serial": 9, "at": "2026-11-12T21:32:00-05:00"})).unwrap());
        let t = l.texts();
        let a = t
            .iter()
            .position(|x| x.starts_with("Approval \u{b7} Plan policy: continue"))
            .unwrap();
        let d = t
            .iter()
            .position(|x| x == "Policy: continue, step 4 \u{2014} waiting for you")
            .unwrap();
        assert!(a < d, "oldest first: {t:?}");
        let approve: Vec<_> = l
            .hits()
            .into_iter()
            .filter(|(_, h)| {
                *h == ListHit::Confirm {
                    confirm_id: 7,
                    approve: true,
                }
            })
            .collect();
        assert_eq!(
            approve.len(),
            2,
            "the confirmation and the waiting continue"
        );
        l.confirm_resolved(7, "sent");
        // Resolved, the continue's line goes (plan 20261116_02, 2.2 item
        // 1).
        assert!(
            !l.texts()
                .iter()
                .any(|t| t.starts_with("Policy: continue, step 4")),
            "{:?}",
            l.texts()
        );
        assert!(
            !l.hits()
                .iter()
                .any(|(_, h)| matches!(h, ListHit::Confirm { .. })),
            "closed"
        );
        // A seventh closed event drops the oldest closed; an open one stays.
        l.confirm_opened("p3", 20, "continue", "paired:phone", None);
        for i in 0..6 {
            l.decision(serde_json::from_value(json!({"pane_id": "p3", "decision": "stop", "reason": format!("r{i}"), "summary_serial": 100 + i})).unwrap());
        }
        let t = l.texts();
        assert!(!t.iter().any(|x| x.ends_with("r0")), "{t:?}");
        // Only the newest stop stays, as the outcome (2.2 item 2).
        assert!(t.iter().any(|x| x.ends_with("r5")));
        assert!(!t.iter().any(|x| x.ends_with("r4")), "{t:?}");
        assert!(
            t.iter()
                .any(|x| x.starts_with("Approval \u{b7} paired:phone")),
            "the open one stays"
        );
        // A tap on Approve gives exactly its id.
        let r = l
            .hits()
            .into_iter()
            .find(|(_, h)| {
                *h == ListHit::Confirm {
                    confirm_id: 20,
                    approve: true,
                }
            })
            .unwrap()
            .0;
        let c = r.center();
        l.touch(3, TouchPhase::Started, c[0], c[1], Duration::ZERO);
        assert_eq!(
            l.touch(3, TouchPhase::Ended, c[0], c[1], Duration::from_millis(40)),
            Some(ListHit::Confirm {
                confirm_id: 20,
                approve: true
            })
        );
    }

    #[test]
    fn without_the_plugin_one_group_and_a_line() {
        let mut l = list();
        l.set_overview(None, Grouping::PluginOff);
        let t = l.texts();
        assert_eq!(t[0], copy::TASKS_TURN_ON.text);
        assert!(t.contains(&"Not on a plan".to_string()));
        assert!(t.contains(&"Claude p1".to_string()), "{t:?}");
        assert!(l.hits().iter().any(|(_, h)| *h == ListHit::Settings));
        l.set_overview(None, Grouping::OlderFlankr);
        assert_eq!(l.texts()[0], copy::TASKS_OLDER_FLANKR.text);
        assert_eq!(clock("2026-11-12T21:30:00-05:00").as_deref(), Some("21:30"));
        assert_eq!(clock("x"), None);
    }

    fn drag(l: &mut PlanList, id: u64, from: [f32; 2], to: [f32; 2]) -> Option<ListHit> {
        l.touch(id, TouchPhase::Started, from[0], from[1], Duration::ZERO);
        let mid = [(from[0] + to[0]) * 0.5, (from[1] + to[1]) * 0.5];
        l.touch(
            id,
            TouchPhase::Moved,
            mid[0],
            mid[1],
            Duration::from_millis(30),
        );
        l.touch(
            id,
            TouchPhase::Moved,
            to[0],
            to[1],
            Duration::from_millis(60),
        );
        l.touch(
            id,
            TouchPhase::Ended,
            to[0],
            to[1],
            Duration::from_millis(90),
        )
    }

    /// The widest area of `hit`: a row's, before a title's arrow.
    fn rect_of(l: &PlanList, hit: &ListHit) -> Rect {
        l.hits()
            .into_iter()
            .filter(|(_, h)| h == hit)
            .max_by(|a, b| a.0.w.total_cmp(&b.0.w))
            .unwrap()
            .0
    }

    /// The 2026-11-13 01:07 EST amendment, item 1.
    #[test]
    fn a_pull_from_the_top_refreshes_until_the_answer() {
        let mut l = list();
        let top = l.viewport().y + 10.0;
        // A short pull: nothing.
        assert_eq!(drag(&mut l, 1, [500.0, top], [500.0, top + 60.0]), None);
        assert!(!l.texts().iter().any(|t| t.contains("refresh")));
        // Past the threshold: a refresh, and its line until the answer.
        assert_eq!(
            drag(&mut l, 2, [500.0, top], [500.0, top + 400.0]),
            Some(ListHit::Refresh)
        );
        assert!(l.texts().contains(&crate::agent::REFRESHING.to_string()));
        l.refreshed();
        assert!(!l.texts().contains(&crate::agent::REFRESHING.to_string()));
        // Or for REFRESH_MAX at most.
        drag(&mut l, 3, [500.0, top], [500.0, top + 400.0]);
        assert!(l.tick(REFRESH_MAX));
        assert!(!l.texts().contains(&crate::agent::REFRESHING.to_string()));
    }

    /// Items 2 and 4.
    #[test]
    fn a_swiped_row_is_hidden_and_never_answered() {
        let mut l = list();
        l.confirm_opened("p1", 7, "continue", "plugin:policy", None);
        let approve = ListHit::Confirm {
            confirm_id: 7,
            approve: true,
        };
        let r = rect_of(&l, &approve);
        // From the row's text, left of its buttons, sideways.
        let start = [r.x + 4.0, r.y - 10.0];
        assert_eq!(
            drag(&mut l, 1, start, [start[0] + 400.0, start[1]]),
            None,
            "no answer"
        );
        assert!(!l.hits().iter().any(|(_, h)| *h == approve), "hidden");
        assert_eq!(l.hidden(), 1);
        assert!(l.texts().iter().any(|t| t == "1 hidden \u{b7} Show"));
        // Its question row stays, and the confirmation is still open.
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| matches!(h, ListHit::Answer { .. }))
        );
        let show = rect_of(&l, &ListHit::ShowHidden).center();
        l.touch(2, TouchPhase::Started, show[0], show[1], Duration::ZERO);
        assert_eq!(
            l.touch(
                2,
                TouchPhase::Ended,
                show[0],
                show[1],
                Duration::from_millis(40)
            ),
            Some(ListHit::ShowHidden)
        );
        assert!(
            l.hits().iter().any(|(_, h)| *h == approve),
            "back, still open"
        );
    }

    /// Item 3, as the 2026-12-07 08:01 EST amendment's item 3 changes it:
    /// a swiped task goes inactive, behind its project's disclosure, not
    /// hidden, until a new event or a state change.
    #[test]
    fn a_swiped_task_comes_back_on_a_new_event_or_a_state_change() {
        let mut l = list();
        let path = "docs/design/20261112_02_A_PLAN.md".to_string();
        let r = rect_of(&l, &ListHit::Agent("p1".into()));
        let start = [r.x + 30.0, r.y + 10.0];
        assert_eq!(drag(&mut l, 1, start, [start[0] - 400.0, start[1]]), None);
        assert!(
            !l.texts().contains(&"Plan policy agent".to_string()),
            "behind the disclosure"
        );
        // Only the project title's arrow still opens p1.
        assert!(
            !l.hits()
                .iter()
                .any(|(r, h)| *h == ListHit::Agent("p1".into()) && r.w > 48.0 * 2.0)
        );
        // Not hidden: listed as an inactive card.
        assert_eq!(l.hidden(), 0);
        assert!(l.texts().contains(&"1 inactive".to_string()));
        // The same state again: still hidden.
        l.set_overview(Some(overview()), Grouping::ByPlan);
        assert!(!l.texts().contains(&"Plan policy agent".to_string()));
        // A new event under its agent brings it back.
        l.confirm_opened("p1", 8, "continue", "plugin:policy", None);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
        // Hidden again; a state change (its step) brings it back.
        let r = rect_of(&l, &ListHit::Agent("p1".into()));
        drag(
            &mut l,
            2,
            [r.x + 30.0, r.y + 10.0],
            [r.x + 430.0, r.y + 10.0],
        );
        assert!(!l.texts().contains(&"Plan policy agent".to_string()));
        let mut next = overview();
        next.plans[0].current_step = Some(4);
        l.set_overview(Some(next), Grouping::ByPlan);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
        // Hiding never turns autocontinue off: its glyph is as it was.
        assert!(l.hits().iter().any(|(_, h)| *h
            == ListHit::Autocontinue {
                path: path.clone(),
                on: false
            }));
    }

    /// The active tasks overview plan, 2.1 and step 1: each kind's glyph
    /// is on the terminal face's symbol page, so no missing-glyph box.
    #[test]
    fn every_kind_glyph_is_on_the_symbol_page() {
        use libmsdf::font::{FontAtlas, NOTO_SANS_MONO_ATLAS, TERMINAL_SYMBOLS_ATLAS};
        use libmsdf::font::{GlyphStyle, TerminalShaper, TerminalSource};
        let text = FontAtlas::from_bytes(NOTO_SANS_MONO_ATLAS).expect("parses");
        let page = FontAtlas::from_bytes(TERMINAL_SYMBOLS_ATLAS).expect("parses");
        let shaper = TerminalShaper::new(&text, &page).expect("the atlases agree");
        let kinds = [Kind::Plan, Kind::Subagent, Kind::Autocontinue, Kind::Goal];
        assert_eq!(
            kinds.map(Kind::glyph),
            ["\u{2611}", "\u{2442}", "\u{21bb}", "\u{25ce}"]
        );
        for k in kinds {
            let line = shaper.line(k.glyph(), GlyphStyle::Regular);
            assert!(
                line.segments
                    .iter()
                    .all(|g| g.source == TerminalSource::Symbols
                        && g.run.glyphs.iter().all(|x| x.glyph_id != 0)),
                "{k:?} is on the symbol page"
            );
        }
    }

    /// 2.1 items 1 and 3: ☑ leads each plan's row, ⑂ each subagent's; ↻
    /// follows a task's title while its autocontinue is on, ◎ a plan an
    /// agent's goal names; no ▸, ▾ or ↳ anywhere.
    #[test]
    fn each_row_starts_with_its_kind() {
        let l = list();
        let g = l.glyphs();
        assert_eq!(
            g,
            vec!["\u{2611}", "\u{21bb}", "\u{2442}", "\u{2611}"],
            "the task's ☑ and ↻, its subagent's ⑂, the draft's ☑"
        );
        let mut o = overview();
        o.plans[0].autocontinue = false;
        o.plans[1].agents[0].linked_by = "goal".into();
        let mut l = list();
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        assert_eq!(
            l.glyphs(),
            vec!["\u{2611}", "\u{2442}", "\u{2611}", "\u{25ce}"],
            "no ↻ with autocontinue off; ◎ for the goal's plan"
        );
        // Both marks when both hold.
        o.plans[0].autocontinue = true;
        o.plans[0].agents[0].linked_by = "goal".into();
        l.set_overview(Some(o), Grouping::ByPlan);
        assert_eq!(&l.glyphs()[..3], ["\u{2611}", "\u{21bb}", "\u{25ce}"]);
        for t in l.texts() {
            assert!(
                !t.contains(['\u{25b8}', '\u{25be}', '\u{21b3}']),
                "no character chevron or arrow: {t:?}"
            );
        }
        // Drawn: the chevron's two arms are lines, the glyphs in the face.
        let mut dl = DrawList::new();
        l.draw(&mut dl, &DrawContext::default(), None);
        assert!(!dl.instances.is_empty());
    }

    /// The active tasks overview plan, step 3: a working row's glyph is
    /// the drawer's spinner frame at the same moment, and with nothing
    /// working the list is not drawn again at the spinner's rate.
    #[test]
    fn a_working_row_spins_with_the_drawer() {
        use crate::drawer::spinner::{FRAME, glyph_at};
        let mut l = list();
        let ms = Duration::from_millis;
        // Nothing working (the fixture agents are idle, from a daemon
        // that sends last_activity): no spinner, no redraws.
        let mut agents = l.agents.clone();
        for a in &mut agents {
            a.last_activity = Some("2026-11-14T20:00:00Z".into());
        }
        agents[0].children[0].working = false;
        agents[0].children[0].last_activity = Some("2026-11-14T20:00:00Z".into());
        l.set_agents(&agents);
        l.take_dirty();
        assert!(!l.spinning());
        for i in 0..5 {
            l.set_clock(FRAME * i);
            assert!(!l.take_dirty(), "no redraw while nothing spins");
        }
        // p1 working, and its subagent: the plan's ☑ and the ⑂ spin.
        agents[0].working = true;
        agents[0].children[0].working = true;
        l.set_agents(&agents);
        let t = ms(80 * 7 + 3);
        l.set_clock(t);
        assert!(l.spinning());
        let g = l.glyphs();
        assert_eq!(g[0], glyph_at(t).to_string(), "the drawer's frame: {g:?}");
        assert_eq!(g[2], glyph_at(t).to_string(), "the subagent's too");
        assert_eq!(g[1], "\u{21bb}", "the mark stays");
        assert!(l.take_dirty());
        l.set_clock(t + ms(10));
        assert!(!l.take_dirty(), "the same frame: nothing new");
        l.set_clock(t + FRAME);
        assert!(l.take_dirty(), "the next frame");
        // An older daemon (no last_activity): herdr's working.
        let mut old = agent("p9", json!({"status": "working"}));
        assert!(agent_works(&old));
        old.status = "idle".into();
        assert!(!agent_works(&old));
        // A goal naming no plan: its own ◎ row, spinning while it works.
        agents[2].goal = Some("tidy the docs\nmore".into());
        agents[2].last_activity = Some("2026-11-14T20:00:00Z".into());
        l.set_agents(&agents);
        assert!(
            l.texts().contains(&"tidy the docs".to_string()),
            "{:?}",
            l.texts()
        );
        assert!(l.glyphs().contains(&"\u{25ce}".to_string()));
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::Agent("p3".into()))
        );
    }

    /// The active tasks overview plan, step 4: an agent idle for more
    /// than 10 minutes moves into its group's closed **N inactive**
    /// section; one with a question waiting never does; one that starts
    /// working again leaves it at once.
    #[test]
    fn quiet_rows_fold_under_n_inactive() {
        let mut l = list();
        let mut agents = l.agents.clone();
        // p3 (not on a plan) last produced 11 minutes ago.
        agents[2].idle_ms = None;
        agents[2].last_activity = Some("2026-11-14T19:50:00Z".into());
        l.set_agents(&agents);
        let t = l.texts();
        assert!(!t.contains(&"Claude p3".to_string()), "{t:?}");
        assert_eq!(t.last().map(String::as_str), Some("1 inactive"));
        assert!(!*l.chevrons().last().unwrap(), "closed: pointing right");
        // Opened by a tap; closed again by another.
        open_inactive(&mut l);
        assert!(l.texts().contains(&"Claude p3".to_string()));
        assert!(*l.chevrons().last().unwrap(), "open: pointing down");
        let r = rect_of(&l, &ListHit::Fold("inactive:".into())).center();
        l.touch(5, TouchPhase::Started, r[0], r[1], Duration::ZERO);
        l.touch(5, TouchPhase::Ended, r[0], r[1], Duration::from_millis(40));
        assert!(!l.texts().contains(&"Claude p3".to_string()));
        // 9 minutes: still active.
        l.set_wall(wall("2026-11-14T19:59:00Z"));
        assert!(l.texts().contains(&"Claude p3".to_string()));
        l.set_wall(wall("2026-11-14T20:01:00Z"));
        // Working again: out of the section at once.
        agents[2].working = true;
        l.set_agents(&agents);
        assert!(l.texts().contains(&"Claude p3".to_string()));
        assert!(!l.texts().iter().any(|t| t.ends_with("inactive")));
        // A question waiting: never inactive, however old.
        agents[2].working = false;
        agents[2].turn = Some(Turn::Asking {
            question: "Merge it?".into(),
        });
        l.set_agents(&agents);
        assert!(
            l.texts().contains(&"Claude p3".to_string()),
            "{:?}",
            l.texts()
        );
        // A plan with no task whose agents went quiet, its session still
        // allocated, goes behind the disclosure too (plan 20261116_02, 2.4
        // item 4): p2 asks, so its plan stays; p1's plan goes once p1 is
        // quiet.
        let mut o = overview();
        o.plans[0].task = false;
        l.set_overview(Some(o), Grouping::ByPlan);
        agents[2].turn = None;
        agents[0].idle_ms = None;
        agents[0].last_activity = Some("2026-11-14T19:00:00Z".into());
        l.set_agents(&agents);
        let t = l.texts();
        assert!(!t.contains(&"Plan policy agent".to_string()), "{t:?}");
        assert!(t.contains(&"Active plans".to_string()), "p2 is asking");
        // A confirmation open on p1's pane brings its plan back.
        l.confirm_opened("p1", 30, "continue", "plugin:policy", None);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
    }

    /// The active tasks overview plan, step 5: a tap on the project
    /// title's arrow opens its most recently active top-level agent; the
    /// rest of the title does nothing (plan 20261207_01, the 01:57 EST
    /// amendment, item 1); no agent, no arrow.
    #[test]
    fn the_titles_arrow_opens_the_projects_main_agent() {
        let mut l = list();
        let mut agents = l.agents.clone();
        agents[0].last_activity = Some("2026-11-14T20:00:00Z".into());
        agents[1].last_activity = Some("2026-11-14T20:00:30Z".into());
        l.set_agents(&agents);
        let (heading, top) = l.ribbon().next().unwrap();
        let title = heading.items[0].rect;
        let title = Rect::new(title.x, title.y + top + l.viewport.y, title.w, title.h);
        let arrow = l
            .hits()
            .into_iter()
            .find(|(r, h)| matches!(h, ListHit::Agent(_)) && r.y == title.y)
            .unwrap();
        assert_eq!(arrow.1, ListHit::Agent("p2".into()), "p2 the newest");
        assert_eq!(arrow.0.w, 48.0 * 2.0, "48 pt at scale 2");
        assert_eq!(arrow.0.x + arrow.0.w, l.viewport().w, "at the right edge");
        assert_eq!(arrow.0.h, title.h, "its full height");
        assert!(!l.chevrons()[0], "the arrow's chevron first");
        assert_eq!(
            tap(&mut l, arrow.0.center()),
            Some(ListHit::Agent("p2".into()))
        );
        assert!(
            l.texts().contains(&"Plan policy agent".to_string()),
            "the arrow does not fold"
        );
        let left = [title.x + 40.0, title.y + title.h * 0.5];
        assert_eq!(tap(&mut l, left), None);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
        // A project with no agent: no arrow.
        let mut o = overview();
        o.plans[0].agents.clear();
        o.plans[1].agents.clear();
        let mut l = list();
        l.set_overview(Some(o), Grouping::ByPlan);
        assert!(
            !l.hits()
                .iter()
                .any(|(r, h)| matches!(h, ListHit::Agent(_)) && r.y == title.y)
        );
    }

    /// A plan row of project `root` for the step 3 tests.
    fn plan_row(path: &str, root: &str, status: &str, updated: Option<&str>) -> serde_json::Value {
        let mut v = json!({
            "path": format!("docs/design/{path}.md"), "title": path, "status": status,
            "project": {"root": root, "name": root.rsplit('/').next().unwrap()},
            "agents": []
        });
        if let Some(t) = updated {
            v["updated_at"] = json!(t);
        }
        v
    }

    /// Plan 20261116_02, 2.3 with its 20:50 EST amendment: an In
    /// implementation plan however old, then the newest of the rest up to
    /// five, each hidden past three days; a pane of a plan left out is on
    /// no plan.
    #[test]
    fn plans_are_shown_by_the_five_places() {
        let mut l = list();
        let mut rows: Vec<serde_json::Value> = [
            ("D1", "2026-11-14T10:00:00Z"),
            ("D2", "2026-11-13T10:00:00Z"),
            ("D3", "2026-11-10T10:00:00Z"),
            ("D4", "2026-11-09T10:00:00Z"),
            ("D5", "2026-11-08T10:00:00Z"),
            ("D6", "2026-11-07T10:00:00Z"),
        ]
        .iter()
        .map(|(p, t)| plan_row(p, "/r/x", "Draft", Some(t)))
        .collect();
        rows.push(plan_row(
            "IMPL",
            "/r/x",
            "In implementation",
            Some("2026-10-01T00:00:00Z"),
        ));
        rows.push(plan_row(
            "GONE",
            "/r/x",
            "Superseded (by D1)",
            Some("2026-11-14T19:00:00Z"),
        ));
        rows[4]["agents"] = json!([{"pane_id": "p3", "linked_by": "pinned"}]);
        let o: PolicyOverview = serde_json::from_value(json!({"plans": rows})).unwrap();
        l.set_overview(Some(o), Grouping::ByPlan);
        // Active, D1 updated today: listed (the 2026-12-07 08:54 EST
        // amendment, item 3). IMPL, quiet since October, is past three
        // days (plan 20261207_01, the 18:38 EST amendment, item 3).
        assert!(project_listed(&l, "/r/x"), "{:?}", l.order);
        let t = l.texts();
        for shown in ["D1", "D2"] {
            assert!(t.contains(&shown.to_string()), "{shown}: {t:?}");
        }
        for hidden in ["D3", "D4", "D5", "D6", "IMPL", "GONE"] {
            assert!(!t.contains(&hidden.to_string()), "{hidden}: {t:?}");
        }
        // p3's plan is past the five: p3 is on no plan.
        let rest = t.iter().position(|x| x == "Not on a plan").unwrap();
        let p3 = t.iter().position(|x| x == "Claude p3").unwrap();
        assert!(p3 > rest, "{t:?}");
        check_layout(&l);
    }

    /// Plan 20261116_02, 2.2: a decision's line shows while it can cause
    /// an action; an older ask goes once a newer decision comes; the
    /// newest stop stays, with no Continue.
    #[test]
    fn policy_lines_show_only_while_actionable() {
        let mut l = list();
        let decide = |l: &mut PlanList, word: &str, reason: &str, serial: u64, at: u64| {
            l.set_now(Duration::from_secs(at));
            l.decision(
                serde_json::from_value(json!({"pane_id": "p3", "decision": word,
                    "reason": reason, "summary_serial": serial}))
                .unwrap(),
            );
        };
        decide(&mut l, "ask", "Which way?", 1, 1);
        assert!(l.texts().contains(&"Policy: ask: Which way?".to_string()));
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::Continue("p3".into()))
        );
        decide(&mut l, "stop", "Tests fail.", 2, 2);
        let t = l.texts();
        assert!(
            !t.contains(&"Policy: ask: Which way?".to_string()),
            "stale: {t:?}"
        );
        assert!(
            t.contains(&"Policy: stop: Tests fail.".to_string()),
            "the outcome"
        );
        assert!(
            !l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::Continue("p3".into()))
        );
        decide(&mut l, "ask", "Again?", 3, 3);
        let t = l.texts();
        assert!(
            !t.contains(&"Policy: stop: Tests fail.".to_string()),
            "{t:?}"
        );
        assert!(t.contains(&"Policy: ask: Again?".to_string()));
        check_layout(&l);
    }

    #[test]
    fn a_worktree_is_named_by_its_folder() {
        let b = Some("worktree-flankr-desktop".to_string());
        let l = Some("flankr".to_string());
        assert_eq!(
            worktree_name(
                "/src/flankr/.claude/worktrees/flankr-desktop/",
                b.as_ref(),
                l.as_ref()
            )
            .as_deref(),
            Some("flankr-desktop")
        );
        assert_eq!(worktree_name("", b.as_ref(), l.as_ref()), b);
        assert_eq!(worktree_name("", None, l.as_ref()), l);
        assert_eq!(worktree_name("", None, None), None);
    }

    /// Plan 20261207_01, the 01:57 EST amendment, item 1 and step 4's
    /// Done when: a project just over three days quiet is not listed, and
    /// no divider; a new signal brings it back; with none active, the
    /// screen says so.
    #[test]
    fn inactive_projects_are_not_listed_until_a_new_signal() {
        let (mut l, mut o) = two_projects();
        assert!(project_listed(&l, "/r/flankr"), "{:?}", l.order);
        assert!(project_listed(&l, ""), "{:?}", l.order);
        assert!(!project_listed(&l, "/r/beta"), "{:?}", l.order);
        assert!(!l.texts().contains(&"beta".to_string()));
        assert!(!l.order.iter().any(|k| k == "divider"), "{:?}", l.order);
        check_layout(&l);
        // A task: a new signal, with its day.
        let beta = o
            .plans
            .iter()
            .position(|p| p.path.contains("BETA"))
            .unwrap();
        o.plans[beta].task = true;
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        l.tick(RESORT_AFTER);
        assert!(project_listed(&l, "/r/beta"), "{:?}", l.order);
        assert!(l.texts().contains(&"BETA".to_string()));
        check_layout(&l);
        // Four days on, nothing is active.
        l.set_wall(wall("2026-11-18T20:01:00Z"));
        l.tick(RESORT_AFTER);
        let t = l.texts();
        assert!(
            t.contains(&copy::TASKS_NOTHING_ACTIVE.text.to_string()),
            "{t:?}"
        );
        assert!(!t.contains(&"flankr".to_string()), "{t:?}");
        assert!(!t.contains(&"beta".to_string()), "{t:?}");
        check_layout(&l);
    }

    /// Plan 20261116_02, 2.4 item 4: an inactive card with an allocated
    /// session goes behind the one disclosure; one with none is compact
    /// and shown; an active card never goes behind it.
    #[test]
    fn only_inactive_cards_with_sessions_are_disclosed() {
        let mut o = overview();
        o.plans[0].task = false;
        let mut l = list();
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        // p1 quiet: its plan inactive, its session allocated.
        let mut agents = l.agents.clone();
        agents[0].idle_ms = None;
        agents[0].last_activity = Some("2026-11-14T19:00:00Z".into());
        l.set_agents(&agents);
        // A third plan with no session: compact, shown.
        o.plans.push(
            serde_json::from_value(plan_row(
                "LONE",
                "/r/flankr",
                "Draft",
                Some("2026-11-14T19:00:00Z"),
            ))
            .unwrap(),
        );
        l.set_overview(Some(o), Grouping::ByPlan);
        let t = l.texts();
        assert!(t.contains(&"LONE".to_string()), "compact, shown: {t:?}");
        assert!(
            !t.contains(&"Plan policy agent".to_string()),
            "disclosed: {t:?}"
        );
        assert!(t.contains(&"Active plans".to_string()), "active: p2 asks");
        let lone = l.order.iter().find(|k| k.contains("LONE")).unwrap().clone();
        assert!(lone.ends_with(":true"), "compact: {lone}");
        assert_eq!(
            blocks(l.cache.get(&lone).unwrap()).len(),
            1,
            "its header alone"
        );
        assert!(t.contains(&"1 inactive".to_string()), "{t:?}");
        open_inactive(&mut l);
        assert!(l.texts().contains(&"Plan policy agent".to_string()));
        check_layout(&l);
    }

    /// `list` with p1 quiet and its plan no task: flankr is active (p2
    /// asks) with one card behind **1 inactive**; and a quiet project
    /// beta, a Draft with no session.
    /// BETA's `updated_at`: three and a third days before the wall, so
    /// beta is inactive, and active with a task's day (the 2026-12-07
    /// 08:54 EST amendment, item 1). In implementation, so it is shown
    /// however old.
    const BETA_UPDATED: &str = "2026-11-11T12:00:00Z";

    fn two_projects() -> (PlanList, PolicyOverview) {
        let mut o = overview();
        o.plans[0].task = false;
        o.plans.push(
            serde_json::from_value(plan_row(
                "BETA",
                "/r/beta",
                "In implementation",
                Some(BETA_UPDATED),
            ))
            .unwrap(),
        );
        let mut l = list();
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        let mut agents = l.agents.clone();
        agents[0].idle_ms = None;
        agents[0].last_activity = Some("2026-11-14T19:00:00Z".into());
        l.set_agents(&agents);
        (l, o)
    }

    /// Plan 20261207_01, step 4: with no swipes, the projects in the
    /// order the daemon's `tasks.list` gives for the same overview and
    /// agents, from the fixture its test reads too.
    #[test]
    fn the_order_is_the_daemons_for_the_shared_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/tasks_order.json"))
                .unwrap();
        let agents: Vec<AgentInfo> = serde_json::from_value(fixture["agents"].clone()).unwrap();
        let o: PolicyOverview = serde_json::from_value(fixture["overview"].clone()).unwrap();
        let mut l = PlanList::new();
        l.set_viewport(Rect::new(0.0, 100.0, 1080.0, 1600.0), 2.0);
        l.set_wall(wall(fixture["wall"].as_str().unwrap()));
        l.set_agents(&agents);
        l.set_overview(Some(o), Grouping::ByPlan);
        let roots: Vec<&str> = l
            .order
            .iter()
            .filter_map(|k| k.strip_prefix("project:"))
            .collect();
        let order: Vec<&str> = fixture["order"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r.as_str().unwrap())
            .collect();
        assert_eq!(roots, order, "{:?}", l.order);
    }

    /// Plan 20261116_02, the 2026-12-08 19:42 EST amendment: an agent on
    /// no plan, started in the main checkout and working in a worktree
    /// that is a project of its own, is under that project after its
    /// plans; Not on a plan keeps only the agents in no listed project,
    /// and goes when none is left.
    #[test]
    fn an_unlinked_agent_is_under_its_worktrees_project() {
        let mut l = list();
        let mut o = overview();
        o.plans.push(
            serde_json::from_value(plan_row(
                "DESK",
                "/r/flankr/.claude/worktrees/desk",
                "Draft",
                Some("2026-11-14T19:00:00Z"),
            ))
            .unwrap(),
        );
        let mut agents = l.agents.clone();
        agents.push(agent(
            "d1",
            json!({"cwd": "/r/flankr", "last_activity": "2026-11-14T20:00:00Z",
                   "worktree": {"path": "/r/flankr/.claude/worktrees/desk", "branch": "desk"}}),
        ));
        l.set_agents(&agents);
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        let at = |l: &PlanList, k: &str| l.order.iter().position(|x| x == k);
        let desk = at(&l, "project:/r/flankr/.claude/worktrees/desk").expect("listed");
        let d1 = at(&l, "session:d1").expect("shown");
        let plan = l.order.iter().position(|k| k.contains("DESK")).unwrap();
        // Active cards first, then compact ones (2.4 item 4): the session,
        // then the plan with no agent.
        assert!(desk < d1 && d1 < plan, "{:?}", l.order);
        // flankr's arrow opens none of the worktree's agents, though d1's
        // herdr folder is flankr's; the worktree's opens d1.
        let projects = l.projects(&l.projects_order);
        let main_of = |root: &str| {
            projects
                .iter()
                .find(|p| p.key() == root)
                .and_then(|p| l.main_agent(p))
        };
        assert_ne!(main_of("/r/flankr").as_deref(), Some("d1"));
        assert_eq!(
            main_of("/r/flankr/.claude/worktrees/desk").as_deref(),
            Some("d1")
        );
        // p3, in no folder, stays in Not on a plan.
        let rest = at(&l, "rest").expect("p3 is on no plan");
        assert!(d1 < rest && rest < at(&l, "session:p3").unwrap());
        check_layout(&l);
        // p3 in flankr's folder: Not on a plan goes.
        let i = agents.iter().position(|a| a.pane_id == "p3").unwrap();
        agents[i].cwd = Some("/r/flankr/src".into());
        l.set_agents(&agents);
        l.tick(RESORT_AFTER);
        assert_eq!(at(&l, "rest"), None, "{:?}", l.order);
        let flankr = at(&l, "project:/r/flankr").unwrap();
        let p3 = at(&l, "session:p3").unwrap();
        // Under flankr: after its heading, before the next project's.
        let next = l
            .order
            .iter()
            .enumerate()
            .skip(flankr + 1)
            .find(|(_, k)| k.starts_with("project:"))
            .map_or(l.order.len(), |(i, _)| i);
        assert!(flankr < p3 && p3 < next, "{:?}", l.order);
        check_layout(&l);
    }

    /// The plan keys of the cards, in order.
    fn plan_keys(l: &PlanList) -> Vec<String> {
        l.order
            .iter()
            .filter_map(|k| k.strip_prefix("plan:docs/design/"))
            .map(|k| k.split(".md").next().unwrap().to_string())
            .collect()
    }

    /// Plan 20261207_01, the 18:38 EST amendment, items 1 to 3, and step
    /// 4: a plan with a linked agent working now comes first; one with
    /// no agent and a recent signal keeps its place; one just over three
    /// days quiet is hidden, and a new signal (its agent active, or the
    /// plan updated) brings it back.
    #[test]
    fn a_plan_being_built_comes_first_and_a_quiet_one_is_hidden() {
        let mut l = list();
        let mut o = overview();
        o.plans[0].task = false;
        let mut quiet = plan_row(
            "QUIET",
            "/r/flankr",
            "In implementation",
            Some("2026-11-11T19:00:00Z"),
        );
        quiet["agents"] = json!([{"pane_id": "b1", "linked_by": "pinned"}]);
        o.plans.push(serde_json::from_value(quiet).unwrap());
        o.plans.push(
            serde_json::from_value(plan_row(
                "RECENT",
                "/r/flankr",
                "Draft",
                Some("2026-11-14T18:00:00Z"),
            ))
            .unwrap(),
        );
        let mut agents = l.agents.clone();
        agents[0].idle_ms = None;
        agents[0].last_activity = Some("2026-11-14T19:00:00Z".into());
        agents.push(agent(
            "b1",
            json!({"cwd": "/r/elsewhere", "last_activity": "2026-11-11T18:00:00Z"}),
        ));
        l.set_agents(&agents);
        l.set_overview(Some(o.clone()), Grouping::ByPlan);
        open_inactive(&mut l);
        let keys = plan_keys(&l);
        assert!(!keys.iter().any(|k| k == "QUIET"), "{keys:?}");
        assert!(keys.iter().any(|k| k == "RECENT"), "no agent: {keys:?}");
        let before = keys.clone();
        check_layout(&l);
        // Its agent working now: QUIET listed, first.
        let b1 = agents.iter().position(|a| a.pane_id == "b1").unwrap();
        agents[b1].working = true;
        l.set_agents(&agents);
        open_inactive(&mut l);
        let keys = plan_keys(&l);
        assert_eq!(keys.first().map(String::as_str), Some("QUIET"), "{keys:?}");
        assert_eq!(&keys[1..], &before[..], "the rest keep their order");
        check_layout(&l);
        // Idle again, active a minute ago: listed, in its place.
        agents[b1].working = false;
        agents[b1].last_activity = Some("2026-11-14T20:00:00Z".into());
        l.set_agents(&agents);
        assert!(plan_keys(&l).iter().any(|k| k == "QUIET"));
        // Quiet again, and the plan updated today: listed.
        agents[b1].last_activity = Some("2026-11-11T18:00:00Z".into());
        l.set_agents(&agents);
        assert!(!plan_keys(&l).iter().any(|k| k == "QUIET"));
        let i = o
            .plans
            .iter()
            .position(|p| p.path.contains("QUIET"))
            .unwrap();
        o.plans[i].updated_at = Some("2026-11-14T20:00:00Z".into());
        l.set_overview(Some(o), Grouping::ByPlan);
        assert!(plan_keys(&l).iter().any(|k| k == "QUIET"));
        check_layout(&l);
    }

    /// `list` with plan A (In implementation, a task, p1 linked: a spec in
    /// progress) given three open questions, and p1 given two working
    /// subagents, one recent one asking, and three finished ones (plan
    /// 20261206_03, step 4's Done when).
    fn spec_list() -> PlanList {
        let mut l = list();
        let now = wall("2026-11-14T20:01:00Z") as u64;
        let mut o = overview();
        o.plans[0].open_questions = Some(3);
        o.plans[0].questions = serde_json::from_value(json!([
            {"n": 1, "lead": null, "recommended": false,
             "text": "Whether the subagents section should keep its rows in the order they started \
                      or in the order they last wrote, and how a row that stops and starts again \
                      moves between the working rows and the recent ones"},
            {"n": 2, "lead": "Who receives the prompts.", "text": "Recommend the linked agent.",
             "recommended": true},
            {"n": 3, "lead": "The fixed tail.", "text": "Keep it.", "recommended": false}
        ]))
        .unwrap();
        l.set_overview(Some(o), Grouping::ByPlan);
        let mut agents = l.agents.clone();
        agents[0].children = serde_json::from_value(json!([
            {"id": "w1", "short": "older worker", "description": "d",
             "working": true, "started": now - 300,
             "turn": {"state": "working", "line": "Reading the plan"}},
            {"id": "w2", "short": "newer worker", "description": "d",
             "working": true, "started": now - 30,
             "turn": {"state": "working", "line": "Writing tests"}},
            {"id": "r1", "short": "asker", "description": "d", "started": now - 400,
             "last_activity": "2026-11-14T20:00:00Z",
             "turn": {"state": "asking", "question": "Which file?"}},
            {"id": "f1", "short": "done a", "description": "d", "finished": true,
             "started": now - 7200, "last_activity": "2026-11-14T19:00:00Z"},
            {"id": "f2", "short": "done b", "description": "d", "finished": true,
             "started": now - 7200, "last_activity": "2026-11-14T18:00:00Z"},
            {"id": "f3", "short": "done c", "description": "d", "finished": true,
             "started": now - 7200, "last_activity": "2026-11-14T17:00:00Z"}
        ]))
        .unwrap();
        l.set_agents(&agents);
        l
    }

    /// The text that starts with `lead`, and its index in the texts.
    fn text_at(l: &PlanList, lead: &str) -> Option<(usize, String)> {
        l.texts()
            .into_iter()
            .enumerate()
            .find(|(_, t)| t.starts_with(lead))
    }

    /// Plan 20261206_03, step 4's Done when, and 3.2 A, 3.2 B and 3.3: on
    /// a spec card, the Subagents section's working rows first, newest
    /// started first, each with the spinner, then the recent one, asking,
    /// dim; the finished folded under **3 finished**; after the events,
    /// the questions folded under **Open questions · 3**. A row's tap
    /// opens its subagent; a question's, the plan page.
    #[test]
    fn a_spec_card_has_its_subagents_and_open_questions_folded() {
        let mut l = spec_list();
        check_layout(&l);
        let (head, _) = text_at(&l, "Subagents").unwrap();
        let (w2, w2_text) = text_at(&l, "newer worker").unwrap();
        let (w1, _) = text_at(&l, "older worker").unwrap();
        let (r1, r1_text) = text_at(&l, "asker").unwrap();
        let (fold, _) = text_at(&l, "3 finished").unwrap();
        let (asks, _) = text_at(&l, "Shall I go on?").unwrap_or((usize::MAX, String::new()));
        let (questions, _) = text_at(&l, "Open questions \u{b7} 3").unwrap();
        assert!(
            head < w2 && w2 < w1 && w1 < r1 && r1 < fold,
            "{:?}",
            l.texts()
        );
        assert!(fold < questions, "after the events: {:?}", l.texts());
        assert!(asks == usize::MAX || asks > fold);
        assert_eq!(w2_text, "newer worker \u{b7} Writing tests \u{b7} 30s");
        assert_eq!(r1_text, "asker \u{b7} asks: Which file? \u{b7} 6m");
        assert!(text_at(&l, "done a").is_none(), "folded");
        assert!(text_at(&l, "1. ").is_none(), "folded");
        // The working rows spin; the recent one is ⑂, dim.
        let (card, _) = card_with(&l, "newer worker");
        let row = |lead: &str| {
            card.items
                .iter()
                .find(|i| i.texts.iter().any(|t| t.0.starts_with(lead)))
                .unwrap()
        };
        assert!(row("newer worker").glyphs[0].spin);
        assert!(row("older worker").glyphs[0].spin);
        assert!(!row("asker").glyphs[0].spin);
        assert_eq!(row("asker").texts[0].3, theme().dim);
        assert_eq!(row("newer worker").texts[0].3, theme().fg);
        // A row's tap: its parent's view with it selected.
        let r = rect_of(
            &l,
            &ListHit::Subagent {
                pane_id: "p1".into(),
                child_id: "w2".into(),
            },
        );
        assert_eq!(
            tap(&mut l, r.center()),
            Some(ListHit::Subagent {
                pane_id: "p1".into(),
                child_id: "w2".into()
            })
        );
        // Opened, the questions: N. and the lead, else the text's first
        // words in two lines at most; recommended, dim, after it.
        let path = "docs/design/20261112_02_A_PLAN.md";
        let key = format!("{OPEN_QUESTIONS}{path}");
        let r = rect_of(&l, &ListHit::Fold(key)).center();
        tap(&mut l, r);
        let t = l.texts();
        assert!(
            t.contains(&"2. Who receives the prompts.".to_string()),
            "{t:?}"
        );
        assert!(t.contains(&"3. The fixed tail.".to_string()), "{t:?}");
        assert!(t.contains(&"recommended".to_string()), "{t:?}");
        let (card, _) = card_with(&l, "1. Whether");
        let first = card
            .items
            .iter()
            .find(|i| i.texts.iter().any(|t| t.0.starts_with("1. Whether")))
            .unwrap();
        assert_eq!(first.texts.len(), 2, "two lines: {:?}", first.texts);
        assert!(first.texts[1].0.ends_with('\u{2026}'), "cut");
        let r = rect_of(&l, &ListHit::PlanPage(path.into()));
        assert_eq!(
            tap(&mut l, r.center()),
            Some(ListHit::PlanPage(path.into()))
        );
        check_layout(&l);
    }

    /// Step 4's Done when: opening **3 finished** or **Open questions ·
    /// 3** lays out its card alone; every later card and every hit
    /// rectangle after the fold moves with it, none meeting another;
    /// closing puts everything back.
    #[test]
    fn opening_a_spec_section_moves_every_later_card_and_hit() {
        let path = "docs/design/20261112_02_A_PLAN.md";
        for key in [
            format!("{SUBAGENTS_FINISHED}{path}"),
            format!("{OPEN_QUESTIONS}{path}"),
        ] {
            let mut l = spec_list();
            let before = l.hits();
            let tops = l.tops.clone();
            let at = l
                .order
                .iter()
                .position(|k| k.starts_with(&format!("plan:{path}:")))
                .unwrap();
            assert!(at + 1 < l.order.len(), "cards after it");
            let fold = rect_of(&l, &ListHit::Fold(key.clone()));
            let laid = l.layouts;
            assert_eq!(tap(&mut l, fold.center()), Some(ListHit::Fold(key.clone())));
            assert_eq!(l.layouts - laid, 1, "{key}: only its card");
            check_layout(&l);
            let grew = l.tops[at + 1] - tops[at + 1];
            assert!(grew > 0.0, "{key}");
            for (i, (&old, &new)) in tops.iter().zip(&l.tops).enumerate() {
                let moved = if i > at { grew } else { 0.0 };
                assert!((new - old - moved).abs() < 0.01, "{key}: card {i}");
            }
            let end = fold.y + fold.h;
            let after: Vec<(Rect, ListHit)> = l
                .hits()
                .into_iter()
                .filter(|(_, h)| before.iter().any(|(_, b)| b == h))
                .collect();
            assert!(l.hits().len() > before.len(), "{key}: its rows' taps");
            assert_eq!(after.len(), before.len());
            for ((r, h), (now, x)) in before.iter().zip(&after) {
                assert_eq!(h, x);
                let dy = if r.y >= end { grew } else { 0.0 };
                assert!((now.y - r.y - dy).abs() < 0.01, "{key}: {h:?}");
            }
            let r = rect_of(&l, &ListHit::Fold(key.clone())).center();
            tap(&mut l, r);
            assert_eq!(l.hits(), before, "{key}");
            assert_eq!(l.tops, tops, "{key}");
        }
    }

    /// Step 4's Done when: a card that is not a spec in progress draws
    /// neither section; an Implemented plan with a task keeps the cards
    /// plan's subagent lines (plan 20261206_03, 3.1 and 3.3 item 7).
    #[test]
    fn a_card_not_in_progress_draws_neither_section() {
        let mut l = spec_list();
        let mut o = l.overview.clone().unwrap();
        o.plans[0].status = Some("Implemented".into());
        l.set_overview(Some(o), Grouping::ByPlan);
        let t = l.texts();
        assert!(t.contains(&"Plan policy agent".to_string()), "shown: {t:?}");
        assert!(!t.contains(&"Subagents".to_string()), "{t:?}");
        assert!(!t.iter().any(|x| x.starts_with("Open questions")), "{t:?}");
        assert!(!t.iter().any(|x| x.ends_with(" finished")), "{t:?}");
        assert!(t.contains(&"newer worker".to_string()), "its line: {t:?}");
        assert!(
            !l.hits()
                .iter()
                .any(|(_, h)| matches!(h, ListHit::Subagent { .. } | ListHit::PlanPage(_)))
        );
        check_layout(&l);
        // A spec with no subagent and no questions draws neither either.
        let mut l = list();
        let mut agents = l.agents.clone();
        agents[0].children.clear();
        l.set_agents(&agents);
        assert!(!l.texts().contains(&"Subagents".to_string()));
        assert!(!l.texts().iter().any(|x| x.starts_with("Open questions")));
    }

    #[test]
    fn elapsed_is_seconds_minutes_or_hours() {
        assert_eq!(elapsed_text(0), "0s");
        assert_eq!(elapsed_text(59), "59s");
        assert_eq!(elapsed_text(60), "1m");
        assert_eq!(elapsed_text(3599), "59m");
        assert_eq!(elapsed_text(3600 + 5 * 60), "1h 5m");
    }

    /// The plan A of `spec_list`.
    const A: &str = "docs/design/20261112_02_A_PLAN.md";

    /// The planning plugin's `prompts.list` answer for plan A, as the fake
    /// daemon gives it: two `plan` prompts (the second taking a note) and
    /// one `question` prompt.
    fn three_prompts() -> serde_json::Value {
        json!({"prompts": [
            {"id": "propose-answers", "label": "Propose answers to the open questions",
             "scope": "plan", "note": false},
            {"id": "request-change", "label": "Request a change\u{2026}",
             "scope": "plan", "note": true},
            {"id": "rework-question", "label": "Propose a change for this question",
             "scope": "question", "note": false}
        ]})
    }

    /// `spec_list` with its prompts asked and answered: plan A's three,
    /// the other spec's none.
    fn prompted() -> PlanList {
        let mut l = spec_list();
        let asked = l.take_prompt_asks();
        for path in &asked {
            if path == A {
                l.prompts_listed(path, Ok(&three_prompts()));
            } else {
                l.prompts_listed(path, Ok(&json!({"prompts": []})));
            }
        }
        l
    }

    /// The ids and kinds of a menu's items.
    fn menu_ids(items: &[PopupItem]) -> Vec<(String, bool)> {
        items
            .iter()
            .map(|i| (i.id.to_string(), i.enabled))
            .collect()
    }

    /// Plan 20261206_03, step 5's Done when and 3.4 item 1: each spec card's
    /// prompts are asked once (again on a refresh); **Change…** only on a
    /// spec card whose `prompts.list` gave prompts; none for an empty
    /// answer (no `spec_prompts` configured), an error, or a card that is
    /// not a spec.
    #[test]
    fn the_change_button_only_on_spec_cards_with_prompts() {
        let mut l = spec_list();
        let asked = l.take_prompt_asks();
        assert_eq!(asked.len(), 2, "both specs: {asked:?}");
        assert!(asked.contains(&A.to_string()));
        assert!(l.take_prompt_asks().is_empty(), "once");
        l.reask_prompts();
        assert_eq!(l.take_prompt_asks().len(), 2, "again on a refresh");
        let changes = |l: &PlanList| {
            l.hits()
                .into_iter()
                .filter_map(|(_, h)| match h {
                    ListHit::Change(p) => Some(p),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert!(changes(&l).is_empty(), "none before the answer");
        for path in &asked {
            l.prompts_listed(path, Ok(&json!({"prompts": []})));
        }
        assert!(changes(&l).is_empty(), "no spec_prompts configured");
        l.prompts_listed(A, Ok(&three_prompts()));
        assert_eq!(changes(&l), [A.to_string()]);
        assert!(l.texts().contains(&"Change\u{2026}".to_string()));
        check_layout(&l);
        l.prompts_listed(A, Err("no such method"));
        assert!(changes(&l).is_empty(), "an error draws none");
        // Not a spec: not asked, no button.
        let mut l = prompted();
        let mut o = l.overview.clone().unwrap();
        o.plans[0].status = Some("Implemented".into());
        l.set_overview(Some(o), Grouping::ByPlan);
        l.reask_prompts();
        assert!(!l.take_prompt_asks().contains(&A.to_string()));
        assert!(changes(&l).is_empty());
    }

    /// Step 5's Done when and 3.4 item 2: the menu's `plan` prompts, a
    /// divider, its `question` prompt; that one opens the menu of the
    /// plan's open questions, and one chosen renders with its number; with
    /// no open question it is drawn disabled.
    #[test]
    fn the_change_menu_has_its_divider_and_a_question_opens_the_question_menu() {
        let mut l = prompted();
        let ChangeStep::Menu(items) = l.change_tapped(A) else {
            panic!("a menu");
        };
        assert_eq!(
            menu_ids(&items),
            [
                ("spec:p:propose-answers".to_string(), true),
                ("spec:p:request-change".to_string(), true),
                (String::new(), true),
                ("spec:p:rework-question".to_string(), true),
            ]
        );
        assert_eq!(items[2].kind, libcontrols::PopupItemKind::Separator);
        assert!(l.change_anchor().is_some(), "anchored at the button");
        assert_eq!(
            crate::menu::Choice::parse("spec:p:rework-question"),
            Some(crate::menu::Choice::Spec("p:rework-question".into()))
        );
        let ChangeStep::Menu(questions) = l.change_chosen("p:rework-question") else {
            panic!("the question menu");
        };
        let labels: Vec<&str> = questions.iter().map(|i| i.label.as_str()).collect();
        assert_eq!(labels.len(), 3);
        assert!(labels[0].starts_with("1. Whether") && labels[0].ends_with('\u{2026}'));
        assert_eq!(labels[1], "2. Who receives the prompts.");
        assert_eq!(&*questions[1].id, "spec:q:2");
        assert_eq!(
            l.change_chosen("q:2"),
            ChangeStep::Render(json!({"path": A, "id": "rework-question", "question": 2}))
        );
        // No open question: the question prompt is disabled.
        let mut o = l.overview.clone().unwrap();
        o.plans[0].questions.clear();
        l.set_overview(Some(o), Grouping::ByPlan);
        let ChangeStep::Menu(items) = l.change_tapped(A) else {
            panic!("a menu");
        };
        assert!(!items[3].enabled);
    }

    /// `prompted` with plan A also linked to p3 by its goal, and the
    /// `propose-answers` change rendered with `text`.
    fn rendered_with(text: &str) -> PlanList {
        let mut l = prompted();
        let mut o = l.overview.clone().unwrap();
        o.plans[0]
            .agents
            .push(serde_json::from_value(json!({"pane_id": "p3", "linked_by": "goal"})).unwrap());
        l.set_overview(Some(o), Grouping::ByPlan);
        l.change_tapped(A);
        assert_eq!(
            l.change_chosen("p:propose-answers"),
            ChangeStep::Render(json!({"path": A, "id": "propose-answers"}))
        );
        l.rendered(Ok(&json!({"text": text, "chars": text.len()})));
        l
    }

    /// A rendered text long enough to wrap, ending with the daemon's tail.
    const RENDERED: &str = "Please start a subagent to read docs/design/20261112_02_A_PLAN.md, the \
        20261112 plan Plan policy agent, and propose an answer to each of its open questions, \
        with your reasons. Do not change the plan file now. Report the proposal to me; under \
        this repository's rules, a plan is amended only after I agree, as one amendment.";

    /// Step 5's Done when and 3.4 items 4 to 7: the confirmation section
    /// heads **Send to** the goal-linked agent, shows the full text, and
    /// meets neither the next card nor, scrolled to the end, what is under
    /// the list; **Send** gives exactly one owner message, the rendered
    /// text unchanged, labelled `spec_prompt`, to that pane, and leaves
    /// the **Sent** line.
    #[test]
    fn a_rendered_change_shows_its_full_text_and_sends_once_to_the_goal_linked_pane() {
        let mut l = rendered_with(RENDERED);
        let t = l.texts();
        assert!(t.contains(&"Send to Claude p3".to_string()), "{t:?}");
        let (card, _) = card_with(&l, "Send to Claude p3");
        let section = card
            .items
            .iter()
            .find(|i| i.texts.iter().any(|t| t.0 == "Send to Claude p3"))
            .unwrap();
        let lines: Vec<&str> = section
            .texts
            .iter()
            .filter(|t| t.3 == theme().fg && t.2 == DIM_PT * l.s)
            .map(|t| t.0.as_str())
            .collect();
        assert!(lines.len() > 2, "wrapped: {lines:?}");
        assert_eq!(lines.join(" "), RENDERED, "the full text, nothing cut");
        assert!(t.contains(&copy::TASKS_CHANGE_NOTE.text.to_string()));
        check_layout(&l);
        // Scrolled to the end, the buttons are inside the viewport, above
        // the bottom controls under it.
        let v = Rect::new(0.0, 100.0, 1080.0, 700.0);
        l.set_viewport(v, 2.0);
        for id in 0..8 {
            drag(
                &mut l,
                80 + id,
                [500.0, v.y + v.h - 20.0],
                [500.0, v.y + 20.0],
            );
            l.tick(Duration::from_secs(5));
        }
        check_layout(&l);
        let send = rect_of(&l, &ListHit::SpecPromptSend);
        assert!(send.y + send.h <= v.y + v.h, "{send:?} in {v:?}");
        assert_eq!(tap(&mut l, send.center()), Some(ListHit::SpecPromptSend));
        // The app's handler: exactly one message, as sent.
        let input = l.change_send("21:40");
        assert_eq!(
            input,
            Some(flankr_companion::Input::SendMessage {
                pane_id: "p3".into(),
                text: RENDERED.into(),
                label: SPEC_PROMPT_LABEL.into(),
            })
        );
        assert_eq!(l.change_send("21:41"), None, "once");
        let t = l.texts();
        assert!(!t.contains(&"Send to Claude p3".to_string()), "closed");
        assert!(
            t.contains(&"Sent \"Propose answers to the open questions\" at 21:40".to_string()),
            "{t:?}"
        );
        check_layout(&l);
    }

    /// Step 5's Done when and 3.4 items 3 and 5: Cancel sends nothing and
    /// closes the section; a note prompt asks for the note with its chip,
    /// and the note goes into the render; a render error shows with
    /// Cancel only; with no agent, no Send.
    #[test]
    fn cancel_sends_nothing_and_a_note_or_an_error_shows_in_the_section() {
        let mut l = rendered_with(RENDERED);
        let cancel = rect_of(&l, &ListHit::SpecPromptCancel);
        assert_eq!(
            tap(&mut l, cancel.center()),
            Some(ListHit::SpecPromptCancel)
        );
        l.change_cancel();
        assert_eq!(l.change_send("21:40"), None, "nothing sent");
        assert!(!l.texts().contains(&"Send to Claude p3".to_string()));
        // A note prompt: the chip, then the note in the render.
        l.change_tapped(A);
        assert_eq!(
            l.change_chosen("p:request-change"),
            ChangeStep::Note("Change to Plan policy agent".into())
        );
        assert_eq!(
            l.note_given("make it shorter"),
            ChangeStep::Render(
                json!({"path": A, "id": "request-change", "note": "make it shorter"})
            )
        );
        // The daemon refuses it: the error, Cancel only.
        l.rendered(Err("the result is 4100 characters, over 4000"));
        assert!(
            l.texts()
                .contains(&"the result is 4100 characters, over 4000".to_string())
        );
        assert!(!l.hits().iter().any(|(_, h)| *h == ListHit::SpecPromptSend));
        assert!(
            l.hits()
                .iter()
                .any(|(_, h)| *h == ListHit::SpecPromptCancel)
        );
        assert_eq!(l.change_send("21:40"), None);
        check_layout(&l);
        // No agent on the plan or the project: its line, no Send.
        let mut l = prompted();
        let mut o = l.overview.clone().unwrap();
        o.plans[0].agents.clear();
        o.plans[1].agents.clear();
        l.set_overview(Some(o), Grouping::ByPlan);
        let mut agents = l.agents.clone();
        agents.retain(|a| a.pane_id == "p4");
        l.set_agents(&agents);
        assert!(project_listed(&l, "/r/flankr"));
        l.change_tapped(A);
        l.change_chosen("p:propose-answers");
        l.rendered(Ok(&json!({"text": "Please.", "chars": 7})));
        assert!(
            l.texts()
                .contains(&copy::TASKS_CHANGE_NO_AGENT.text.to_string()),
            "{:?}",
            l.texts()
        );
        assert!(!l.hits().iter().any(|(_, h)| *h == ListHit::SpecPromptSend));
        assert_eq!(l.change_send("21:40"), None);
        check_layout(&l);
    }

    /// An agent asking `question`, last active at `last`, its session's
    /// pending question asked at `ts`.
    fn asking(pane: &str, question: &str, last: &str, ts: Option<&str>) -> AgentInfo {
        let mut extra = json!({"turn": {"state": "asking", "question": question},
                               "last_activity": last});
        if let Some(ts) = ts {
            extra["session"] =
                json!({"matched": "id", "pending_question": {"text": question, "ts": ts}});
        }
        agent(pane, extra)
    }

    /// A plan row of project `root` with `pane` linked to it.
    fn linked_row(
        path: &str,
        root: &str,
        status: &str,
        updated: &str,
        pane: &str,
    ) -> PolicyPlanGroup {
        let mut v = plan_row(path, root, status, Some(updated));
        v["agents"] = json!([{"pane_id": pane, "linked_by": "pinned"}]);
        serde_json::from_value(v).unwrap()
    }

    /// Plan 20261116_02, the 2026-12-07 08:04 EST amendment, item 1: a
    /// waiting question is an event row with the time it was asked, its
    /// pending question's `ts`, else the agent's last activity.
    #[test]
    fn a_waiting_question_is_an_event_row_with_its_asked_time() {
        let mut l = list();
        let mut agents = l.agents.clone();
        agents[1] = asking(
            "p2",
            "Shall I go on?",
            "2026-11-14T19:59:00Z",
            Some("2026-11-14T14:58:00-05:00"),
        );
        l.set_agents(&agents);
        let t = l.texts();
        assert!(
            t.contains(&"Asked \u{b7} Shall I go on? \u{b7} 14:58".to_string()),
            "{t:?}"
        );
        // Known from its turn only: its last activity.
        agents[1] = asking("p2", "Shall I go on?", "2026-11-14T19:59:00Z", None);
        l.set_agents(&agents);
        assert!(
            l.texts()
                .contains(&"Asked \u{b7} Shall I go on? \u{b7} 19:59".to_string()),
            "{:?}",
            l.texts()
        );
        check_layout(&l);
    }

    /// `list` with a second project, old, whose only activity is q1's
    /// question asked at `ts` on an In implementation plan, q1 last active
    /// at `last`.
    fn with_old_question(ts: &str, last: &str) -> PlanList {
        let mut l = list();
        let mut o = overview();
        o.plans.push(linked_row(
            "OLDQ",
            "/r/old",
            "In implementation",
            "2026-11-01T10:00:00Z",
            "q1",
        ));
        let mut agents = l.agents.clone();
        agents.push(asking("q1", "Ship it?", last, Some(ts)));
        l.set_agents(&agents);
        l.set_overview(Some(o), Grouping::ByPlan);
        l
    }

    /// The 2026-12-07 08:54 EST amendment's Done when, with plan
    /// 20261207_01's 01:57 EST amendment, item 1: a project whose only
    /// activity is a week-old question, its agent last active five days
    /// ago, is inactive and not listed.
    #[test]
    fn a_week_old_question_is_inactive_and_not_listed() {
        let l = with_old_question("2026-11-07T20:00:00Z", "2026-11-09T20:01:00Z");
        assert!(project_listed(&l, "/r/flankr"), "{:?}", l.order);
        assert!(!project_listed(&l, "/r/old"), "{:?}", l.order);
        assert!(!l.texts().contains(&"OLDQ".to_string()));
        assert!(!l.texts().contains(&"Ship it?".to_string()));
        check_layout(&l);
    }

    /// The 08:54 EST amendment's Done when: a project with an agent
    /// working now, linked to no plan, sorts first and is active, above
    /// one whose agent produced a second ago.
    #[test]
    fn a_project_with_an_agent_working_now_sorts_first() {
        let mut l = list();
        let mut o = overview();
        // No task, whose day would put flankr past the present.
        o.plans[0].task = false;
        o.plans.push(
            serde_json::from_value(plan_row(
                "BUSY",
                "/r/busy",
                "In implementation",
                Some("2026-10-01T00:00:00Z"),
            ))
            .unwrap(),
        );
        l.set_overview(Some(o), Grouping::ByPlan);
        let at = |l: &PlanList, k: &str| l.order.iter().position(|x| x == k);
        assert_eq!(at(&l, "project:/r/busy"), None, "quiet: {:?}", l.order);
        let mut agents = l.agents.clone();
        agents.push(agent(
            "b1",
            json!({"cwd": "/r/busy/src", "working": true,
                   "last_activity": "2026-11-01T00:00:00Z"}),
        ));
        l.set_agents(&agents);
        l.tick(RESORT_AFTER);
        let busy = at(&l, "project:/r/busy").expect("active");
        let flankr = at(&l, "project:/r/flankr").unwrap();
        assert!(busy < flankr, "{:?}", l.order);
        assert_eq!(busy, 0, "{:?}", l.order);
        check_layout(&l);
    }

    /// The 08:54 EST amendment's Done when: a question asked yesterday
    /// puts its project above one whose agent was last active an hour
    /// ago.
    #[test]
    fn a_question_asked_yesterday_beats_an_agent_an_hour_ago() {
        let mut l = list();
        let o = PolicyOverview {
            plans: vec![
                serde_json::from_value(plan_row(
                    "HOUR",
                    "/r/hour",
                    "In implementation",
                    Some("2026-10-01T00:00:00Z"),
                ))
                .unwrap(),
                linked_row(
                    "YEST",
                    "/r/yest",
                    "In implementation",
                    "2026-10-01T00:00:00Z",
                    "y1",
                ),
            ],
            ..overview()
        };
        let mut agents = l.agents.clone();
        agents.push(agent(
            "h1",
            json!({"cwd": "/r/hour", "last_activity": "2026-11-14T19:01:00Z"}),
        ));
        // Twenty hours before the wall: with its day, four hours ahead.
        agents.push(asking(
            "y1",
            "Merge?",
            "2026-11-14T00:01:00Z",
            Some("2026-11-14T00:01:00Z"),
        ));
        l.set_agents(&agents);
        l.set_overview(Some(o), Grouping::ByPlan);
        let at = |k: &str| l.order.iter().position(|x| x == k).unwrap();
        assert!(
            at("project:/r/yest") < at("project:/r/hour"),
            "{:?}",
            l.order
        );
        check_layout(&l);
    }

    /// The 08:54 EST amendment's Done when: a swiped card's question loses
    /// its day, and gets it back when the swipe ends. q1's question,
    /// three and a half days old, keeps old active with its day; swiped,
    /// old is not listed; a change of its task's state ends the swipe and
    /// brings it back.
    #[test]
    fn a_swiped_cards_question_loses_its_day_until_the_swipe_ends() {
        let mut l = with_old_question("2026-11-11T08:00:00Z", "2026-11-11T08:00:00Z");
        assert!(project_listed(&l, "/r/old"), "{:?}", l.order);
        l.hide(Hide::Task("docs/design/OLDQ.md".into()));
        assert!(!l.swiped.is_empty());
        l.rebuild();
        assert!(!project_listed(&l, "/r/old"), "{:?}", l.order);
        check_layout(&l);
        // Its task's state changes: the swipe ends, the day comes back.
        let mut o = l.overview.clone().unwrap();
        let i = o
            .plans
            .iter()
            .position(|p| p.path.contains("OLDQ"))
            .unwrap();
        o.plans[i].armed = !o.plans[i].armed;
        l.set_overview(Some(o), Grouping::ByPlan);
        l.tick(RESORT_AFTER);
        assert!(l.swiped.is_empty());
        assert!(project_listed(&l, "/r/old"), "{:?}", l.order);
        check_layout(&l);
    }

    /// The 08:54 EST amendment's Done when: projects with the same score
    /// are ordered by name.
    #[test]
    fn projects_with_the_same_score_are_ordered_by_name() {
        let mut l = list();
        let row = |name: &str| {
            serde_json::from_value::<PolicyPlanGroup>(plan_row(
                name,
                &format!("/r/{name}"),
                "Draft",
                Some("2026-11-14T10:00:00Z"),
            ))
            .unwrap()
        };
        let o = PolicyOverview {
            plans: vec![row("gamma"), row("alpha"), row("beta")],
            ..overview()
        };
        l.set_overview(Some(o), Grouping::ByPlan);
        let at = |k: &str| l.order.iter().position(|x| x == k).unwrap();
        let (alpha, beta, gamma) = (
            at("project:/r/alpha"),
            at("project:/r/beta"),
            at("project:/r/gamma"),
        );
        assert!(alpha < beta && beta < gamma, "{:?}", l.order);
        assert!(gamma < at("rest"), "{:?}", l.order);
    }

    /// The 08:04 EST amendment, item 3: a question asked within three days
    /// is drawn in full, with its buttons.
    #[test]
    fn a_question_within_three_days_is_drawn_in_full() {
        let l = with_old_question("2026-11-12T20:00:00Z", "2026-11-12T20:00:00Z");
        assert!(!l.texts().contains(&"1 question from Claude q1".to_string()));
        for yes in [true, false] {
            assert!(l.hits().iter().any(|(_, h)| *h
                == ListHit::Answer {
                    pane_id: "q1".into(),
                    yes
                }));
        }
        check_layout(&l);
    }

    /// The 08:01 EST amendment, item 2: active projects are ordered by
    /// their newest activity, newest first, ties by name; Not on a plan
    /// stays last.
    #[test]
    fn active_projects_are_ordered_newest_activity_first() {
        let mut l = list();
        let row = |name: &str, updated: &str| {
            let mut v = plan_row(name, &format!("/r/{name}"), "Draft", Some(updated));
            v["task"] = json!(true);
            serde_json::from_value::<PolicyPlanGroup>(v).unwrap()
        };
        let o = PolicyOverview {
            plans: vec![
                row("beta", "2026-11-14T10:00:00Z"),
                row("alpha", "2026-11-14T10:00:00Z"),
                row("zeta", "2026-11-14T12:00:00Z"),
            ],
            ..overview()
        };
        l.set_overview(Some(o), Grouping::ByPlan);
        let at = |k: &str| l.order.iter().position(|x| x == k).unwrap();
        let (zeta, alpha, beta) = (
            at("project:/r/zeta"),
            at("project:/r/alpha"),
            at("project:/r/beta"),
        );
        assert!(zeta < alpha && alpha < beta, "{:?}", l.order);
        assert!(beta < at("rest"), "{:?}", l.order);
    }

    /// The 08:01 EST amendment, item 3, with 08:04 EST's item 3, and the
    /// Done when: a swiped active card goes inactive and stays listed;
    /// its waiting question is the indicator; a swipe on it again does
    /// nothing; and a new event, or its agent's activity after the swipe,
    /// makes it active again. Its project stays active and open: its
    /// agent and plan moved within three days (the 2026-12-07 08:54 EST
    /// amendment, item 3).
    #[test]
    fn a_swiped_card_goes_inactive_until_something_new() {
        let mut l = list();
        let mut o = overview();
        o.plans.push(linked_row(
            "SOLO",
            "/r/solo",
            "Draft",
            "2026-11-14T19:00:00Z",
            "s1",
        ));
        let mut agents = l.agents.clone();
        agents.push(asking("s1", "Go?", "2026-11-14T19:30:00Z", None));
        l.set_agents(&agents);
        l.set_overview(Some(o), Grouping::ByPlan);
        let path = "docs/design/SOLO.md".to_string();
        let at = |l: &PlanList, k: &str| l.order.iter().position(|x| x == k);
        assert!(at(&l, "project:/r/solo").is_some(), "active: {:?}", l.order);
        // The swipe, from its header.
        let r = rect_of(&l, &ListHit::Agent("s1".into()));
        let start = [r.x + 30.0, r.y + 10.0];
        assert_eq!(drag(&mut l, 1, start, [start[0] + 400.0, start[1]]), None);
        assert!(!l.swiped.is_empty());
        assert!(at(&l, "project:/r/solo").is_some(), "{:?}", l.order);
        assert_eq!(l.hidden(), 0, "not hidden");
        check_layout(&l);
        // Listed: behind its disclosure, its question the indicator.
        assert!(
            l.texts().contains(&"1 inactive".to_string()),
            "{:?}",
            l.texts()
        );
        open_inactive(&mut l);
        let t = l.texts();
        assert!(t.contains(&"SOLO".to_string()), "{t:?}");
        assert!(
            t.contains(&"1 question from Claude s1".to_string()),
            "{t:?}"
        );
        assert!(
            !l.hits()
                .iter()
                .any(|(_, h)| matches!(h, ListHit::Answer { pane_id, .. } if pane_id == "s1"))
        );
        check_layout(&l);
        // A swipe on it now does nothing.
        let before = l.swiped.clone();
        l.hide(Hide::Task(path.clone()));
        assert_eq!(l.swiped, before);
        // Its agent active after the swipe: active again.
        let i = agents.iter().position(|a| a.pane_id == "s1").unwrap();
        agents[i].last_activity = Some("2026-11-14T20:05:00Z".into());
        l.set_agents(&agents);
        assert!(at(&l, "project:/r/solo").is_some(), "{:?}", l.order);
        assert!(l.hits().iter().any(|(_, h)| *h
            == ListHit::Answer {
                pane_id: "s1".into(),
                yes: true
            }));
        // Swiped again, later; a new event brings it back.
        l.set_wall(wall("2026-11-14T20:10:00Z"));
        let r = rect_of(&l, &ListHit::Agent("s1".into()));
        let start = [r.x + 30.0, r.y + 10.0];
        drag(&mut l, 2, start, [start[0] + 400.0, start[1]]);
        assert!(!l.swiped.is_empty());
        assert!(l.texts().contains(&"1 inactive".to_string()));
        l.confirm_opened("s1", 50, "git push", "paired:phone", None);
        assert!(l.swiped.is_empty());
        assert!(!l.texts().contains(&"1 inactive".to_string()));
        check_layout(&l);
    }
}
