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

use crate::transport::{HerdrClient, HerdrTransport, RemoteSshConfig};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct AppArgs {
    config: Option<String>,
    transport_name: Option<String>,
    remote: Option<String>,
    socket: Option<String>,
    mock_mode: bool,
    /// The daemon socket, for `serve` and `ctl`.
    listen: Option<String>,
    /// The link's VPN, `tailscale`, `bitmot`, or `none`.
    vpn: Option<String>,
    /// The Bitmot edge-node endpoint for `vpn = "bitmot"`.
    bitmot_endpoint: Option<String>,
    /// The link's addresses for this run, in place of `[link] listen`.
    bind: Vec<String>,
    show_tokens: bool,
    /// `serve`'s prompts file, in place of the shipped
    /// `ADDITIONAL_PROMPTS.md` (plan 20261023_05, decision 7).
    prompts: Option<String>,
    /// `serve`'s suggestion rules, in place of the shipped
    /// `SUGGESTIONS.md` (plan 20261027_06, decision 1).
    suggestions: Option<String>,
    follow: bool,
    /// `tasks`'s options.
    all: bool,
    json: bool,
    /// `ctl`'s client label.
    client: Option<String>,
    /// `ctl`'s `handle` param (`confirm.status --handle "…"`).
    handle: Option<String>,
    /// `ctl`'s method and params, in order.
    positional: Vec<String>,
    /// `pair`'s options.
    name: Option<String>,
    protocols: Vec<String>,
    replace: bool,
    /// The device code, instead of prompting for it.
    code: Option<String>,
    qr_png: Option<String>,
    /// `pair`'s offer lifetime in seconds, 1 to 300.
    timeout: Option<String>,
    /// `session tail`'s pane, backfill size and history to page back.
    pane: Option<String>,
    entries: Option<String>,
    history: Option<String>,
    /// `session tail`'s outline mode and content range.
    outline: bool,
    from: Option<String>,
    to: Option<String>,
    /// `prompt`'s use and agent (plan 20261027_04, decision 8).
    use_name: Option<String>,
    agent: Option<String>,
    /// `serve --foreground`: run the server here, as `server` does
    /// (plan 20261102_01, decision 1).
    foreground: bool,
    /// `serve --stop`: stop the background server.
    stop: bool,
    /// `serve --restart`: stop the daemon answering, then start this binary
    /// in the background (the 2026-11-03 11:51 and 11:53 EST amendments).
    /// Not `pair`'s `--replace`, which is about a paired name.
    restart: bool,
    /// Arguments `parse_args` does not know: an error (the 2026-11-02
    /// 22:33 EST amendment, item 2).
    unknown: Vec<String>,
}

fn parse_args(args: impl Iterator<Item = String>) -> AppArgs {
    let mut args = args;
    let mut parsed = AppArgs {
        config: None,
        transport_name: None,
        remote: None,
        socket: None,
        mock_mode: false,
        listen: None,
        vpn: None,
        bitmot_endpoint: None,
        bind: Vec::new(),
        show_tokens: false,
        prompts: None,
        suggestions: None,
        follow: false,
        all: false,
        json: false,
        client: None,
        handle: None,
        positional: Vec::new(),
        name: None,
        protocols: Vec::new(),
        replace: false,
        code: None,
        qr_png: None,
        timeout: None,
        pane: None,
        entries: None,
        history: None,
        outline: false,
        from: None,
        to: None,
        use_name: None,
        agent: None,
        foreground: false,
        stop: false,
        restart: false,
        unknown: Vec::new(),
    };

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--config" | "-c" => parsed.config = args.next(),
            "--transport" | "-t" => parsed.transport_name = args.next(),
            "--remote" => parsed.remote = args.next(),
            "--socket" => parsed.socket = args.next(),
            "--mock" => parsed.mock_mode = true,
            "--listen" => parsed.listen = args.next(),
            "--vpn" => parsed.vpn = args.next(),
            "--bitmot-endpoint" => parsed.bitmot_endpoint = args.next(),
            "--bind" => parsed.bind.extend(args.next()),
            "--show-tokens" => parsed.show_tokens = true,
            "--prompts" => parsed.prompts = args.next(),
            "--suggestions" => parsed.suggestions = args.next(),
            "--follow" => parsed.follow = true,
            "--all" => parsed.all = true,
            "--json" => parsed.json = true,
            "--client" => parsed.client = args.next(),
            "--handle" => parsed.handle = args.next(),
            "--name" => parsed.name = args.next(),
            "--protocols" => {
                if let Some(list) = args.next() {
                    parsed.protocols.extend(
                        list.split(',')
                            .map(str::trim)
                            .filter(|p| !p.is_empty())
                            .map(str::to_string),
                    );
                }
            }
            "--code" => parsed.code = args.next(),
            "--replace" => parsed.replace = true,
            "--qr-png" => parsed.qr_png = args.next(),
            "--timeout" => parsed.timeout = args.next(),
            "--pane" => parsed.pane = args.next(),
            "--entries" => parsed.entries = args.next(),
            "--history" => parsed.history = args.next(),
            "--outline" => parsed.outline = true,
            "--from" => parsed.from = args.next(),
            "--to" => parsed.to = args.next(),
            "--use" => parsed.use_name = args.next(),
            "--agent" => parsed.agent = args.next(),
            "--foreground" => parsed.foreground = true,
            "--stop" => parsed.stop = true,
            "--restart" => parsed.restart = true,
            _ if !arg.starts_with('-') => parsed.positional.push(arg),
            // An unknown argument is an error, never a reason to go on
            // (plan 20261102_01, the 2026-11-02 22:33 EST amendment, item 2).
            _ => parsed.unknown.push(arg),
        }
    }

    parsed
}

