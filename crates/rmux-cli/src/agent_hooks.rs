//! Launch-scoped agent status. Hook commands never return decisions.
use serde_json::{Value, json};
use std::{
    ffi::OsString,
    hash::{DefaultHasher, Hash, Hasher},
    io::{Read, Write},
    path::Path,
    time::SystemTime,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Provider {
    #[default]
    Claude,
    Codex,
}

impl Provider {
    fn names(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Claude => ("claude", "Claude", "RMUX_CLAUDE_EVENTS"),
            Self::Codex => ("codex", "Codex", "RMUX_CODEX_EVENTS"),
        }
    }

    fn enabled(self, args: &[OsString]) -> bool {
        use std::io::IsTerminal;
        if std::env::var("TERM_PROGRAM").as_deref() != Ok("rmux")
            || !std::io::stdout().is_terminal()
        {
            return false;
        }
        // Tokens after the options terminator are literal prompt text.
        let args = args.split(|arg| arg == "--").next().unwrap_or_default();
        match self {
            Self::Claude => {
                std::env::var("RMUX_CLAUDE_INTEGRATION").as_deref() != Ok("0")
                    && !args.iter().any(|arg| {
                        matches!(
                            arg.to_str(),
                            Some(
                                "-p" | "--print"
                                    | "--settings"
                                    | "--help"
                                    | "-h"
                                    | "--version"
                                    | "-v"
                            )
                        ) || arg
                            .to_str()
                            .is_some_and(|arg| arg.starts_with("--settings="))
                    })
            }
            Self::Codex => {
                cfg!(unix)
                    && std::io::stdin().is_terminal()
                    && std::env::var("RMUX_CODEX_INTEGRATION").as_deref() != Ok("0")
                    && !args.iter().any(|arg| {
                        matches!(
                            arg.to_str(),
                            Some(
                                "--help"
                                    | "-h"
                                    | "--version"
                                    | "-V"
                                    | "--json"
                                    | "exec"
                                    | "e"
                                    | "review"
                                    | "app-server"
                                    | "mcp-server"
                            )
                        )
                    })
            }
        }
    }
}

const CODEX_EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "Stop",
    "Interrupt",
    "SessionEnd",
];

const EVENTS: &[&str] = &[
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PermissionRequest",
    "PermissionDenied",
    "Notification",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

// Skip unknown fields while decoding. Tool output and prompts can be much
// larger than the handful of fields needed to update the pane.
#[derive(serde::Deserialize)]
struct HookEvent {
    hook_event_name: String,
    notification_type: Option<String>,
    session_id: Option<String>,
    turn_id: Option<String>,
    #[cfg(unix)]
    #[serde(default, deserialize_with = "optional_text")]
    cwd: Option<String>,
    #[cfg(unix)]
    #[serde(default, deserialize_with = "optional_text")]
    transcript_path: Option<String>,
    #[cfg(unix)]
    #[serde(default, deserialize_with = "optional_text")]
    agent_id: Option<String>,
}

// Ignore non-text optional recovery fields so a provider extension cannot
// break ordinary status reporting.
#[cfg(unix)]
fn optional_text<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(match <Value as serde::Deserialize>::deserialize(d)? {
        Value::String(s) => Some(s),
        _ => None,
    })
}

