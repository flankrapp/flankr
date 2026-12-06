//! A small client of libflankr's own
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, decision 14 and
//! the 2026-12-05 19:11 EST amendment): a [`Session`] of its own on
//! [`Core`], driven by [`drive`] on the `tokio` runtime. It says `hello`,
//! prints the plugins `hello` lists and the agents with their status
//! (`agents.list`), and with `--plugin` calls one plugin method and prints
//! its result.
//!
//! ```text
//! cargo run -p libflankr --features tokio --example agents -- [--keys <dir>]
//!     [--socket <path>] [--watch] [--plugin <ns> <method> <params JSON>]
//! ```
//!
//! `--keys` is the key folder the companion's `examples/text.rs` uses
//! (default `~/.config/flankr-companion/`): with a remote paired there, it
//! connects to that remote; without one, to the daemon's local socket
//! (`--socket`, default `~/.config/flankr/flankr.sock`). `--watch` keeps
//! running, listing the agents again whenever one's status changes.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use libflankr::core::{Core, CoreEvent, Routed};
use libflankr::keys::{FileKeyStore, KeyStore, RemoteId};
use libflankr::libflankr_proto::Incoming;
use libflankr::libflankr_proto::common::{self, AgentInfo, AgentsListResult, methods};
use libflankr::libflankr_proto::companion::{PluginCall, PluginResult};
use libflankr::net::{Net, NetConfig, NetEvent, PAIRING_WINDOW, Route, Session};
use libflankr::runtime::Tokio;
use libflankr::terminal::Terminals;
use libflankr::{Output, drive};

const USAGE: &str = "usage: agents [--keys <dir>] [--socket <path>] [--watch] \
     [--plugin <ns> <method> <params JSON>]";

/// How long to wait for the answers, without `--watch`.
const TIMEOUT: Duration = Duration::from_secs(15);

/// What the session asks the daemon, as [`Core`] tags it.
#[derive(Debug)]
enum Tag {
    List,
    Unpair(RemoteId),
}

/// What the session tells the app.
#[derive(Debug)]
enum Said {
    Net(NetEvent),
    Connected(String),
    Disconnected(u32),
    Plugins(Vec<String>),
    Agents(Vec<AgentInfo>),
    PluginResult(PluginResult),
    Error(String),
}

impl From<NetEvent> for Said {
    fn from(event: NetEvent) -> Said {
        Said::Net(event)
    }
}

/// One connection's session: [`Core`] does `hello`, the pings and the
/// plugin call; this lists the agents.
struct Agents {
    core: Core<Tag>,
    session_id: Option<String>,
    /// `hello` was answered on the open connection.
    online: bool,
    background: bool,
    now: Duration,
    /// The plugin call to make once connected, once.
    call: Option<PluginCall>,
}

impl Agents {
    /// `Core`'s outputs, as this session carries them out.
    fn core(&mut self, outs: Vec<Output<CoreEvent>>) -> Vec<Output<Said>> {
        let mut said = Vec::new();
        for out in outs {
            let event = match out {
                Output::Event(event) => event,
                Output::Send(r) => {
                    said.push(Output::Send(r));
                    continue;
                }
                Output::Notify(n) => {
                    said.push(Output::Notify(n));
                    continue;
                }
                Output::Close(why) => {
                    said.push(Output::Close(why));
                    continue;
                }
                Output::Reconnect => {
                    said.push(Output::Reconnect);
                    continue;
                }
                Output::Remove { id, daemon } => {
                    said.push(Output::Remove { id, daemon });
                    continue;
                }
            };
            match event {
                CoreEvent::Hello(hello) => {
                    self.online = true;
                    self.session_id = hello.session_id.clone();
                    said.push(Output::Event(Said::Connected(hello.server.clone())));
                    let plugins = self.core.plugins().iter();
                    let plugins = plugins.map(|p| format!("{} ({})", p.ns, p.name));
                    said.push(Output::Event(Said::Plugins(plugins.collect())));
                }
                CoreEvent::Ready => {
                    let list = self
                        .core
                        .request(methods::AGENTS_LIST, common::Empty {}, Tag::List);
                    said.push(Output::Send(list));
                    if let Some(call) = self.call.take() {
                        match self.core.plugin_call(call) {
                            Ok(request) => said.push(Output::Send(request)),
                            Err(events) => {
                                let events = events.into_iter().map(Output::Event).collect();
                                said.extend(self.core(events));
                            }
                        }
                    }
                }
                CoreEvent::HelloRefused(e) => said.push(Output::Close(e.message)),
                CoreEvent::HelloUnreadable(why) => said.push(Output::Close(why)),
                CoreEvent::PluginResult(r) => said.push(Output::Event(Said::PluginResult(r))),
                CoreEvent::Error(e) => said.push(Output::Event(Said::Error(e))),
                _ => {}
            }
        }
        said
    }
}