fn expand_tilde(p: impl AsRef<Path>) -> PathBuf {
    let p = p.as_ref();
    if let Ok(stripped) = p.strip_prefix("~")
        && let Ok(home) = std::env::var("HOME")
    {
        return PathBuf::from(home).join(stripped);
    }
    p.to_path_buf()
}

/// herdr's own override of its API socket, honoured as herdr's CLI does.
const HERDR_SOCKET_ENV: &str = "HERDR_SOCKET_PATH";

/// The herdr transport named by the flags, else by `HERDR_SOCKET_PATH`
/// (unless `--transport` names one), else by `config.toml`, else the
/// default local socket.
fn select_transport(args: &AppArgs, config: &crate::config::AppConfig) -> HerdrTransport {
    if args.mock_mode {
        log::info!("Using Mock Transport");
        return HerdrTransport::mock();
    }
    if let Some(ref ssh_target) = args.remote {
        log::info!("Connecting via SSH to: {}", ssh_target);
        return HerdrTransport::remote_ssh_with_config(RemoteSshConfig::new(ssh_target.clone()));
    }
    if let Some(ref socket_str) = args.socket {
        let socket_path = expand_tilde(socket_str);
        log::info!("Connecting via UNIX domain socket: {:?}", socket_path);
        return HerdrTransport::local(socket_path);
    }
    if args.transport_name.is_none()
        && let Some(socket_str) = std::env::var(HERDR_SOCKET_ENV)
            .ok()
            .filter(|s| !s.is_empty())
    {
        let socket_path = expand_tilde(&socket_str);
        log::info!(
            "Connecting via UNIX domain socket (from {}): {:?}",
            HERDR_SOCKET_ENV,
            socket_path
        );
        return HerdrTransport::local(socket_path);
    }
    let Some(t) = config.find_transport(args.transport_name.as_deref()) else {
        let socket_path = crate::transport::default_local_socket_path();
        log::info!(
            "Connecting via default UNIX domain socket: {:?}",
            socket_path
        );
        return HerdrTransport::local(socket_path);
    };
    let transport_name = t.name.as_deref().unwrap_or("unnamed");
    if t.mode.eq_ignore_ascii_case("remote") {
        if let Some(ref remote_target) = t.remote {
            log::info!(
                "Connecting via SSH (from config transport '{}') to: {}",
                transport_name,
                remote_target
            );
            return HerdrTransport::remote_ssh_with_config(RemoteSshConfig::new(
                remote_target.clone(),
            ));
        }
        let socket_path = crate::transport::default_local_socket_path();
        log::warn!(
            "Config transport '{}' mode is 'remote' but 'remote' string is missing; falling back to local socket: {:?}",
            transport_name,
            socket_path
        );
        return HerdrTransport::local(socket_path);
    }
    let socket_path = t
        .socket
        .as_ref()
        .map(expand_tilde)
        .unwrap_or_else(crate::transport::default_local_socket_path);
    log::info!(
        "Connecting via UNIX domain socket (from config transport '{}'): {:?}",
        transport_name,
        socket_path
    );
    HerdrTransport::local(socket_path)
}

/// The daemon socket: `--listen`, else `[server] socket`, else the default.
fn daemon_socket(args: &AppArgs, config: &crate::config::AppConfig) -> PathBuf {
    args.listen
        .as_ref()
        .or(config.server.socket.as_ref())
        .map(expand_tilde)
        .unwrap_or_else(crate::server::default_socket_path)
}