#[cfg(unix)]
fn send_identity(socket: &Path, provider: Provider, event: &HookEvent) -> std::io::Result<()> {
    use std::os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixDatagram,
    };
    if event.hook_event_name != "SessionStart" || event.agent_id.is_some() {
        return Ok(());
    }
    let Some(parent) = socket.parent() else {
        return Ok(());
    };
    if !socket.is_absolute()
        || socket.file_name() != Some(std::ffi::OsStr::new("r"))
        || !parent.file_name().is_some_and(|name| {
            name.as_encoded_bytes()
                .starts_with(rmux_protocol::RESUME_PREFIX.as_bytes())
        })
    {
        return Ok(());
    }
    let meta = parent.symlink_metadata()?;
    let endpoint = socket.symlink_metadata()?;
    // SAFETY: geteuid has no preconditions.
    if !meta.is_dir()
        || meta.mode() & 0o077 != 0
        || meta.uid() != unsafe { libc::geteuid() }
        || !endpoint.file_type().is_socket()
        || endpoint.uid() != meta.uid()
    {
        return Ok(());
    }
    let packet = match (&event.session_id, &event.cwd, &event.transcript_path) {
        (Some(id), Some(cwd), Some(path))
            if rmux_protocol::valid_session_id(id)
                && [cwd, path].iter().all(|s| {
                    s.len() <= 2048
                        && Path::new(s).is_absolute()
                        && !s.chars().any(char::is_control)
                }) =>
        {
            serde_json::to_vec(&(provider.names().0, id, cwd, path))?
        }
        // An unsupported replacement must invalidate the old target.
        _ => vec![],
    };
    let sender = UnixDatagram::unbound()?;
    sender.set_nonblocking(true)?;
    sender.send_to(&packet, socket)?;
    Ok(())
}

fn label(event: &HookEvent) -> Option<&'static str> {
    match event.hook_event_name.as_str() {
        "SessionStart" => Some("start"),
        "Interrupt" => Some("interrupted"),
        "UserPromptSubmit" => Some("prompt"),
        "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "PermissionDenied" => Some("working"),
        "PermissionRequest" => Some("approval"),
        "Notification" => match event.notification_type.as_deref()? {
            "permission_prompt" => Some("permission"),
            "idle_prompt" => Some("idle"),
            "elicitation_dialog" | "elicitation_url_dialog" => Some("question"),
            "elicitation_response" | "elicitation_complete" => Some("working"),
            _ => None,
        },
        "Stop" => Some("done"),
        "StopFailure" => Some("error"),
        "SessionEnd" => Some("end"),
        _ => None,
    }
}

// Never relay spool contents or arbitrary text to a terminal. Even a process
// with write access to the directory can only select one of these reports.
fn sequence(provider: Provider, label: &str) -> Option<String> {
    let (state, kind, notice) = match label {
        "start" | "interrupted" => ("idle", "", None),
        "prompt" | "working" => ("working", "", None),
        "approval" => ("blocked", ":kind=permission", Some("Approval needed")),
        "permission" => ("blocked", ":kind=permission", None),
        "question" => ("blocked", ":kind=question", Some("Input needed")),
        "idle" => ("idle", "", Some("Waiting for input")),
        "done" => ("done", "", Some("Response ready")),
        "error" => ("error", "", Some("Agent encountered an error")),
        "end" => ("clear", "", None),
        _ => return None,
    };
    let (id, app, _) = provider.names();
    let mut output = format!("\x1b]7501;state={state}:id=rmux-{id}:app={app}{kind}\x07");
    if let Some(notice) = notice {
        output.push_str(&format!("\x1b]777;notify;{app};{notice}\x07"));
    }
    Some(output)
}

fn settings(provider: Provider, executable: &Path) -> Result<Value, String> {
    let executable = executable.to_str().ok_or("rmuxctl path must be UTF-8")?;
    #[cfg(windows)]
    let executable = executable.replace('\\', "/");
    let (id, _, _) = provider.names();
    let command = format!("'{}' {id}-hook", executable.replace('\'', "'\\''"));
    let (events, timeout) = match provider {
        Provider::Claude => (EVENTS, 5),
        Provider::Codex => (CODEX_EVENTS, 2),
    };
    let hooks: serde_json::Map<String, Value> = events
        .iter()
        .map(|event| {
            (
                (*event).into(),
                json!([
                    {"hooks":[{"type":"command", "command":command, "timeout":timeout}]}
                ]),
            )
        })
        .collect();
    Ok(json!({"hooks":hooks}))
}