impl Session for Agents {
    /// This client has no inputs of its own: `drive` only needs a stream
    /// that ends when it should stop.
    type Input = ();
    type Event = Said;
    /// The plugin call to make, if any.
    type Config = Option<PluginCall>;

    fn new(client: &str, call: &Self::Config, terminals: Arc<Terminals>, _: PathBuf) -> Self {
        Agents {
            core: Core::new(client, terminals),
            session_id: None,
            online: false,
            background: false,
            now: Duration::ZERO,
            call: call.clone(),
        }
    }

    fn route(input: ()) -> Route<()> {
        Route::Active(input)
    }

    fn refuse_inactive(_: &()) -> Option<Vec<Said>> {
        None
    }

    fn in_background(_: RemoteId, event: Said) -> Said {
        event
    }

    fn input(&mut self, _: ()) -> Vec<Output<Said>> {
        Vec::new()
    }

    fn tick(&mut self, now: Duration) -> Vec<Output<Said>> {
        self.now = now;
        let outs = self.core.tick(now, self.background);
        self.core(outs)
    }

    fn background(&mut self, on: bool) -> Vec<Output<Said>> {
        self.background = on;
        Vec::new()
    }

    /// Asks the daemon to forget this device, or forgets it here only
    /// while offline.
    fn remove(&mut self, id: RemoteId) -> Vec<Output<Said>> {
        if self.online() {
            let params = common::LinkUnpairParams {};
            vec![Output::Send(self.core.request(
                methods::LINK_UNPAIR,
                params,
                Tag::Unpair(id),
            ))]
        } else {
            vec![Output::Remove { id, daemon: false }]
        }
    }

    fn connected(&mut self) -> Vec<Output<Said>> {
        self.online = false;
        self.core.connected(self.now);
        let hello = self.core.hello_request(self.session_id.as_deref());
        vec![Output::Send(hello)]
    }

    fn disconnected(&mut self, retry_in_ms: u32) -> Vec<Output<Said>> {
        self.online = false;
        let outs = self.core.disconnected();
        let mut said = self.core(outs);
        said.push(Output::Event(Said::Disconnected(retry_in_ms)));
        said
    }

    fn incoming(&mut self, message: Incoming) -> Vec<Output<Said>> {
        match self.core.incoming(message) {
            Routed::Handled(outs) => self.core(outs),
            Routed::Reply {
                tag: Tag::List,
                result,
            } => {
                let listed = match result {
                    Ok(v) => {
                        serde_json::from_value::<AgentsListResult>(v).map_err(|e| e.to_string())
                    }
                    Err(e) => Err(e.message),
                };
                vec![Output::Event(match listed {
                    Ok(list) => Said::Agents(list.agents),
                    Err(e) => Said::Error(format!("agents.list: {e}")),
                })]
            }
            Routed::Reply {
                tag: Tag::Unpair(id),
                result,
            } => {
                vec![Output::Remove {
                    id,
                    daemon: result.is_ok(),
                }]
            }
            Routed::Notification(n) if n.method == methods::AGENT_STATUS_CHANGED => {
                let list = self
                    .core
                    .request(methods::AGENTS_LIST, common::Empty {}, Tag::List);
                vec![Output::Send(list)]
            }
            Routed::Notification(_) => Vec::new(),
        }
    }

    fn terminal_frame(&mut self, frame: &[u8]) -> Vec<Output<Said>> {
        let outs = self.core.terminal_frame(frame);
        self.core(outs)
    }