async fn serve(args: AppArgs) -> Result<(), Box<dyn std::error::Error>> {
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let transport = select_transport(&args, &config);
    let event_transport = (!args.mock_mode).then(|| transport.clone());
    let client = HerdrClient::new(transport);
    match client.list_panes().await {
        Ok(snapshot) => log::info!(
            "herdr reports {} pane(s)",
            crate::core::agents::agents(&snapshot).len()
        ),
        Err(e) => log::warn!("herdr is not answering yet: {e}"),
    }

    // The link: its key is checked (and created) before anything listens.
    let settings = crate::server::link::LinkSettings::from_config(&config.link)?
        .with_flags(args.vpn.as_deref(), &args.bind)?
        .with_bitmot_endpoint(args.bitmot_endpoint.as_deref())?;
    let link = if settings.enabled() {
        Some(crate::server::link::Link::open(settings)?)
    } else {
        log::info!("The link is off ([link] listen = [])");
        None
    };

    // Each `gemini` backend's model list, fetched once before any use is
    // made (plan 20261027_02, the 2026-10-30 13:54 EDT amendment, item 3).
    // Keys: the config file's folder, the Keychain, flankr's config folder,
    // then GEMINI_API_KEY (plan 20261102_02, decision 1).
    let config_path = config_path(&args);
    let key_env = crate::llm::KeyEnv::from_process(&config_path).with_keychain();
    let catalogs = std::sync::Arc::new(crate::llm::fetch_catalogs(&config, &key_env).await);

    let socket = daemon_socket(&args, &config);
    let listener = crate::server::bind(&socket).await?;
    // The pid file, once the socket is bound (plan 20261102_01, decision 4).
    let pid_file = match daemon_files(&socket) {
        Some(files) => match crate::daemon::PidFile::create(&files.pid) {
            Ok(pid_file) => Some(pid_file),
            Err(e) => {
                log::warn!("Cannot write {}: {e}", files.pid.display());
                None
            }
        },
        None => None,
    };
    let link_listeners = match &link {
        Some(link) => link.bind().await?,
        None => Vec::new(),
    };
    log::info!("flankr serve listening on {}", socket.display());
    let mut options = crate::server::ServeOptions {
        event_transport,
        ..Default::default()
    };
    options.show_tokens |= args.show_tokens;
    let turns = crate::server::companion::TurnOptions {
        speech: crate::server::speech::SpeechOptions {
            prompts_file: args.prompts.as_ref().map(expand_tilde),
            ..Default::default()
        },
        // `[llm]` is read again from this file while the daemon runs
        // (plan 20261027_02, decision 6).
        llm: crate::llm::LlmOptions {
            config_path: Some(config_path),
            key_env: Some(key_env),
            // The `planning` prompt comes from the same file
            // (plan 20261027_04, decision 6).
            prompts_file: args.prompts.as_ref().map(expand_tilde),
            catalogs: Some(catalogs),
            ..Default::default()
        },
        // SUGGESTIONS.md: the given file or the shipped one, with the
        // user's merged over it (plan 20261027_06, the 14:13 EDT amendment).
        suggestions_file: args.suggestions.as_ref().map(expand_tilde),
        suggestions_user_file: std::env::var_os("HOME")
            .map(|home| crate::suggestions::user_file_under(Path::new(&home))),
        ..Default::default()
    };
    let daemon = crate::server::Daemon::with_turns(client, &config, link, turns);
    crate::server::link::spawn(std::sync::Arc::clone(&daemon), link_listeners);
    let signal = tokio::select! {
        () = crate::server::run(daemon, listener, options) => None,
        signal = crate::daemon::termination() => Some(signal),
    };
    // A clean exit removes the pid file; exit at once rather than wait for
    // the runtime's blocking tasks.
    if let Some(signal) = signal {
        match signal {
            crate::daemon::Termination::Stop(signal) => {
                log::info!("flankr server stopping on {signal}");
            }
            crate::daemon::Termination::Reload => {
                log::info!("flankr server reloading configuration");
                if let Err(error) = reload_dependent_services(&args) {
                    log::warn!("flankr could not reload dependent services: {error}");
                }
            }
        }
    }
    drop(pid_file);
    std::process::exit(0)
}

/// `--config`, else `~/.config/flankr/config.toml`.
fn config_path(args: &AppArgs) -> PathBuf {
    args.config
        .as_deref()
        .map(PathBuf::from)
        .unwrap_or_else(crate::config::AppConfig::default_config_path)
}

/// The log and pid files for the listen socket `socket`, under
/// `~/.local/state/flankr` (plan 20261102_01, decision 4).
fn daemon_files(socket: &Path) -> Option<crate::daemon::DaemonFiles> {
    let home = std::env::var_os("HOME")?;
    Some(crate::daemon::DaemonFiles::for_socket(
        &crate::daemon::state_dir(Path::new(&home)),
        socket,
        &crate::server::default_socket_path(),
    ))
}