fn usage_settings(
    settings: &mut Value,
    provider: Provider,
    executable: &Path,
) -> Result<(), String> {
    let path = executable.to_str().ok_or("rmuxctl path must be UTF-8")?;
    let command = format!(
        "'{}' {}-usage",
        path.replace('\'', "'\\''"),
        provider.names().0
    );
    match provider {
        Provider::Claude => settings["statusLine"] = json!({"type":"command","command":command}),
        Provider::Codex => {
            settings["hooks"]["PostModelRequest"] =
                json!([{"hooks":[{"type":"command","command":command,"timeout":2}]}])
        }
    }
    Ok(())
}
pub fn codex_hooks(usage: bool) -> Result<Value, String> {
    if !cfg!(unix) {
        return Err("Codex hook generation currently supports Unix shells".into());
    }
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    let mut config = settings(Provider::Codex, &executable)?;
    if usage {
        usage_settings(&mut config, Provider::Codex, &executable)?;
    }
    Ok(config)
}

pub fn hook(provider: Provider) -> Result<i32, String> {
    // Hook exit 2 can affect a tool decision. Status reporting is advisory,
    // including when the launcher is gone or the temporary volume is full.
    if let Some(directory) = std::env::var_os(provider.names().2).filter(|path| !path.is_empty()) {
        let _ = publish(Path::new(&directory), std::io::stdin().lock(), provider);
    }
    Ok(0)
}

fn correlation(value: Option<&str>) -> u64 {
    let mut key = DefaultHasher::new();
    value.hash(&mut key);
    key.finish()
}

fn publish(directory: &Path, input: impl Read, _provider: Provider) -> std::io::Result<()> {
    let timestamp = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    const MAX_INPUT: u64 = 16 * 1024 * 1024;
    let mut reader = std::io::BufReader::new(input).take(MAX_INPUT + 1);
    let Ok(event) = serde_json::from_reader::<_, HookEvent>(&mut reader) else {
        return Ok(());
    };
    if reader.limit() == 0 {
        return Ok(());
    }
    if event.hook_event_name == "SessionStart"
        && std::env::var_os(rmux_protocol::USAGE_CHANNEL).is_some()
    {
        let source = if _provider == Provider::Codex {
            rmux_protocol::USAGE_CODEX
        } else {
            rmux_protocol::USAGE_CLAUDE
        };
        super::usage::reset(source);
    }
    let Some(label) = label(&event) else {
        return Ok(());
    };
    #[cfg(unix)]
    if let Some(socket) = std::env::var_os(rmux_protocol::RESUME_CHANNEL) {
        let _ = send_identity(Path::new(&socket), _provider, &event);
    }
    // Correlation within this launch only. This is not authentication. Never
    // put a session ID, prompt, tool input or notification body on disk.
    let session = correlation(event.session_id.as_deref());
    let turn = event
        .turn_id
        .as_deref()
        .filter(|id| !id.is_empty())
        .map(|id| format!("{:016x}", correlation(Some(id))))
        .unwrap_or_default();
    let prefix = format!("{timestamp:039}.{session:016x}.{turn}.{label}.");
    // Empty markers have no partial payload. Keep the random suffix so two
    // identical reports in the same clock tick cannot overwrite each other.
    let file = tempfile::Builder::new()
        .prefix(&prefix)
        .tempfile_in(directory)?;
    let ready = directory.join(format!(
        "{}.ready",
        file.path().file_name().unwrap().to_string_lossy()
    ));
    file.persist_noclobber(ready)?;
    Ok(())
}

#[derive(Default)]
struct Reports {
    provider: Provider,
    session: Option<u64>,
    turn: Option<u64>,
    interrupted: bool,
    ended: bool,
    last: u128,
}

