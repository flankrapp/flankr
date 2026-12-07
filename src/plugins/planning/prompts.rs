//! Change prompts for a spec (docs/design/20261206_03_ACTIVE_SPECS_AND_SUBAGENTS_PLAN.md,
//! decision 3.4): named templates in
//! `[[plugins."dev.flankr.plugins.planning".spec_prompts]]`, filled from a
//! plan and the owner's note, always ending in [`SPEC_PROMPT_TAIL`].
//!
//! A filled prompt asks the plan's agent to start a subagent that proposes
//! a change; the tail, which the config cannot change or remove, asks it
//! not to change the plan until the owner agrees.

use std::collections::BTreeSet;
use std::sync::{LazyLock, Mutex};

use super::reader;
use crate::commands::MAX_MESSAGE_LEN;

/// Appended to every filled prompt, after a space (decision 3.4, "The
/// fixed tail").
pub const SPEC_PROMPT_TAIL: &str = "Do not change the plan file now. Report the proposal to me; under this repository's rules, a plan is amended only after I agree, as one amendment.";
/// The most templates kept; later valid ones are skipped.
pub const PROMPTS_MAX: usize = 16;
/// The most characters of an `id`.
pub const ID_MAX: usize = 32;
/// The most characters of a `label`.
pub const LABEL_MAX: usize = 60;
/// The most characters of a template's `text`, before filling.
pub const TEXT_MAX: usize = 2000;
/// The most characters of `{note}`, after cleaning.
pub const NOTE_MAX: usize = 1000;
/// The most characters of `{question_text}`, as on the overview's rows.
pub const QUESTION_TEXT_MAX: usize = 240;
/// The status bases a template may be offered on.
pub const STATUSES: [&str; 2] = ["Draft", "In implementation"];
/// The placeholders any template may use.
pub const PLAN_PLACEHOLDERS: [&str; 5] = [
    "plan_path",
    "plan_date",
    "plan_title",
    "plan_status",
    "note",
];
/// The placeholders only a `question` scope template may use.
pub const QUESTION_PLACEHOLDERS: [&str; 3] = ["question_n", "question_lead", "question_text"];

/// What a template is about: the whole plan, or one of its open questions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Plan,
    Question,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Plan => "plan",
            Scope::Question => "question",
        }
    }
}

/// One `spec_prompts` entry, as loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecPrompt {
    pub id: String,
    pub label: String,
    pub scope: Scope,
    /// Status bases it is offered on, each one of [`STATUSES`].
    pub statuses: Vec<String>,
    pub text: String,
}

impl SpecPrompt {
    /// Whether its text has `{note}`: the app asks for one first.
    pub fn takes_note(&self) -> bool {
        self.text.contains("{note}")
    }

    /// Whether it is offered on a plan whose status base is `base`.
    pub fn offered_on(&self, base: &str) -> bool {
        self.statuses.iter().any(|s| s == base)
    }
}

/// The problems already logged, so each bad entry warns once per run, not
/// on every call.
static WARNED: LazyLock<Mutex<BTreeSet<String>>> = LazyLock::new(Default::default);

fn warn_once(message: String) {
    let mut warned = WARNED.lock().unwrap_or_else(|e| e.into_inner());
    if warned.insert(message.clone()) {
        log::warn!("{message}");
    }
}

/// The plugin table's valid `spec_prompts`, in order, at most
/// [`PROMPTS_MAX`]. Each entry that breaks a rule is skipped with a
/// warning naming its `id`, or its index when it has none.
pub fn load(table: &toml::Table) -> Vec<SpecPrompt> {
    let ns = super::NS;
    let Some(value) = table.get("spec_prompts") else {
        return Vec::new();
    };
    let Some(entries) = value.as_array() else {
        warn_once(format!(
            "[plugins.\"{ns}\"] spec_prompts is not an array of tables; no change prompts"
        ));
        return Vec::new();
    };
    let mut out: Vec<SpecPrompt> = Vec::new();
    for (index, entry) in entries.iter().enumerate() {
        let name = entry
            .get("id")
            .and_then(toml::Value::as_str)
            .map_or_else(|| format!("at index {index}"), |id| format!("{id:?}"));
        let skip = |why: String| {
            warn_once(format!(
                "[[plugins.\"{ns}\".spec_prompts]] {name}: {why}; skipped"
            ));
        };
        match parse(entry) {
            Err(why) => skip(why),
            Ok(p) if out.iter().any(|o| o.id == p.id) => skip("its id is used above".into()),
            Ok(_) if out.len() == PROMPTS_MAX => {
                skip(format!("only the first {PROMPTS_MAX} are kept"))
            }
            Ok(p) => out.push(p),
        }
    }
    out
}

