//! `flankr serve` (the default) starts the daemon, `flankr server`, in the
//! background and returns; `flankr ctl` sends it one request
//! (docs/design/20261022_01_ORCHESTRATION_DAEMON_PLAN.md, decision 1;
//! docs/design/20261102_01_BACKGROUND_DAEMON_PLAN.md).
//!
//! ```text
//! flankr version | --version | -V
//! flankr [serve [--foreground | --stop | --restart] | server]
//!        [--config <file>] [--transport <name> | --remote <user@host> |
//!         --socket <herdr.sock> | --mock] [--listen <flankr.sock>] [--show-tokens]
//!        [--vpn tailscale|bitmot|none] [--bitmot-endpoint <node>]
//!        [--bind <addr:port>]...
//!        [--prompts <ADDITIONAL_PROMPTS.md>] [--suggestions <SUGGESTIONS.md>]
//! flankr ctl [--listen <flankr.sock>] [--client <name>] [--follow] [--handle <text>]
//!            <method> [<params as JSON>]
//! flankr pair [--foreground] [--listen <flankr.sock>] [--name <name>] [--protocols companion,harness]
//!             [--replace] [--code <code>] [--qr-png <file>] [--timeout <secs>]
//!             [--vpn tailscale|bitmot|none] [--bitmot-endpoint <node>]
//!             [--bind <addr:port>]...
//! flankr session tail [--listen <flankr.sock>] [--pane <id or name>] [--follow]
//!                     [--entries N] [--history N] [--outline] [--from N] [--to N]
//! flankr tasks [--listen <flankr.sock>] [--all] [--json]
//! flankr prompt [--use general_agent] [--agent <name>] [--prompts <ADDITIONAL_PROMPTS.md>]
//!               [--config <file>] [--transport <name> | --remote <user@host> |
//!                --socket <herdr.sock> | --mock]
//! flankr key set gemini [--file] | import gemini <file> [--file] | status [--config <file>]
//! ```
//!
//! herdr's API socket is `--socket`, else `HERDR_SOCKET_PATH` (herdr's own
//! override) unless `--transport` names a transport, else `config.toml`'s
//! transport, else `~/.config/herdr/herdr.sock`.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    flankr::cli::main()
}