/// `flankr serve`: the server in the background, or `--stop`
/// (plan 20261102_01, decision 1). `rest` is the command line after the
/// command word, passed on to `flankr server`.
async fn serve_background(
    args: &AppArgs,
    rest: Vec<String>,
) -> Result<i32, Box<dyn std::error::Error>> {
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let socket = crate::daemon::absolute(&daemon_socket(args, &config));
    let files = daemon_files(&socket).ok_or("HOME is not set")?;
    if args.stop {
        let code = crate::daemon::stop(&socket, &files).await;
        let vpn_code = stop_bitmot_service(args);
        return Ok(if code == 0 { vpn_code } else { code });
    }
    let working_dir = std::env::current_dir()?;
    // The key in this shell, and none where the background daemon looks
    // (plan 20261102_02, decision 1).
    let key_env = crate::llm::KeyEnv::from_process(&config_path(args)).with_keychain();
    if key_env.gemini_api_key.is_some() {
        let stored = crate::llm::KeyEnv {
            gemini_api_key: None,
            ..key_env
        };
        if stored.find(None).is_err() {
            eprintln!(
                "flankr: {} in this shell is not passed to the background daemon; store the key with `flankr key set gemini` (or run `flankr serve --foreground`)",
                crate::llm::gemini::KEY_ENV,
            );
        }
    }
    let background = crate::daemon::Background {
        socket,
        files,
        program: std::env::current_exe()?,
        args: std::iter::once("server".to_string())
            .chain(rest)
            .map(Into::into)
            .collect(),
        working_dir,
        env: crate::daemon::passed_env(std::env::vars_os()),
        restart: args.restart,
    };
    Ok(crate::daemon::serve_background(&background).await)
}

/// The flags a started server takes from another command's: only the
/// server's own, never pairing's (plan 20261102_01, the 2026-11-02 22:26
/// EST amendment, item 2).
fn server_flags(args: &AppArgs) -> Vec<String> {
    let mut flags = Vec::new();
    let mut valued = |flag: &str, value: &Option<String>| {
        if let Some(value) = value {
            flags.push(flag.to_string());
            flags.push(value.clone());
        }
    };
    valued("--config", &args.config);
    valued("--listen", &args.listen);
    valued("--vpn", &args.vpn);
    valued("--bitmot-endpoint", &args.bitmot_endpoint);
    valued("--remote", &args.remote);
    valued("--socket", &args.socket);
    valued("--prompts", &args.prompts);
    valued("--suggestions", &args.suggestions);
    for bind in &args.bind {
        flags.push("--bind".to_string());
        flags.push(bind.clone());
    }
    if args.mock_mode {
        flags.push("--mock".to_string());
    }
    if args.show_tokens {
        flags.push("--show-tokens".to_string());
    }
    flags
}

fn service_context(
    args: &AppArgs,
) -> Result<crate::service::ServiceContext, Box<dyn std::error::Error>> {
    let config_path = config_path(args);
    let mut config = crate::config::AppConfig::load_or_default(Some(&config_path));
    if let Some(vpn) = &args.vpn {
        config.link.vpn = Some(vpn.clone());
    }
    if let Some(endpoint) = &args.bitmot_endpoint {
        config.link.bitmot_endpoint = Some(endpoint.clone());
    }
    if !args.bind.is_empty() {
        config.link.listen = Some(args.bind.clone());
    }
    let socket = daemon_socket(args, &config);
    Ok(crate::service::ServiceContext {
        config,
        config_path,
        executable: std::env::current_exe()?,
        working_dir: std::env::current_dir()?,
        socket,
        server_args: server_flags(args).into_iter().map(Into::into).collect(),
    })
}

fn reload_dependent_services(args: &AppArgs) -> Result<(), String> {
    let config_path = config_path(args);
    let config = crate::config::AppConfig::load_or_default(Some(&config_path));
    let socket = daemon_socket(args, &config);
    let context = crate::service::ServiceContext {
        config,
        config_path,
        executable: std::env::current_exe().map_err(|e| e.to_string())?,
        working_dir: std::env::current_dir().map_err(|e| e.to_string())?,
        socket,
        server_args: Vec::new(),
    };
    let registry = crate::service::Registry::new(&context);
    if registry.ids().contains(&"vpn.bitmot") {
        registry.reload("vpn.bitmot", &context)?;
    }
    Ok(())
}

fn stop_bitmot_service(args: &AppArgs) -> i32 {
    #[cfg(feature = "vpn-bitmot")]
    {
        let context = match service_context(args) {
            Ok(context) => context,
            Err(e) => {
                eprintln!("flankr: could not prepare vpn.bitmot stop: {e}");
                return 1;
            }
        };
        let registry = crate::service::Registry::new(&context);
        if !registry.ids().contains(&"vpn.bitmot") {
            return 0;
        }
        match registry.stop("vpn.bitmot", &context) {
            Ok(status) => {
                println!("vpn.bitmot: {}", status.description());
                0
            }
            Err(e) => {
                eprintln!("flankr: could not stop vpn.bitmot: {e}");
                1
            }
        }
    }
    #[cfg(not(feature = "vpn-bitmot"))]
    {
        let _ = args;
        0
    }
}

const PERSISTENT_START_WAIT: Duration = Duration::from_secs(15);

async fn wait_for_daemon_for(
    socket: &Path,
    timeout: Duration,
) -> Result<(), Box<dyn std::error::Error>> {
    let socket = crate::daemon::absolute(socket);
    let deadline = Instant::now() + timeout;
    loop {
        if crate::daemon::answers(&socket).await.is_some() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "flankr: restarted daemon did not answer on {}",
                socket.display()
            )
            .into());
        }
        tokio::time::sleep(crate::daemon::START_POLL).await;
    }
}

