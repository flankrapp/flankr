//! `flankr tasks [--all] [--json]`
//! (docs/design/20261207_01_TASKS_CLI_AND_MESSAGE_TIMES_PLAN.md, 2.4, as
//! its 2026-12-08 01:57 EST amendment, item 3, narrows it): calls
//! `tasks.list` and prints the active projects, newest first, with what
//! decided each one's place; with `--all`, a line of dashes and the rest.

use std::path::Path;

use futures_util::StreamExt;
use libflankr_proto::common::{HelloParams, methods, protocols};
use libflankr_proto::tasks::{SignalKind, SignalRow, TaskRow, TasksList, TasksListParams};
use libflankr_proto::{Id, Incoming, Request};
use tokio::io::AsyncWriteExt;
use tokio::net::UnixStream;
use tokio_util::codec::{FramedRead, LinesCodec};

use crate::server::conn::MAX_LINE;
use crate::server::tasks::TASKS_LIST;

/// What the daemon can't know, said under the table (2.3 item 4).
pub const UNKNOWN_NOTE: &str = "Swipes, and confirmations the daemon didn't record, are known only to the app; it can rank a project lower.";

/// The line with no active project (the 01:57 EST amendment, item 1).
pub const NOTHING_ACTIVE: &str = "Nothing active in the last 3 days.";

/// Ask the daemon on `socket` and print the answer. Returns the exit
/// code: 1, after printing the error as `flankr ctl` does, when the
/// daemon refuses (an older one answers "method not found").
pub async fn run(socket: &Path, all: bool, json: bool) -> Result<i32, String> {
    let stream = UnixStream::connect(socket).await.map_err(|e| {
        format!(
            "connect {}: {e} (is `flankr serve` running?)",
            socket.display()
        )
    })?;
    let (read, mut write) = stream.into_split();
    let mut lines = FramedRead::new(read, LinesCodec::new_with_max_length(MAX_LINE));
    let hello = Request::new(
        Id::Number(0),
        methods::HELLO,
        HelloParams {
            protocol: protocols::HARNESS.to_string(),
            version: 1,
            client: "tasks".to_string(),
        },
    );
    let request = Request::new(Id::Number(1), TASKS_LIST, TasksListParams { all });
    for line in [
        serde_json::to_string(&hello).map_err(|e| e.to_string())?,
        serde_json::to_string(&request).map_err(|e| e.to_string())?,
    ] {
        write
            .write_all(format!("{line}\n").as_bytes())
            .await
            .map_err(|e| format!("write: {e}"))?;
    }
    while let Some(line) = lines.next().await {
        let line = line.map_err(|e| format!("read: {e}"))?;
        let Ok(Incoming::Response(response)) = serde_json::from_str::<Incoming>(&line) else {
            continue;
        };
        if let Some(error) = response.error {
            println!("{}", serde_json::to_string(&error).unwrap_or_default());
            return Ok(1);
        }
        if response.id != Some(Id::Number(1)) {
            continue;
        }
        let result = response.result.unwrap_or_default();
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(&result).unwrap_or_default()
            );
            return Ok(0);
        }
        let list: TasksList =
            serde_json::from_value(result).map_err(|e| format!("tasks.list's answer: {e}"))?;
        print!("{}", render(&list, all));
        return Ok(0);
    }
    Err("the daemon closed the connection without an answer".to_string())
}

/// The text output: one line per row, the active rows first; with `all`,
/// a line of dashes and then the rest; then [`UNKNOWN_NOTE`].
pub fn render(list: &TasksList, all: bool) -> String {
    let now = crate::sessions::children::rfc3339_secs(&list.at).unwrap_or(0);
    let (active, rest): (Vec<&TaskRow>, Vec<&TaskRow>) = list.rows.iter().partition(|r| r.active);
    let cells = |r: &TaskRow| -> [String; 5] {
        let by = r.decided_by.as_ref();
        [
            r.project.clone(),
            by.map_or("-".to_string(), |s| age(&s.at, now)),
            by.map_or("no signal".to_string(), words),
            by.map_or(String::new(), |s| cut(&s.from, 28)),
            counts(r),
        ]
    };
    let shown: Vec<&TaskRow> = if all {
        active.iter().chain(rest.iter()).copied().collect()
    } else {
        active.clone()
    };
    let table: Vec<[String; 5]> = shown.iter().map(|r| cells(r)).collect();
    let mut widths = [0usize; 4];
    for row in &table {
        for (w, cell) in widths.iter_mut().zip(row.iter()) {
            *w = (*w).max(cell.chars().count());
        }
    }
    let line = |row: &[String; 5]| -> String {
        let mut out = String::new();
        for (w, cell) in widths.iter().zip(row.iter()) {
            out.push_str(cell);
            out.push_str(&" ".repeat(w - cell.chars().count() + 2));
        }
        out.push_str(&row[4]);
        format!("{}\n", out.trim_end())
    };
    let mut out = String::new();
    if active.is_empty() {
        out.push_str(NOTHING_ACTIVE);
        out.push('\n');
    }
    for row in &table[..active.len()] {
        out.push_str(&line(row));
    }
    if all && !rest.is_empty() {
        let label = " older than 3 days";
        let total: usize = widths.iter().map(|w| w + 2).sum::<usize>() + 20;
        out.push_str(&"-".repeat(total.saturating_sub(label.len()).max(10)));
        out.push_str(label);
        out.push('\n');
        for row in &table[active.len()..] {
            out.push_str(&line(row));
        }
    }
    out.push_str(UNKNOWN_NOTE);
    out.push('\n');
    out
}