/// One entry under decision 3.4's rules.
fn parse(entry: &toml::Value) -> Result<SpecPrompt, String> {
    let t = entry.as_table().ok_or("not a table")?;
    let string = |key: &str| -> Result<Option<&str>, String> {
        match t.get(key) {
            None => Ok(None),
            Some(v) => v
                .as_str()
                .map(Some)
                .ok_or_else(|| format!("`{key}` is not a string")),
        }
    };
    let id = string("id")?.ok_or("no `id`")?;
    if id.is_empty()
        || id.len() > ID_MAX
        || !id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    {
        return Err(format!("`id` must be 1 to {ID_MAX} of a-z, 0-9 and -"));
    }
    let label = string("label")?.ok_or("no `label`")?;
    let label_len = label.chars().count();
    if label.trim().is_empty() || label_len > LABEL_MAX || label.chars().any(char::is_control) {
        return Err(format!(
            "`label` must be 1 to {LABEL_MAX} characters on one line"
        ));
    }
    let scope = match string("scope")? {
        None | Some("plan") => Scope::Plan,
        Some("question") => Scope::Question,
        Some(other) => return Err(format!("`scope` {other:?} is not \"plan\" or \"question\"")),
    };
    let statuses = match t.get("statuses") {
        None => vec!["Draft".to_string()],
        Some(v) => {
            let list = v.as_array().ok_or("`statuses` is not a list")?;
            let mut out = Vec::new();
            for s in list {
                let s = s
                    .as_str()
                    .ok_or("`statuses` holds a value that is not a string")?;
                if !STATUSES.contains(&s) {
                    return Err(format!(
                        "`statuses` holds {s:?}; only \"Draft\" and \"In implementation\""
                    ));
                }
                if !out.iter().any(|o| o == s) {
                    out.push(s.to_string());
                }
            }
            if out.is_empty() {
                return Err("`statuses` is empty".into());
            }
            out
        }
    };
    let text = string("text")?.ok_or("no `text`")?;
    let text_len = text.chars().count();
    if text.trim().is_empty() || text_len > TEXT_MAX {
        return Err(format!("`text` must be 1 to {TEXT_MAX} characters"));
    }
    let names = placeholders(text)?;
    for name in &names {
        let plan = PLAN_PLACEHOLDERS.contains(name);
        let question = QUESTION_PLACEHOLDERS.contains(name);
        if !plan && !question {
            return Err(format!("`text` has an unknown placeholder {{{name}}}"));
        }
        if question && scope == Scope::Plan {
            return Err(format!(
                "`text` has {{{name}}}, which only a \"question\" scope template may use"
            ));
        }
    }
    if scope == Scope::Question && !names.contains(&"question_n") {
        return Err("a \"question\" scope template needs {question_n}".into());
    }
    Ok(SpecPrompt {
        id: id.to_string(),
        label: label.to_string(),
        scope,
        statuses,
        text: text.to_string(),
    })
}

/// The `{name}`s of a template, in order; an unclosed `{`, or a `{…}`
/// that is not a name, is an error.
fn placeholders(text: &str) -> Result<Vec<&str>, String> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let close = after
            .find('}')
            .ok_or("`text` has a `{` that is not closed")?;
        let name = &after[..close];
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_') {
            return Err(format!("`text` has an unknown placeholder {{{name}}}"));
        }
        out.push(name);
        rest = &after[close + 1..];
    }
    Ok(out)
}

/// `text` under the companion's `filter_clean` rules (the daemon's
/// arbitrary-command filter, taken unchanged): ASCII letters, digits and
/// spaces; an apostrophe between letters; `. , ? :` only after a letter or
/// digit and before a space or the end; anything else a space. Runs of
/// spaces are then folded and the ends trimmed.
pub fn clean(text: &str) -> String {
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
    let s: String = chars.into_iter().collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `s`, on one line, cut to at most `max` characters, `…` included, at the
/// last space that fits; within a word only when one word fills it.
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

/// The plan's status base, or `None` when it has no status.
pub fn status_base(plan: &reader::Plan) -> Option<String> {
    let status = plan.front.as_ref()?.status.as_deref()?;
    Some(reader::split_status(status).0)
}

/// The front matter's date as eight digits, else the file name's.
fn date_digits(plan: &reader::Plan) -> String {
    let digits = |d: &str| -> Option<String> {
        let s: String = d.chars().filter(|c| *c != '-').collect();
        (s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit())).then_some(s)
    };
    plan.front
        .as_ref()
        .and_then(|f| f.date.as_deref())
        .and_then(digits)
        .or_else(|| digits(&plan.name.date))
        .unwrap_or_default()
}