async fn restart_pair_daemon(args: &mut AppArgs) -> Result<(), Box<dyn std::error::Error>> {
    let context = service_context(args)?;
    let registry = crate::service::Registry::new(&context);
    let persistent_status = registry.status("flankr", &context);
    if matches!(
        persistent_status,
        Ok(flankr_daemon::ServiceStatus::Running { .. } | flankr_daemon::ServiceStatus::Loaded)
    ) {
        let socket = crate::daemon::absolute(&context.socket);
        let previous = crate::daemon::answers(&socket).await;
        let status = if previous.is_some() {
            let stopped = registry.stop("flankr", &context)?;
            if let flankr_daemon::ServiceStatus::Unsupported(message)
            | flankr_daemon::ServiceStatus::Failed(message) = stopped
            {
                return Err(
                    format!("flankr: could not stop the persistent daemon: {message}").into(),
                );
            }
            let files = daemon_files(&socket).ok_or("HOME is not set")?;
            let code = crate::daemon::stop(&socket, &files).await;
            if code != 0 {
                return Err("flankr: could not stop the daemon answering on its socket".into());
            }
            registry.start("flankr", &context)?
        } else {
            registry.restart("flankr", &context)?
        };
        wait_for_daemon_for(&socket, PERSISTENT_START_WAIT).await?;
        if let Some(previous_pid) = previous.flatten()
            && crate::daemon::answers(&socket).await.flatten() == Some(previous_pid)
        {
            return Err("flankr: persistent restart left the old daemon answering".into());
        }
        eprintln!("flankr: daemon restarted ({})", status.description());
        return Ok(());
    }

    if args.foreground
        && crate::daemon::answers(&crate::daemon::absolute(&context.socket))
            .await
            .is_none()
    {
        // Preserve `pair --foreground`: it may reconfigure a daemon that
        // already exists, but it must not start one.
        return Ok(());
    }

    // A daemon started before persistent services was enabled is detached
    // from launchd. Reconcile it through the existing restart path instead.
    args.restart = true;
    let rest = server_flags(args);
    let code = serve_background(args, rest).await?;
    if code != 0 {
        return Err(format!("flankr: daemon restart failed with exit code {code}").into());
    }
    Ok(())
}

fn apply_pair_vpn_config(
    args: &AppArgs,
    config_path: &Path,
    config: &mut crate::config::AppConfig,
) -> Result<bool, Box<dyn std::error::Error>> {
    let Some(vpn) = args.vpn.as_deref() else {
        return Ok(false);
    };
    let vpn = vpn.trim().to_ascii_lowercase();
    let vpn_changed = config.link.vpn.as_deref() != Some(vpn.as_str());
    let endpoint_changed = args
        .bitmot_endpoint
        .as_deref()
        .is_some_and(|endpoint| config.link.bitmot_endpoint.as_deref() != Some(endpoint));
    config.link.vpn = Some(vpn.clone());
    if let Some(endpoint) = args.bitmot_endpoint.as_deref() {
        config.link.bitmot_endpoint = Some(endpoint.to_string());
    }
    crate::server::link::LinkSettings::from_config(&config.link)
        .map_err(|error| format!("flankr pair: {error}"))?;
    crate::config::update_link_vpn(config_path, &vpn, args.bitmot_endpoint.as_deref())
        .map_err(|error| format!("flankr pair: {error}"))?;
    Ok(vpn_changed || endpoint_changed)
}

/// Pairing with an explicit VPN persists its link configuration and restarts
/// the daemon only when that configuration changed or the daemon is inactive.
async fn pair(mut args: AppArgs) -> Result<i32, Box<dyn std::error::Error>> {
    let config_path = config_path(&args);
    let mut config =
        crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let usage = "usage: flankr pair [--foreground] [--listen <socket>] [--name <name>] [--protocols companion,harness] [--replace] [--code <code>] [--qr-png <file>] [--timeout <secs>] [--vpn tailscale|bitmot|none] [--bitmot-endpoint <node>] [--bind <addr:port>]...";
    // `--restart` is `serve`'s; `pair`'s `--replace` is about the paired
    // name (the 2026-11-03 11:53 EST amendment, item 4).
    if !args.positional.is_empty() || args.stop || args.restart {
        return Err(usage.into());
    }
    let change_vpn = args.vpn.is_some();
    if change_vpn {
        let settings_changed = apply_pair_vpn_config(&args, &config_path, &mut config)?;
        let socket = daemon_socket(&args, &config);
        let daemon_inactive = !args.foreground
            && crate::daemon::answers(&crate::daemon::absolute(&socket))
                .await
                .is_none();
        if settings_changed || daemon_inactive {
            restart_pair_daemon(&mut args).await?;
        }
    }
    let socket = daemon_socket(&args, &config);
    // No daemon answering: start one in the background first, as `serve`
    // would, unless `--foreground` (the 22:26 EST amendment, items 1 and 3).
    if !change_vpn && !args.foreground {
        let listen = crate::daemon::absolute(&socket);
        match crate::daemon::answers(&listen).await {
            None => {
                let rest = server_flags(&args);
                let code = serve_background(&args, rest).await?;
                if code != 0 {
                    return Ok(code);
                }
            }
            // Running: said only when it runs another copy than this one
            // (the 2026-11-03 11:51 EST amendment, item 2).
            Some(peer) => {
                let pid = peer.or_else(|| {
                    daemon_files(&listen).and_then(|f| crate::daemon::read_pid(&f.pid))
                });
                let lines = match std::env::current_exe() {
                    Ok(own) => crate::daemon::already_running_lines(&listen, pid, &own),
                    Err(_) => Vec::new(),
                };
                if lines.len() > 1 {
                    for line in lines {
                        println!("{line}");
                    }
                }
            }
        }
    }
    let timeout_secs = match args.timeout.as_deref() {
        Some(value) => match crate::pair::parse_timeout(value) {
            Ok(secs) => Some(secs),
            Err(e) => {
                eprintln!("flankr pair: {e}");
                return Ok(2);
            }
        },
        None => None,
    };
    let options = crate::pair::PairOptions {
        name: args.name.clone(),
        protocols: (!args.protocols.is_empty()).then(|| args.protocols.clone()),
        replace: args.replace,
        code: args.code.clone(),
        qr_png: args.qr_png.as_deref().map(PathBuf::from),
        timeout_secs,
    };
    Ok(crate::pair::run(&socket, options).await?)
}