/// The deciding signal in words (2.4 item 2): a last activity whose time
/// is a file's reads "file written", never as a message.
fn words(s: &SignalRow) -> String {
    let word = match s.kind {
        SignalKind::Working => "working",
        SignalKind::LastActivity => match s.source.as_deref() {
            Some("message") => "last message",
            Some("file") => "file written",
            Some("timer") => "pane timer",
            _ => "last activity",
        },
        SignalKind::PlanUpdated => "plan updated",
        SignalKind::Asked => "asked",
        SignalKind::Task => "task",
        _ => "signal",
    };
    if s.boosted {
        format!("{word} (+1d)")
    } else {
        word.to_string()
    }
}

/// How long ago `at` was, at `now`: `now` within a minute, else `Nm`,
/// `Nh` or `Nd ago`.
fn age(at: &str, now: u64) -> String {
    let Some(at) = crate::sessions::children::rfc3339_secs(at) else {
        return "-".to_string();
    };
    let secs = now.saturating_sub(at);
    match secs {
        0..60 => "now".to_string(),
        60..3_600 => format!("{}m ago", secs / 60),
        3_600..86_400 => format!("{}h ago", secs / 3_600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

fn counts(r: &TaskRow) -> String {
    let n = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
    let mut out = vec![n(r.agents, "agent", "agents"), n(r.plans, "plan", "plans")];
    if r.waiting > 0 {
        out.push(format!("{} waiting", r.waiting));
    }
    if !r.listed {
        out.push("no plan".to_string());
    }
    out.join("  ")
}

/// `text` cut to `max` characters, its start kept and "…" last.
fn cut(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max - 1).collect();
    format!("{kept}…")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn list() -> TasksList {
        serde_json::from_value(json!({
            "at": "2026-12-08T00:00:00Z",
            "rows": [
                {"project": "flankr", "root": "/w/flankr", "score": "2026-12-08T00:00:00Z",
                 "active": true, "listed": true, "agents": 7, "plans": 3, "waiting": 0,
                 "decided_by": {"kind": "working", "at": "2026-12-08T00:00:00Z",
                                "boosted": false, "from": "w0:p1"}},
                {"project": "rules", "root": "/w/rules", "score": "2026-12-08T22:00:00Z",
                 "active": true, "listed": true, "agents": 2, "plans": 1, "waiting": 1,
                 "decided_by": {"kind": "asked", "at": "2026-12-07T22:00:00Z",
                                "boosted": true, "from": "w1:p2"}},
                {"project": "libhardline", "root": "/w/libhardline", "score": "2026-12-03T00:00:00Z",
                 "active": false, "listed": true, "agents": 4, "plans": 0, "waiting": 0,
                 "decided_by": {"kind": "last_activity", "at": "2026-12-03T00:00:00Z",
                                "boosted": false, "from": "w2:p1", "source": "file"}},
                {"project": "loose", "root": "/w/loose", "active": false, "listed": false,
                 "agents": 1, "plans": 0, "waiting": 0},
            ],
        }))
        .unwrap()
    }

    #[test]
    fn the_text_lists_the_active_rows() {
        let text = render(&list(), false);
        assert_eq!(
            text,
            "flankr  now     working      w0:p1  7 agents  3 plans\n\
             rules   2h ago  asked (+1d)  w1:p2  2 agents  1 plan  1 waiting\n"
                .to_string()
                + UNKNOWN_NOTE
                + "\n",
            "{text}"
        );
    }

    #[test]
    fn all_adds_a_line_of_dashes_and_the_rest() {
        let text = render(&list(), true);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 6, "{text}");
        assert!(lines[2].starts_with("---") && lines[2].ends_with(" older than 3 days"));
        assert!(
            lines[3].starts_with("libhardline  5d ago  file written  w2:p1"),
            "{text}"
        );
        assert!(
            lines[4].starts_with("loose        -       no signal "),
            "{text}"
        );
        assert!(lines[4].ends_with("1 agent  0 plans  no plan"), "{text}");
    }

    #[test]
    fn nothing_active_says_so() {
        let empty = TasksList {
            at: "2026-12-08T00:00:00Z".to_string(),
            rows: Vec::new(),
        };
        assert_eq!(
            render(&empty, false),
            format!("{NOTHING_ACTIVE}\n{UNKNOWN_NOTE}\n")
        );
    }
}