impl Reports {
    fn accept(&mut self, name: &str) -> Option<String> {
        let mut parts = name.strip_suffix(".ready")?.split('.');
        let timestamp = parts.next()?.parse::<u128>().ok()?;
        let session = u64::from_str_radix(parts.next()?, 16).ok()?;
        let turn = match parts.next()? {
            "" => None,
            id => Some(u64::from_str_radix(id, 16).ok()?),
        };
        let label = parts.next()?;
        let output = sequence(self.provider, label)?;
        if timestamp < self.last {
            return None;
        }
        if label != "start" && (self.ended || self.session.is_some_and(|s| s != session)) {
            return None;
        }
        if self.provider == Provider::Codex {
            match label {
                "start" | "end" => {
                    self.turn = None;
                    self.interrupted = false;
                }
                "prompt" => {
                    self.turn = turn;
                    self.interrupted = false;
                }
                // Only prompt submission establishes a new turn. Without a
                // prompt (e.g. newly trusted hooks), keep accepting reports.
                _ if turn.is_some()
                    && self.turn.is_some()
                    && (self.turn != turn || self.interrupted) =>
                {
                    return None;
                }
                "interrupted" if turn.is_some() => {
                    self.turn = turn;
                    self.interrupted = true;
                }
                // Stop hooks can continue a turn, so Stop alone never retires it.
                _ => {}
            }
        }
        self.session = Some(session);
        self.ended = label == "end";
        self.last = timestamp;
        Some(output)
    }

    fn drain(&mut self, directory: &Path, mut output: impl Write) -> std::io::Result<()> {
        let mut files = Vec::new();
        for entry in std::fs::read_dir(directory)? {
            let entry = entry?;
            if entry.file_name().as_encoded_bytes().ends_with(b".ready")
                && entry.file_type()?.is_file()
            {
                files.push(entry.file_name());
            }
        }
        files.sort_unstable();
        for file in files {
            if let Some(sequence) = file.to_str().and_then(|name| self.accept(name)) {
                output.write_all(sequence.as_bytes())?;
            }
            std::fs::remove_file(directory.join(file))?;
        }
        output.flush()
    }
}

// Catch (rather than ignore) terminal interrupts in the supervisor. exec resets
// caught handlers in the child, which still receives the foreground-group signal.
#[cfg(unix)]
struct InterruptGuard(Vec<(i32, libc::sigaction)>);
#[cfg(unix)]
impl InterruptGuard {
    fn new() -> Result<Self, String> {
        extern "C" fn caught(_: i32) {}
        let mut guard = Self(Vec::new());
        for signal in [libc::SIGINT, libc::SIGQUIT] {
            // SAFETY: initialized sigaction structures and a static signal-safe handler.
            unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                let mut previous: libc::sigaction = std::mem::zeroed();
                action.sa_sigaction = caught as *const () as usize;
                libc::sigemptyset(&mut action.sa_mask);
                if libc::sigaction(signal, &action, &mut previous) != 0 {
                    return Err(std::io::Error::last_os_error().to_string());
                }
                guard.0.push((signal, previous));
            }
        }
        Ok(guard)
    }
}
#[cfg(unix)]
impl Drop for InterruptGuard {
    fn drop(&mut self) {
        for (signal, action) in &self.0 {
            // SAFETY: restore the disposition saved by this guard.
            unsafe {
                libc::sigaction(*signal, action, std::ptr::null_mut());
            }
        }
    }
}

#[cfg(windows)]
struct InterruptGuard;
#[cfg(windows)]
#[link(name = "Kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}
#[cfg(windows)]
unsafe extern "system" fn console_interrupt(event: u32) -> i32 {
    i32::from(event == 0 || event == 1)
}
#[cfg(windows)]
impl InterruptGuard {
    fn new() -> Result<Self, String> {
        // SAFETY: static callback; child processes do not inherit handler functions.
        if unsafe { SetConsoleCtrlHandler(Some(console_interrupt), 1) } == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(Self)
    }
}
#[cfg(windows)]
impl Drop for InterruptGuard {
    fn drop(&mut self) {
        // SAFETY: unregister the same static callback.
        unsafe {
            SetConsoleCtrlHandler(Some(console_interrupt), 0);
        }
    }
}