async fn ctl(args: AppArgs) -> Result<i32, Box<dyn std::error::Error>> {
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let socket = daemon_socket(&args, &config);
    let mut positional = args.positional.iter();
    let Some(method) = positional.next() else {
        return Err(
            "usage: flankr ctl [--listen <socket>] [--client <name>] [--follow] [--handle <text>] <method> [<params as JSON>]".into(),
        );
    };
    let mut params: serde_json::Value = match positional.next() {
        Some(json) => {
            serde_json::from_str(json).map_err(|e| format!("params are not JSON: {e}"))?
        }
        None => serde_json::json!({}),
    };
    if let Some(handle) = &args.handle {
        let obj = params
            .as_object_mut()
            .ok_or("--handle needs params that are a JSON object")?;
        obj.insert("handle".to_string(), serde_json::json!(handle));
    }
    Ok(crate::ctl::run(
        &socket,
        args.client.as_deref().unwrap_or("ctl"),
        method,
        params,
        args.follow,
    )
    .await?)
}

/// `flankr tasks` (plan 20261207_01, 2.4).
async fn tasks(args: AppArgs) -> Result<i32, Box<dyn std::error::Error>> {
    if !args.positional.is_empty() {
        return Err("usage: flankr tasks [--listen <flankr.sock>] [--all] [--json]".into());
    }
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let socket = daemon_socket(&args, &config);
    Ok(crate::tasks_cmd::run(&socket, args.all, args.json).await?)
}

/// `flankr session tail` (plan 20261023_03, section 8): read-only.
async fn session(args: AppArgs) -> Result<i32, Box<dyn std::error::Error>> {
    const USAGE: &str = "usage: flankr session tail [--listen <socket>] [--pane <id or name>] [--follow] [--entries N] [--history N] [--outline] [--from N] [--to N]";
    if args.positional.first().map(String::as_str) != Some("tail") || args.positional.len() > 1 {
        return Err(USAGE.into());
    }
    let number = |v: &Option<String>, default: usize| -> Result<usize, String> {
        v.as_deref().map_or(Ok(default), |n| {
            n.parse().map_err(|_| format!("not a number: {n}"))
        })
    };
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let socket = daemon_socket(&args, &config);
    let options = crate::tail::TailOptions {
        pane: args.pane.clone(),
        follow: args.follow,
        sections: number(
            &args.entries,
            libflankr_proto::common::SUBSCRIBE_SECTIONS_DEFAULT,
        )?,
        history: number(&args.history, 0)?,
        outline: args.outline,
        content: {
            let index = |v: &Option<String>| -> Result<Option<u64>, String> {
                v.as_deref()
                    .map(|n| n.parse().map_err(|_| format!("not an index: {n}")))
                    .transpose()
            };
            let (from, to) = (index(&args.from)?, index(&args.to)?);
            (from.is_some() || to.is_some()).then_some((from, to))
        },
    };
    let mut out = std::io::stdout();
    Ok(crate::tail::run(&socket, &options, &mut out).await?)
}

/// `flankr prompt` (plan 20261027_04, decision 8): the general agent's
/// assembled prompt; reads the config and herdr, calls no LLM.
async fn prompt(args: AppArgs) -> Result<i32, Box<dyn std::error::Error>> {
    if !args.positional.is_empty() {
        return Err(PROMPT_USAGE.into());
    }
    let config = crate::config::AppConfig::load_or_default(args.config.as_deref().map(Path::new));
    let client = HerdrClient::new(select_transport(&args, &config));
    let prompts_file = args.prompts.as_ref().map(expand_tilde);
    let options = crate::prompt_cmd::PromptOptions {
        use_name: args.use_name.as_deref(),
        agent: args.agent.as_deref(),
        prompts_file: prompts_file.as_deref(),
    };
    let env = crate::llm::KeyEnv::from_process(&config_path(&args)).with_keychain();
    let out = crate::prompt_cmd::report(&config, &env, &client, &options).await?;
    print!("{out}");
    Ok(0)
}