    fn binary(&mut self, bytes: &[u8]) -> Vec<Output<Said>> {
        let outs = self.core.binary(bytes);
        self.core(outs)
    }

    fn binary_written(&mut self, transfer: u32) -> Vec<Output<Said>> {
        let outs = self.core.binary_written(transfer);
        self.core(outs)
    }

    fn take_binary(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
        self.core.take_binary()
    }

    fn terminals(&self) -> &Arc<Terminals> {
        self.core.terminals()
    }

    fn trade_terminals(&mut self, other: &mut Self) {
        self.core.trade_terminals(&mut other.core);
    }

    fn online(&self) -> bool {
        self.online
    }

    fn session_id(&self) -> Option<&str> {
        self.session_id.as_deref()
    }

    fn set_session_id(&mut self, session_id: Option<String>) {
        self.session_id = session_id;
    }
}

/// What the command line asks.
struct Args {
    keys: PathBuf,
    socket: PathBuf,
    watch: bool,
    call: Option<PluginCall>,
}

fn args() -> Args {
    let home = PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into()));
    let mut parsed = Args {
        keys: FileKeyStore::default_dir(),
        socket: home.join(".config/flankr/flankr.sock"),
        watch: false,
        call: None,
    };
    let mut args = std::env::args().skip(1);
    let value = |args: &mut std::iter::Skip<std::env::Args>| {
        args.next().unwrap_or_else(|| {
            eprintln!("{USAGE}");
            std::process::exit(2)
        })
    };
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--keys" => parsed.keys = value(&mut args).into(),
            "--socket" => parsed.socket = value(&mut args).into(),
            "--watch" => parsed.watch = true,
            "--plugin" => {
                let (ns, method, params) = (value(&mut args), value(&mut args), value(&mut args));
                let params = serde_json::from_str(&params).unwrap_or_else(|e| {
                    eprintln!("--plugin: the params are not JSON: {e}");
                    std::process::exit(2)
                });
                parsed.call = Some(PluginCall {
                    ns,
                    id: Some(1),
                    method,
                    params,
                    session: None,
                });
            }
            _ => {
                eprintln!("{USAGE}");
                std::process::exit(2);
            }
        }
    }
    parsed
}

/// Runs the client until it has printed what it was asked for (or, with
/// `watch`, until the end), giving each line to `print`.
async fn run(
    config: NetConfig,
    keys: Box<dyn KeyStore>,
    call: Option<PluginCall>,
    watch: bool,
    mut print: impl FnMut(String),
) {
    let mut waiting_for_call = call.is_some();
    let net = Net::<Agents>::new(config, call, keys);
    // drive ends when its inputs do: when the sender is dropped.
    let (inputs, stop) = async_channel::unbounded::<()>();
    let mut inputs = Some(inputs);
    let mut listed = false;
    drive(net, &Tokio::new(), stop, |said| {
        match said {
            Said::Connected(server) => print(format!("connected to {server}")),
            Said::Disconnected(ms) => print(format!("disconnected; trying again in {ms} ms")),
            Said::Plugins(plugins) => print(format!("plugins: {}", plugins.join(", "))),
            Said::Agents(agents) => {
                listed = true;
                print(format!("{} agent(s):", agents.len()));
                for a in agents {
                    let name = a.name.as_deref().unwrap_or(&a.agent);
                    print(format!("  {} {name}: {}", a.pane_id, a.status));
                }
            }
            Said::PluginResult(r) => {
                waiting_for_call = false;
                match (r.result, r.error) {
                    (_, Some(e)) => print(format!("{}: error {}: {}", r.ns, e.code, e.message)),
                    (result, None) => print(format!("{}: {}", r.ns, result.unwrap_or_default())),
                }
            }
            Said::Error(e) => print(format!("error: {e}")),
            Said::Net(NetEvent::Error(e)) => print(format!("error: {e}")),
            Said::Net(_) => {}
        }
        if !watch && listed && !waiting_for_call {
            inputs = None;
        }
    })
    .await;
}