pub fn launch(provider: Provider, args: &[OsString]) -> Result<i32, String> {
    launch_at(provider, args, Path::new(provider.names().0), None)
}

#[cfg(unix)]
fn scheduled_window(start: &OsString, end: &OsString) -> Result<std::ops::Range<u64>, String> {
    let seconds = |value: &OsString| {
        value
            .to_str()
            .and_then(|s| s.parse::<u64>().ok())
            .ok_or_else(|| "Invalid scheduled launch window.".to_owned())
    };
    let window = seconds(start)?..seconds(end)?;
    // A workflow can advance at most 24 hours from its first due minute.
    if window.is_empty() || window.end - window.start > 86_400 {
        return Err("Invalid scheduled launch window.".into());
    }
    Ok(window)
}

#[cfg(unix)]
pub fn scheduled(args: &[OsString]) -> Result<i32, String> {
    let [name, path, expected, start, end, rest @ ..] = args else {
        return Err("Missing scheduled provider details.".into());
    };
    let provider = match name.to_str() {
        Some("codex") => Provider::Codex,
        Some("claude") => Provider::Claude,
        _ => return Err("Unknown scheduled provider.".into()),
    };
    let path = Path::new(path);
    if !path.is_absolute() || path.file_name() != Some(name.as_os_str()) {
        return Err("Invalid scheduled provider path.".into());
    }
    let prompt = match rest {
        [prompt] => prompt,
        [flag, model, prompt]
            if flag == "--model"
                && model
                    .to_str()
                    .is_some_and(rmux_protocol::valid_scheduled_model) =>
        {
            prompt
        }
        _ => return Err("Invalid scheduled provider arguments.".into()),
    };
    if !prompt.to_str().is_some_and(|s| {
        !s.trim().is_empty() && !s.trim_start().starts_with('-') && s.len() <= 8192
    }) {
        return Err("Invalid scheduled prompt.".into());
    }
    // The private schedule protocol carries a validated prompt separately
    // from any reviewed options. Keep it positional at the provider boundary.
    let mut args = rest[..rest.len() - 1].to_vec();
    args.push("--".into());
    args.push(prompt.clone());
    let window = scheduled_window(start, end)?;
    launch_at(provider, &args, path, Some((expected, window)))
}