const PROMPT_USAGE: &str = "usage: flankr prompt [--use general_agent] [--agent <name>] [--prompts <ADDITIONAL_PROMPTS.md>]";

const USAGE: &str = "\
flankr version | --version | -V
flankr service list|status|start|stop|restart|reload [service]
  `flankr service` controls the persistent flankr and enabled service jobs.
flankr [serve [--foreground | --stop | --restart] | server]
       [--config <file>] [--transport <name> | --remote <user@host> |
       --socket <herdr.sock> | --mock] [--listen <flankr.sock>] [--show-tokens]
       [--vpn tailscale|bitmot|none] [--bitmot-endpoint <node>]
       [--bind <addr:port>]...
       [--prompts <ADDITIONAL_PROMPTS.md>] [--suggestions <SUGGESTIONS.md>]
  log and pid in ~/.local/state/flankr/. --foreground runs it here, as
  `server` does; --stop stops it; --restart stops the daemon running on
  the socket, whichever copy it is, and starts this one in the background.
  The link listens on 127.0.0.1:7347; --bind <addr:port> (repeatable, e.g.
  0.0.0.0:7347) replaces [link] listen for the run. --vpn tailscale (the
  default) makes Tailscale forward its port 7347 to the link; --vpn bitmot
  uses --bitmot-endpoint as the Bitmot edge-node name; --vpn none runs
  nothing for a VPN.
flankr ctl [--listen <flankr.sock>] [--client <name>] [--follow] [--handle <text>]
           <method> [<params as JSON>]
flankr pair [--foreground] [--listen <flankr.sock>] [--name <name>] [--protocols companion,harness]
            [--replace] [--code <code>] [--qr-png <file>] [--timeout <secs>]
            [--vpn tailscale|bitmot|none] [--bitmot-endpoint <node>]
            [--bind <addr:port>]...
  a daemon pair starts gets its --vpn, --bind and other server flags.
flankr session tail [--listen <flankr.sock>] [--pane <id or name>] [--follow]
                    [--entries N] [--history N] [--outline] [--from N] [--to N]
flankr tasks [--listen <flankr.sock>] [--all] [--json]
  the active projects (last 3 days), newest first, and what placed each;
  --all adds the older ones and folders with no plan; --json prints tasks.list.
flankr prompt [--use general_agent] [--agent <name>] [--prompts <ADDITIONAL_PROMPTS.md>]
              [--config <file>] [--transport <name> | --remote <user@host> |
               --socket <herdr.sock> | --mock]
flankr key set gemini [--file]
flankr key import gemini <file> [--file]
flankr key status [--config <file>]
  the Gemini key: in the macOS Keychain (dev.flankr/gemini), or with --file
  in ~/.config/flankr/secrets/gemini_api_key; never printed.
herdr's socket: --socket, else HERDR_SOCKET_PATH, else config.toml, else ~/.config/herdr/herdr.sock";

/// `flankr --version`'s line: the version and the commit built from (the
/// 2026-11-02 22:33 EST amendment, item 1).
fn version_line() -> String {
    format!(
        "flankr {} ({})",
        env!("CARGO_PKG_VERSION"),
        env!("FLANKR_COMMIT")
    )
}

/// `.env` in the working folder, for its other settings (`RUST_LOG`,
/// `HERDR_SOCKET_PATH`, …), never over the environment, and never the
/// Gemini key (plan 20261102_02, decision 1): a `GEMINI_API_KEY` there is
/// skipped with a note.
fn load_dotenv() {
    let Ok(iter) = dotenvy::dotenv_iter() else {
        return;
    };
    for item in iter {
        let Ok((name, value)) = item else {
            continue;
        };
        if name == crate::llm::gemini::KEY_ENV {
            eprintln!(
                "flankr: {name} in .env is no longer read; store the key with `flankr key set gemini`"
            );
        } else if std::env::var_os(&name).is_none() {
            // SAFETY: called at the start of `main`, before any thread.
            unsafe { std::env::set_var(name, value) };
        }
    }
}

/// `flankr key …` (plan 20261102_02, decisions 3 to 5).
fn key(argv: &[String]) -> i32 {
    if argv
        .iter()
        .any(|a| a == "--help" || a == "-h" || a == "help")
    {
        println!("{}", crate::key_cmd::USAGE);
        return 0;
    }
    let parsed = match crate::key_cmd::parse(argv) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("flankr key: {e}\n{}", crate::key_cmd::USAGE);
            return 2;
        }
    };
    let config_path = parsed
        .config
        .unwrap_or_else(crate::config::AppConfig::default_config_path);
    let config = crate::config::AppConfig::load_or_default(Some(&config_path));
    let env = crate::llm::KeyEnv::from_process(&config_path).with_keychain();
    crate::key_cmd::run(
        argv,
        &env,
        &crate::llm::LlmSources::of(&config),
        &mut crate::key_cmd::read_key_line,
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    )
}