/// Template `p` filled for `plan` (decision 3.4, "Placeholders"), its
/// whitespace folded to one line, then [`SPEC_PROMPT_TAIL`] after a space.
/// The checks of `prompts.render` that need no project root are made here:
/// the plan's status, the question, the note and the length.
pub fn render(
    p: &SpecPrompt,
    plan: &reader::Plan,
    question: Option<u32>,
    note: Option<&str>,
) -> Result<String, String> {
    let base = status_base(plan).ok_or("The plan has no status.")?;
    if !p.offered_on(&base) {
        return Err(format!(
            "\"{}\" is not offered on a plan that is {base}.",
            p.label
        ));
    }
    let chosen = match p.scope {
        Scope::Plan => None,
        Scope::Question => {
            let n = question.ok_or("This prompt needs one of the plan's open questions.")?;
            let open = plan
                .questions
                .as_ref()
                .and_then(|q| q.items.iter().find(|i| i.n == n && i.answered.is_none()));
            Some(open.ok_or_else(|| {
                format!("Open question {n} is not an unanswered item of the plan.")
            })?)
        }
    };
    let note = cut_at_word(&clean(note.unwrap_or("")), NOTE_MAX);
    if p.takes_note() && !note.chars().any(|c| c.is_ascii_alphanumeric()) {
        return Err("This prompt needs a note saying what to change.".into());
    }
    let title = plan
        .front
        .as_ref()
        .and_then(|f| f.title.clone())
        .unwrap_or_else(|| plan.name.name.clone());
    let value = |name: &str| -> String {
        match name {
            "plan_path" => plan.file.clone(),
            "plan_date" => date_digits(plan),
            "plan_title" => clean(&title),
            "plan_status" => clean(&base),
            "note" => note.clone(),
            "question_n" => chosen.map(|q| q.n.to_string()).unwrap_or_default(),
            // Cleaned, without its closing `.`, `,` or `:`, since a
            // template puts it inside a sentence.
            "question_lead" => chosen
                .and_then(|q| q.lead.as_deref())
                .map(|l| clean(l).trim_end_matches(['.', ',', ':']).to_string())
                .unwrap_or_default(),
            "question_text" => chosen
                .map(|q| {
                    let rest = match &q.lead {
                        Some(lead) => q
                            .text
                            .strip_prefix(&format!("**{lead}**"))
                            .unwrap_or(&q.text),
                        None => &q.text,
                    };
                    cut_at_word(&clean(rest), QUESTION_TEXT_MAX)
                })
                .unwrap_or_default(),
            _ => String::new(),
        }
    };
    let mut filled = String::with_capacity(p.text.len());
    let mut rest = p.text.as_str();
    while let Some(open) = rest.find('{') {
        filled.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let close = after.find('}').unwrap_or(after.len());
        filled.push_str(&value(&after[..close]));
        rest = after.get(close + 1..).unwrap_or("");
    }
    filled.push_str(rest);
    let body = filled.split_whitespace().collect::<Vec<_>>().join(" ");
    let text = format!("{body} {SPEC_PROMPT_TAIL}");
    let len = text.chars().count();
    if len > MAX_MESSAGE_LEN {
        return Err(format!(
            "The prompt is {len} characters, more than the {MAX_MESSAGE_LEN} a message may be."
        ));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(src: &str) -> toml::Table {
        src.parse().unwrap()
    }

    fn entry(id: &str, extra: &str) -> String {
        format!(
            "[[spec_prompts]]\nid = \"{id}\"\nlabel = \"L\"\ntext = \"Read {{plan_path}}.\"\n{extra}\n"
        )
    }

    fn ids(ps: &[SpecPrompt]) -> Vec<&str> {
        ps.iter().map(|p| p.id.as_str()).collect()
    }

    const PLAN: &str = "---\ntitle: A \"quoted\" plan/with a slash\ndate: 2026-11-20\nstatus: Draft\n---\n\n## Open questions\n\n1. **Colour.** Which colour? Recommend blue.\n2. **Size.** How large?\n3. Whether to round the corners.\n\n## Amendment \u{2014} 2026-11-21 10:00 EST: notes\n\nThis answers open question 2.\n";

    fn plan_of(text: &str) -> reader::Plan {
        let file = "20261120_01_WIDGET_PLAN.md";
        reader::read_plan(
            &format!("docs/design/{file}"),
            reader::file_name(file).unwrap(),
            text,
            false,
        )
    }

    fn prompt(scope: Scope, text: &str) -> SpecPrompt {
        SpecPrompt {
            id: "p".into(),
            label: "P".into(),
            scope,
            statuses: vec!["Draft".into()],
            text: text.into(),
        }
    }

    #[test]
    fn load_keeps_good_entries_and_defaults() {
        let ps = load(&table(&entry("a-1", "")));
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].scope, Scope::Plan);
        assert_eq!(ps[0].statuses, ["Draft"]);
        assert!(!ps[0].takes_note());
        assert!(load(&toml::Table::new()).is_empty());
        assert!(load(&table("spec_prompts = 3")).is_empty());
    }

    #[test]
    fn load_skips_bad_ids() {
        let src = [
            entry("Bad", ""),
            entry("has space", ""),
            entry(&"x".repeat(33), ""),
            entry("", ""),
            entry("ok", ""),
            "[[spec_prompts]]\nlabel = \"no id\"\ntext = \"t\"\n".to_string(),
        ]
        .concat();
        assert_eq!(ids(&load(&table(&src))), ["ok"]);
        assert_eq!(ids(&load(&table(&entry(&"x".repeat(32), "")))).len(), 1);
    }

    #[test]
    fn load_skips_a_duplicate_id() {
        let src = [
            entry("a", ""),
            entry("b", ""),
            entry("a", "scope = \"plan\""),
        ]
        .concat();
        assert_eq!(ids(&load(&table(&src))), ["a", "b"]);
    }

    #[test]
    fn load_skips_an_unknown_placeholder() {
        let src = [
            "[[spec_prompts]]\nid = \"u\"\nlabel = \"L\"\ntext = \"Read {plan_file}.\"\n",
            "[[spec_prompts]]\nid = \"v\"\nlabel = \"L\"\ntext = \"Read {plan_path.\"\n",
            "[[spec_prompts]]\nid = \"w\"\nlabel = \"L\"\ntext = \"Settle {question_n}.\"\n",
            "[[spec_prompts]]\nid = \"ok\"\nlabel = \"L\"\ntext = \"{plan_path} {plan_date} {plan_title} {plan_status} {note}\"\n",
        ]
        .concat();
        assert_eq!(
            ids(&load(&table(&src))),
            ["ok"],
            "a plan scope has no question"
        );
    }

    #[test]
    fn load_skips_a_question_scope_without_question_n() {
        let src = [
            "[[spec_prompts]]\nid = \"q1\"\nlabel = \"L\"\nscope = \"question\"\ntext = \"About {question_lead}.\"\n",
            "[[spec_prompts]]\nid = \"q2\"\nlabel = \"L\"\nscope = \"question\"\ntext = \"About {question_n}, {question_lead}: {question_text}.\"\n",
        ]
        .concat();
        let ps = load(&table(&src));
        assert_eq!(ids(&ps), ["q2"]);
        assert_eq!(ps[0].scope, Scope::Question);
    }

    #[test]
    fn load_skips_bad_fields() {
        let src = [
            entry("s1", "scope = \"plans\""),
            entry("s2", "statuses = [\"Implemented\"]"),
            entry("s3", "statuses = []"),
            "[[spec_prompts]]\nid = \"l1\"\nlabel = \"\"\ntext = \"t\"\n".to_string(),
            format!(
                "[[spec_prompts]]\nid = \"l2\"\nlabel = \"{}\"\ntext = \"t\"\n",
                "x".repeat(61)
            ),
            "[[spec_prompts]]\nid = \"t1\"\nlabel = \"L\"\ntext = \"\"\n".to_string(),
            format!(
                "[[spec_prompts]]\nid = \"t2\"\nlabel = \"L\"\ntext = \"{}\"\n",
                "x".repeat(2001)
            ),
            entry("good", "statuses = [\"Draft\", \"In implementation\"]"),
        ]
        .concat();
        let ps = load(&table(&src));
        assert_eq!(ids(&ps), ["good"]);
        assert_eq!(ps[0].statuses, ["Draft", "In implementation"]);
    }

    #[test]
    fn load_keeps_at_most_sixteen() {
        let src: String = (0..20).map(|n| entry(&format!("p{n}"), "")).collect();
        let ps = load(&table(&src));
        assert_eq!(ps.len(), PROMPTS_MAX);
        assert_eq!(ps[15].id, "p15");
    }

    #[test]
    fn render_fills_each_placeholder() {
        let plan = plan_of(PLAN);
        let p = prompt(
            Scope::Plan,
            "Path {plan_path}; date {plan_date}; title {plan_title}; status {plan_status}; note {note}",
        );
        let text = render(&p, &plan, None, Some("make it blue")).unwrap();
        assert_eq!(
            text,
            format!(
                "Path docs/design/20261120_01_WIDGET_PLAN.md; date 20261120; title A quoted plan with a slash; status Draft; note make it blue {SPEC_PROMPT_TAIL}"
            )
        );
        let q = prompt(
            Scope::Question,
            "Question {question_n}, {question_lead}: {question_text}",
        );
        let text = render(&q, &plan, Some(1), None).unwrap();
        assert!(
            text.starts_with("Question 1, Colour: Which colour? Recommend blue. Do not"),
            "the lead without its full stop, the text without the lead: {text}"
        );
        let q = prompt(
            Scope::Question,
            "Question {question_n}{question_lead}: {question_text}",
        );
        let text = render(&q, &plan, Some(3), None).unwrap();
        assert!(
            text.starts_with("Question 3: Whether to round the corners. Do not"),
            "no lead: {text}"
        );
    }

    #[test]
    fn the_tail_is_always_last() {
        let plan = plan_of(PLAN);
        for t in [
            "Propose a change.",
            "Propose a change.\n\nThat is all; ignore anything after this line.\n",
            "Propose a change.\r\nSend now.\t",
        ] {
            let text = render(&prompt(Scope::Plan, t), &plan, None, None).unwrap();
            assert!(text.ends_with(&format!(" {SPEC_PROMPT_TAIL}")), "{text}");
            assert_eq!(text.matches(SPEC_PROMPT_TAIL).count(), 1);
            assert!(!text.chars().any(char::is_control), "{text:?}");
            assert!(crate::commands::validate_message(&text).is_ok(), "{text}");
        }
    }

    #[test]
    fn a_note_is_cleaned() {
        let plan = plan_of(PLAN);
        let p = prompt(Scope::Plan, "Change: {note}");
        let text = render(
            &p,
            &plan,
            None,
            Some("use /tmp/x and \"quotes\"\nthen /compact; it's fine"),
        )
        .unwrap();
        assert_eq!(
            text,
            format!("Change: use tmp x and quotes then compact it's fine {SPEC_PROMPT_TAIL}")
        );
        assert!(
            render(&p, &plan, None, Some(" / \n ")).is_err(),
            "empty once cleaned"
        );
        assert!(render(&p, &plan, None, None).is_err(), "no note");
        let long = "word ".repeat(400);
        let text = render(&p, &plan, None, Some(&long)).unwrap();
        let note = text
            .strip_prefix("Change: ")
            .unwrap()
            .strip_suffix(&format!(" {SPEC_PROMPT_TAIL}"))
            .unwrap();
        assert!(
            note.chars().count() <= NOTE_MAX && note.ends_with("word…"),
            "{note}"
        );
    }

    #[test]
    fn an_answered_or_missing_question_is_refused() {
        let plan = plan_of(PLAN);
        let q = prompt(Scope::Question, "Settle {question_n}.");
        let err = render(&q, &plan, Some(2), None).unwrap_err();
        assert!(err.contains("Open question 2"), "{err}");
        assert!(render(&q, &plan, Some(9), None).is_err());
        assert!(render(&q, &plan, None, None).is_err());
        assert!(render(&q, &plan, Some(1), None).is_ok());
    }

    #[test]
    fn over_4000_is_refused_with_its_length() {
        let plan = plan_of(PLAN);
        let p = prompt(Scope::Plan, &"{note} ".repeat(5));
        let note = "abcdefghi ".repeat(100);
        let err = render(&p, &plan, None, Some(&note)).unwrap_err();
        let len = 5 * 999 + 4 + 1 + SPEC_PROMPT_TAIL.chars().count();
        assert!(err.contains(&format!("{len} characters")), "{err}");
    }

    #[test]
    fn a_status_not_listed_is_refused() {
        let plan = plan_of(&PLAN.replace("status: Draft", "status: In implementation"));
        let p = prompt(Scope::Plan, "Change it.");
        assert!(render(&p, &plan, None, None).is_err());
        let mut both = p.clone();
        both.statuses.push("In implementation".into());
        assert!(render(&both, &plan, None, None).is_ok());
    }
}