fn launch_at(
    provider: Provider,
    args: &[OsString],
    program: &Path,
    expected: Option<(&OsString, std::ops::Range<u64>)>,
) -> Result<i32, String> {
    let (id, _, channel) = provider.names();
    let verify = || -> Result<(), String> {
        #[cfg(unix)]
        if let Some((expected, window)) = &expected {
            use std::os::unix::fs::PermissionsExt;
            if !program.metadata().is_ok_and(|file| {
                file.is_file()
                    && file.permissions().mode() & 0o111 != 0
                    && expected
                        .to_str()
                        .is_some_and(|s| s == rmux_protocol::scheduled_identity(&file))
            }) {
                return Err(
                    "Scheduled provider changed or disappeared. Review the launch again.".into(),
                );
            }
            // Startup may have stalled or slept since the desktop committed
            // the task. Recheck wall time here, after hook and file setup.
            let now = SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .map_err(|_| "Could not verify scheduled launch time.")?;
            if !window.contains(&now.as_secs()) {
                return Err("Outside the approved launch window. No agent started. Review the task before retrying.".into());
            }
        }
        #[cfg(not(unix))]
        let _ = expected;
        Ok(())
    };
    // Keep the reviewed alias for providers installed through named shims.
    // Absolute scheduled paths never fall back to another PATH entry.
    let mut command = std::process::Command::new(program);
    command.env_remove(channel);
    if !provider.enabled(args) {
        command.args(args);
        verify()?;
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            return Err(command.exec().to_string());
        }
        #[cfg(not(unix))]
        {
            return command
                .status()
                .map(|s| s.code().unwrap_or(1))
                .map_err(|e| e.to_string());
        }
    }
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(std::fs::Permissions::from_mode(0o700));
    }
    let directory = builder
        .prefix(&format!("rmux-{id}-"))
        .tempdir()
        .map_err(|e| e.to_string())?;
    if provider == Provider::Claude {
        let mut hooks = settings(
            provider,
            &std::env::current_exe().map_err(|e| e.to_string())?,
        )?;
        if cfg!(unix) && std::env::var_os(rmux_protocol::USAGE_CHANNEL).is_some() {
            usage_settings(
                &mut hooks,
                provider,
                &std::env::current_exe().map_err(|e| e.to_string())?,
            )?;
        }
        command.arg("--settings").arg(hooks.to_string());
    }
    #[cfg(any(unix, windows))]
    let _interrupts = InterruptGuard::new()?;
    // A shared Codex server can retain the first launcher's hook sockets.
    // Older clients lack this flag, so keep the CLI arguments unchanged
    // unless the user explicitly requests a process-local server.
    if provider == Provider::Codex
        && std::env::var("RMUX_CODEX_NO_DAEMON").as_deref() == Ok("1")
        && !args.iter().take_while(|arg| *arg != "--").any(|arg| {
            arg == "--no-daemon"
                || arg == "--remote"
                || arg.to_string_lossy().starts_with("--remote=")
        })
    {
        command.arg("--no-daemon");
    }
    command.args(args).env(channel, directory.path());
    verify()?;
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    let mut reports = Reports {
        provider,
        ..Default::default()
    };
    let clear = format!("\x1b]7501;state=clear:id=rmux-{id}\x07");
    let result = loop {
        if reports
            .drain(directory.path(), std::io::stdout().lock())
            .is_err()
        {
            // Losing the status channel must never terminate a running agent.
            let _ = std::io::stdout().write_all(clear.as_bytes());
            break child
                .wait()
                .map(|s| s.code().unwrap_or(1))
                .map_err(|e| e.to_string());
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let _ = reports.drain(directory.path(), std::io::stdout().lock());
                break Ok(status.code().unwrap_or(1));
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(100)),
            Err(error) => break Err(error.to_string()),
        }
    };
    let _ = std::io::stdout().write_all(clear.as_bytes());
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifecycle_and_untrusted_content() {
        let label = |value: &Value| super::label(&serde_json::from_value(value.clone()).unwrap());
        for (event, state) in [
            ("SessionStart", "idle"),
            ("UserPromptSubmit", "working"),
            ("PreToolUse", "working"),
            ("PostToolUse", "working"),
            ("PostToolUseFailure", "working"),
            ("PermissionDenied", "working"),
            ("PermissionRequest", "blocked"),
            ("Stop", "done"),
            ("StopFailure", "error"),
            ("SessionEnd", "clear"),
        ] {
            let output =
                label(&json!({"hook_event_name": event, "message":"\u{1b}]52;c;secret\u{7}"}))
                    .and_then(|name| sequence(Provider::Claude, name))
                    .unwrap();
            assert!(output.contains(&format!("state={state}")));
            assert!(!output.contains("secret"));
        }
        assert!(label(&json!({"hook_event_name":"SubagentStop"})).is_none());
        assert!(
            label(&json!({"hook_event_name":"Notification","notification_type":"idle_prompt"}))
                .and_then(|name| sequence(Provider::Claude, name))
                .unwrap()
                .contains("Waiting for input")
        );
    }
    #[test]
    fn agent_usage_settings_are_opt_in_and_preserve_hooks() {
        let path = Path::new("/a b/it's/rmuxctl");
        let mut claude = settings(Provider::Claude, path).unwrap();
        let original = claude["hooks"].clone();
        assert!(claude.get("statusLine").is_none());
        usage_settings(&mut claude, Provider::Claude, path).unwrap();
        assert_eq!(claude["hooks"], original);
        assert_eq!(
            claude["statusLine"]["command"],
            r"'/a b/it'\''s/rmuxctl' claude-usage"
        );
        let mut codex = settings(Provider::Codex, path).unwrap();
        assert!(codex["hooks"].get("PostModelRequest").is_none());
        usage_settings(&mut codex, Provider::Codex, path).unwrap();
        assert_eq!(
            codex["hooks"]["PostModelRequest"][0]["hooks"][0]["command"],
            r"'/a b/it'\''s/rmuxctl' codex-usage"
        );
    }
    #[test]
    fn settings_preserve_shell_quoting() {
        let settings = settings(Provider::Claude, Path::new("/a b/it's/rmuxctl")).unwrap();
        assert_eq!(
            settings["hooks"]["Stop"][0]["hooks"][0]["command"],
            "'/a b/it'\\''s/rmuxctl' claude-hook"
        );
        assert_eq!(settings["hooks"].as_object().unwrap().len(), EVENTS.len());
    }
    #[cfg(unix)]
    #[test]
    fn agent_resume_channel_only_sends_session_start_metadata() {
        use std::os::unix::{fs::PermissionsExt, net::UnixDatagram};
        let dir = tempfile::Builder::new()
            .prefix(rmux_protocol::RESUME_PREFIX)
            .permissions(std::fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")
            .unwrap();
        let path = dir.path().join("r");
        let rx = UnixDatagram::bind(&path).unwrap();
        rx.set_nonblocking(true).unwrap();
        let id = "019548e5-3344-7ed9-8912-aabbccddeeff";
        let mut event:HookEvent=serde_json::from_value(json!({"hook_event_name":"SessionStart","session_id":id,"cwd":"/work","transcript_path":"/test.jsonl","prompt":"SECRET","message":"PRIVATE"})).unwrap();
        let mut buf = [0u8; 512];
        send_identity(&path, Provider::Codex, &event).unwrap();
        let n = rx.recv(&mut buf).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&buf[..n]).unwrap(),
            json!(["codex", id, "/work", "/test.jsonl"])
        );
        event.agent_id = Some("child".into());
        send_identity(&path, Provider::Claude, &event).unwrap();
        event.agent_id = None;
        event.hook_event_name = "Stop".into();
        send_identity(&path, Provider::Codex, &event).unwrap();
        assert_eq!(
            rx.recv(&mut buf).unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        event.hook_event_name = "SessionStart".into();
        event.session_id = Some("--last".into());
        send_identity(&path, Provider::Codex, &event).unwrap();
        assert_eq!(rx.recv(&mut buf).unwrap(), 0);
    }
    #[test]
    fn published_events_are_complete_and_removed() {
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("partial"), "partial").unwrap();
        std::fs::write(directory.path().join("event.ready"), "").unwrap();
        std::fs::write(directory.path().join("unknown.ready"), b"untrusted").unwrap();
        let mut output = Vec::new();
        let event = json!({"hook_event_name":"Notification","notification_type":"elicitation_dialog","session_id":"private","message":"secret"});
        publish(
            directory.path(),
            event.to_string().as_bytes(),
            Provider::Claude,
        )
        .unwrap();
        Reports::default()
            .drain(directory.path(), &mut output)
            .unwrap();
        assert_eq!(
            output,
            sequence(Provider::Claude, "question").unwrap().as_bytes()
        );
        assert!(directory.path().join("partial").exists());
        assert!(!directory.path().join("event.ready").exists());
    }

    #[test]
    fn hook_ignores_ambiguous_or_incomplete_reports() {
        let directory = tempfile::tempdir().unwrap();
        for input in [
            r#"{"hook_event_name":"Stop","hook_event_name":"PermissionRequest"}"#,
            r#"{"hook_event_name":"Stop","session_id":123}"#,
            r#"{"hook_event_name":"Stop","tool_response":"unfinished"#,
            r#"{"hook_event_name":"Stop"} trailing"#,
        ] {
            publish(directory.path(), input.as_bytes(), Provider::Claude).unwrap();
        }
        assert_eq!(directory.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn delayed_hooks_cannot_resurrect_a_replaced_or_ended_session() {
        let mut reports = Reports::default();
        assert!(reports.accept("1.a..start.x.ready").is_some());
        assert!(reports.accept("3.b..start.x.ready").is_some());
        assert!(reports.accept("4.a..approval.x.ready").is_none());
        assert!(reports.accept("5.a..end.x.ready").is_none());
        assert!(reports.accept("6.b..working.x.ready").is_some());
        assert!(reports.accept("2.a..start.x.ready").is_none());
        assert!(reports.accept("7.b..end.x.ready").is_some());
        assert!(reports.accept("8.b..done.x.ready").is_none());
        assert!(reports.accept("9.c..start.x.ready").is_some());
    }

    #[test]
    fn codex_drops_old_turn_updates_but_allows_stop_hook_continuation() {
        let mut reports = Reports {
            provider: Provider::Codex,
            ..Default::default()
        };
        for event in [
            "1.a.1.prompt.x.ready",
            "2.a.1.done.x.ready",
            "3.a.1.working.x.ready",
            "4.a.2.prompt.x.ready",
        ] {
            assert!(reports.accept(event).is_some(), "{event}");
        }
        for event in [
            "5.a.1.done.x.ready",
            "6.a.1.approval.x.ready",
            "7.a.1.interrupted.x.ready",
        ] {
            assert!(reports.accept(event).is_none(), "{event}");
        }
        assert!(reports.accept("8.a.2.interrupted.x.ready").is_some());
        assert!(reports.accept("9.a.2.done.x.ready").is_none());
        assert!(reports.accept("10.a.2.working.x.ready").is_none());
        assert!(reports.accept("11.a.3.prompt.x.ready").is_some());
        assert!(reports.accept("12.a.3.done.x.ready").is_some());
        assert!(reports.accept("13.a..end.x.ready").is_some());
    }

    #[test]
    fn codex_unidentified_turns_and_session_replacement() {
        let mut reports = Reports {
            provider: Provider::Codex,
            ..Default::default()
        };
        for event in [
            "1.a.1.prompt.x.ready",
            "2.a..working.x.ready",
            "3.a..prompt.x.ready",
            "4.a.2.done.x.ready",
            "5.b..start.x.ready",
            "6.b.3.approval.x.ready",
        ] {
            assert!(reports.accept(event).is_some(), "{event}");
        }
        assert!(reports.accept("7.a.1.prompt.x.ready").is_none());
    }

    #[test]
    fn codex_review_config_is_scoped_and_contains_no_decisions() {
        let config = settings(Provider::Codex, Path::new("/a b/it's/rmuxctl")).unwrap();
        let hooks = config["hooks"].as_object().unwrap();
        assert_eq!(hooks.len(), CODEX_EVENTS.len());
        for name in CODEX_EVENTS {
            assert_eq!(
                hooks[*name],
                json!([{"hooks":[{"type":"command","timeout":2,"command":"'/a b/it'\\''s/rmuxctl' codex-hook"}]}])
            );
        }
        let mut reports = Reports {
            provider: Provider::Codex,
            ..Default::default()
        };
        let approval = reports.accept("1.a..approval.x.ready").unwrap();
        assert!(approval.contains("id=rmux-codex:app=Codex:kind=permission"));
        assert!(approval.contains("notify;Codex;Approval needed"));
        assert!(
            reports
                .accept("2.a..interrupted.x.ready")
                .unwrap()
                .contains("state=idle")
        );
    }
}