/// The command line, as the `flankr` binary runs it: `src/main.rs`
/// calls it, and a binary that registers plugins through
/// [`crate::plugins::registry::extend`] calls it after them (plan
/// 20261208_02_PLUGIN_EXTENSION_POINTS_PLAN, decision 1).
pub fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(String::as_str) == Some("version")
        || argv.iter().any(|a| a == "--version" || a == "-V")
    {
        println!("{}", version_line());
        return Ok(());
    }
    if argv.first().map(String::as_str) == Some("key") {
        load_dotenv();
        std::process::exit(key(&argv[1..]));
    }
    let command = match argv.first().map(String::as_str) {
        Some("serve") | Some("server") | Some("ctl") | Some("pair") | Some("session")
        | Some("prompt") | Some("service") | Some("tasks") => argv.remove(0),
        _ => "serve".to_string(),
    };
    if command == "server" {
        // First thing, before any thread: out of the launchd job that
        // started it, if one did (plan 20261102_01, decision 2).
        if let Err(e) = flankr_daemon::leave_job() {
            eprintln!("flankr server: could not leave the launchd job: {e}");
        }
    }
    if argv
        .iter()
        .any(|a| a == "--help" || a == "-h" || a == "help")
    {
        println!("{USAGE}");
        return Ok(());
    }
    let args = parse_args(argv.clone().into_iter());
    if let Some(arg) = args.unknown.first() {
        eprintln!("flankr: unknown argument '{arg}'; see flankr --help");
        std::process::exit(2);
    }
    let background = command == "serve" && !args.foreground;
    // The background server loads `.env` itself, from the same folder;
    // `serve` reads only this shell's environment (decision 3).
    if !background {
        load_dotenv();
    }
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(command, args, argv, background))
}

async fn run(
    command: String,
    args: AppArgs,
    argv: Vec<String>,
    background: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    if command == "service" {
        let operation = args
            .positional
            .first()
            .map(String::as_str)
            .unwrap_or("list");
        let service = args.positional.get(1).map(String::as_str);
        if args.positional.len() > 2 {
            return Err(
                "usage: flankr service list|status|start|stop|restart|reload [service]".into(),
            );
        }
        let context = service_context(&args)?;
        let code = crate::service::command(operation, service, &context)?;
        std::process::exit(code);
    }
    if command == "ctl" {
        std::process::exit(ctl(args).await?);
    }
    if command == "tasks" {
        std::process::exit(tasks(args).await?);
    }
    if command == "pair" {
        std::process::exit(pair(args).await?);
    }
    if command == "session" {
        std::process::exit(session(args).await?);
    }
    if command == "prompt" {
        std::process::exit(prompt(args).await?);
    }
    if !args.positional.is_empty() {
        return Err(format!("unexpected arguments: {:?}", args.positional).into());
    }
    if args.foreground && args.stop {
        return Err("--foreground and --stop do not go together".into());
    }
    // `--restart` goes with neither (the 2026-11-03 11:51 EST amendment,
    // item 1): exit 2, nothing stopped or started.
    for (given, other) in [(args.stop, "--stop"), (args.foreground, "--foreground")] {
        if args.restart && given {
            eprintln!("flankr: --restart and {other} do not go together");
            std::process::exit(2);
        }
    }
    if command == "server" && (args.foreground || args.stop || args.restart) {
        return Err(
            "`flankr server` runs in the foreground; use `flankr serve --stop` to stop it".into(),
        );
    }
    if background {
        // `server` is given the server's own flags, not `--restart`.
        let rest = argv.into_iter().filter(|a| a != "--restart").collect();
        std::process::exit(serve_background(&args, rest).await?);
    }
    serve(args).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(words: &[&str]) -> AppArgs {
        parse_args(words.iter().map(|w| w.to_string()))
    }

    #[test]
    fn pair_passes_vpn_and_bind_on_and_not_its_own_flags() {
        let a = args(&[
            "--vpn",
            "none",
            "--bind",
            "0.0.0.0:7347",
            "--bind",
            "[::1]:7400",
            "--name",
            "s23",
            "--timeout",
            "30",
            "--mock",
        ]);
        assert!(a.unknown.is_empty());
        assert_eq!(a.vpn.as_deref(), Some("none"));
        assert_eq!(a.bind, vec!["0.0.0.0:7347", "[::1]:7400"]);
        assert_eq!(
            server_flags(&a),
            vec![
                "--vpn",
                "none",
                "--bind",
                "0.0.0.0:7347",
                "--bind",
                "[::1]:7400",
                "--mock"
            ]
        );
        assert!(server_flags(&args(&["--name", "x"])).is_empty());
    }
}