fn main() {
    let args = args();
    let config = NetConfig {
        client: "agents".into(),
        device_name: "agents".into(),
        socket: args.socket,
        backoff_initial: Duration::from_secs(1),
        backoff_max: Duration::from_secs(30),
        data_dir: None,
        pairing_window: PAIRING_WINDOW,
        cache_dir: None,
        loopback_pairing: true,
    };
    let keys = Box::new(FileKeyStore::new(args.keys));
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a tokio runtime");
    let run = run(config, keys, args.call, args.watch, |line| {
        println!("{line}")
    });
    if args.watch {
        runtime.block_on(run);
    } else if runtime
        .block_on(async { tokio::time::timeout(TIMEOUT, run).await })
        .is_err()
    {
        eprintln!("no answer in {} s", TIMEOUT.as_secs());
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Write};
    use std::os::unix::net::UnixListener;

    use serde_json::{Value, json};

    use super::*;

    /// A daemon on a Unix socket that answers `hello`, `agents.list` and
    /// one `plugin.call`, as `flankr serve` does on its local socket.
    fn daemon(socket: &std::path::Path) -> std::thread::JoinHandle<Vec<String>> {
        let listener = UnixListener::bind(socket).unwrap();
        std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut write = stream.try_clone().unwrap();
            let mut seen = Vec::new();
            for line in BufReader::new(stream).lines() {
                let Ok(line) = line else { break };
                let request: Value = serde_json::from_str(&line).unwrap();
                let method = request["method"].as_str().unwrap_or_default().to_string();
                let answer = |result: Value| json!({"jsonrpc": "2.0", "id": request["id"], "result": result});
                let mut lines = Vec::new();
                match method.as_str() {
                    "hello" => lines.push(answer(json!({
                        "server": "flankr", "server_version": "0.12.2", "protocol_version": 1,
                        "session_id": "agents:1", "vocabulary": [],
                        "plugins": [{"ns": "dev.flankr.plugins.planning", "name": "Planning",
                            "enabled": true}]
                    }))),
                    "agents.list" => lines.push(answer(json!({"agents": [
                        {"pane_id": "p1", "name": "Claude in flankr", "agent": "claude",
                            "status": "working", "focused": true},
                        {"pane_id": "p2", "agent": "shell", "status": "idle", "focused": false}
                    ]}))),
                    "plugin.call" => {
                        lines.push(answer(json!({})));
                        lines.push(
                            json!({"jsonrpc": "2.0", "method": "plugin.result", "params": {
                                "ns": request["params"]["ns"], "id": request["params"]["id"],
                                "result": {"plans": 3}
                            }}),
                        );
                    }
                    _ => {}
                }
                seen.push(method);
                for l in lines {
                    writeln!(write, "{l}").unwrap();
                }
            }
            seen
        })
    }

    #[test]
    fn lists_the_agents_and_the_plugins_and_calls_one() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("flankr.sock");
        let daemon = daemon(&socket);
        let config = NetConfig {
            client: "agents".into(),
            device_name: "agents".into(),
            socket,
            backoff_initial: Duration::from_millis(100),
            backoff_max: Duration::from_secs(1),
            data_dir: None,
            pairing_window: PAIRING_WINDOW,
            cache_dir: None,
            loopback_pairing: true,
        };
        // No remote is paired here: the local socket, then.
        let keys = Box::new(FileKeyStore::new(dir.path().join("keys")));
        let call = PluginCall {
            ns: "dev.flankr.plugins.planning".into(),
            id: Some(1),
            method: "plans.list".into(),
            params: json!({}),
            session: None,
        };
        let mut printed = Vec::new();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let run = run(config, keys, Some(call), false, |l| printed.push(l));
            tokio::time::timeout(TIMEOUT, run)
                .await
                .expect("done in time");
        });
        assert_eq!(
            printed,
            [
                "connected to flankr",
                "plugins: dev.flankr.plugins.planning (Planning)",
                "2 agent(s):",
                "  p1 Claude in flankr: working",
                "  p2 shell: idle",
                "dev.flankr.plugins.planning: {\"plans\":3}",
            ]
        );
        // The connection closed when the client was done.
        assert_eq!(
            daemon.join().unwrap(),
            ["hello", "agents.list", "plugin.call"]
        );
    }
}
