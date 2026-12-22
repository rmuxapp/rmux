# CLI and automation reference

[← User guide](../user-guide.md)

## On this page

- [Open or reuse a named workspace](#open-or-reuse-a-named-workspace)
- [Merge workspaces from scripts](#merge-workspaces-from-scripts)
- [Capture terminal output](#capture-terminal-output)
- [Pipe captured output](#pipe-captured-output)
- [Live stdio automation](#live-stdio-automation)
- [Unix socket automation](#unix-socket-automation)
- [Command-line client](#command-line-client)
- [Shell completion](#shell-completion)
- [Run rmuxctl](#run-rmuxctl)
- [Create splits](#create-splits)
- [Move and join panes](#move-and-join-panes)
- [Send keys and pasted text](#send-keys-and-pasted-text)
- [Send and list notifications](#send-and-list-notifications)
- [Replay events](#replay-events)
- [Create and close workspaces](#create-and-close-workspaces)
- [List windows, workspaces and groups](#list-windows-workspaces-and-groups)
- [Select workspaces and focus terminals](#select-workspaces-and-focus-terminals)
- [Send and read terminal text](#send-and-read-terminal-text)
- [Memory and output APIs](#memory-and-output-apis)
- [Move terminals and zoom panes](#move-terminals-and-zoom-panes)
- [Window and workspace metadata](#window-and-workspace-metadata)
- [Quit through RPC](#quit-through-rpc)
- [Mark a notification read](#mark-a-notification-read)
- [Resize panes through RPC](#resize-panes-through-rpc)
- [Equalize panes from scripts](#equalize-panes-from-scripts)
- [Swap panes through RPC](#swap-panes-through-rpc)

## Open or reuse a named workspace

On macOS, VS Code's built-in external-terminal command can open a project
directly. Set this in VS Code User Settings:

```json
"terminal.external.osxExec": "/Applications/rmux.app"
```

Use the standard **Cmd+Shift+C** shortcut. Remove any user keybinding that
redirects it to a task. VS Code passes the project folder to macOS; rmux opens
or reuses a workspace named after that folder and brings its window forward.
No extension, extra flags, tasks, or socket configuration are needed. This
requires the native folder-open support added after v0.1.6.

The same behavior works with `open -a rmux.app /absolute/project/folder`.
Folder names are matched exactly after normalization; duplicate workspace names
produce an error. Projects with identical folder names share the same name.
Creation uses the supplied directory; reusing preserves the existing terminals
and their working directories. Only local folders are accepted.

For custom workspace names or other callers, use the socket command below.

From an editor terminal or command launcher, use:

```sh
rmuxctl --socket /absolute/path/to/rpc.sock open-workspace \
  --name "my-project" --cwd /absolute/path/to/my-project --activate
```

rmux must already be running with [socket automation](#unix-socket-automation)
enabled. You can omit `--socket` when the caller has `RMUX_SOCKET_DIR` set.

For all VS Code projects, use **Tasks: Open User Tasks** and add the task below.
For a project-only setup, put it in `.vscode/tasks.json`. Enable the socket below,
set `--socket` to your actual endpoint, and ensure `rmuxctl` is
on the editor's PATH (or use its absolute path). On macOS, the bundled client is
`/Applications/rmux.app/Contents/MacOS/rmuxctl`.

```json
{
  "version": "2.0.0",
  "tasks": [{
    "label": "Open project in rmux",
    "type": "process",
    "command": "rmuxctl",
    "args": [
      "--socket", "/absolute/path/to/automation/rpc.sock",
      "open-workspace", "--name", "${workspaceFolderBasename}",
      "--cwd", "${workspaceFolder}", "--activate"
    ],
    "problemMatcher": []
  }]
}
```

A process task passes project paths literally, including spaces. Run it through
**Tasks: Run Task**, or bind VS Code's `workbench.action.tasks.runTask` command to
`"args": "Open project in rmux"` in your keyboard shortcuts. Projects with the
same folder basename share a name; use a unique literal name when needed.

The command selects an existing workspace with the same name, preserving its
terminals, running processes, layout and directory. If none exists, it creates
one with the supplied `--cwd`. Creation options never modify a reused workspace.
Names use the same normalization as workspace creation and are case-sensitive.
The response includes the workspace/window IDs and `reused: true` or `false`.

Lookup covers all normal windows. Duplicate names return an ambiguity error;
add `--window ID` to restrict both lookup and creation to one window, or rename
duplicates. With no match and no explicit window, creation uses the active rmux
window when available, otherwise an existing normal window. Busy destinations
return an error. `--activate` brings the destination window forward; without it,
the workspace is selected without requesting OS activation. This command does
not launch rmux when it is closed.

The corresponding RPC is `workspace.open`, with required `name`, optional
`window_id`, absolute `cwd`, and `activate`. Selection defaults to true; raw RPC
can use `focus: false`. Optional `description` and `ssh_destination` also apply
only to newly created workspaces. Requests use the existing serialized workspace
startup path, so repeated open calls do not independently create duplicates.

For the return shortcut, configure a [background command](settings.md#background-commands-and-app-shortcuts)
that focuses your editor. This keeps editor launching separate from workspace
identity and works with any configured executable.

## Merge workspaces from scripts

CLI: `rmuxctl merge-workspace --workspace SOURCE_ID --target-workspace DEST_ID`
uses the same guarded transfer path. It selects the destination inside the
app; add `--activate` to activate the OS window. Raw RPC is `workspace.merge`
with `workspace_id`, `target_workspace_id` and optional `activate`. Both IDs are
required; self-targets, unknown fields and stale targets fail without transfer.
Cross-window merges also reject destinations that would exceed 256 terminals. This is an rmux extension; no corresponding merge command appears in
the pinned cmux CLI/RPC inventory.

## Capture terminal output

`rmuxctl capture-pane --surface SURFACE_ID` returns visible text in a JSON
response. Add `--scrollback` for retained history, or `--lines 20` for the last
20 logical screen lines (which implies scrollback). Counts must be 1–65536.
Soft-wrapped rows are joined and unused trailing screen rows are omitted.
Interior blank lines and line breaks produced by explicit spaces are preserved. Output is capped at 1 MiB: check
`result.truncated` before treating it as complete. For an oversized tail, returned
text is the prefix of that requested tail range. Capture preserves selection,
focus and scroll position; a busy parser returns a retryable error. Explicit
surface IDs are required; implicit targets and workspace/window aliases remain
pending. Raw `surface.read_text` also accepts `lines` with `scope: "history"`.

## Pipe captured output

`rmuxctl pipe-pane --surface SURFACE_ID --lines 20 --command 'wc -l'` captures
the last 20 logical history lines and sends them once to a local `/bin/sh`
command as stdin. Omit `--lines` to capture all retained history; supported counts
are 1–65536. Quote
the command as one argument; a trailing quoted command is also accepted. The
command runs in the CLI's working directory and inherits its stdout/stderr.
By default, this returns command output and its exit status. Add `--json` to
print one JSON object with `exit_code`, `stdout`, `stderr`, `stdout_truncated`
and `stderr_truncated`. Each stream retains at most 1 MiB of bytes while excess
output is drained and discarded; invalid UTF-8 is replaced. The CLI still exits
with the child command status, including nonzero failures. Capture is capped at 1 MiB; truncation or RPC failure prevents
execution. Use `--selection` instead of `--lines` to send only the terminal
selection; add `--preserve-wraps` to retain its displayed soft-wrap boundaries.

These options use the same selection export as `read-screen`; they do not change
selection or focus. `--selection` and `--lines` cannot be combined.
The CLI waits for the command, with ordinary shell interruption for
long-running consumers. There is no future-output stream or app-side subprocess.
Windows shell execution and implicit workspace/window selectors remain pending.

## Live stdio automation

`rmux --rpc-stdio-live` launches the normal UI with automation on its
inherited stdin/stdout. It adds `window.list` and `workspace.list`, both with no
parameters, for all windows in that process. Window results contain IDs, workspace
counts and selected workspace IDs; workspace results include owning window ID,
zero-based sidebar index, metadata, selection, pin state, and pane/terminal counts.
IDs are opaque strings valid for that process lifetime, not saved-layout IDs.
Selected means the selected sidebar workspace, not OS keyboard focus. Queries
read cached UI state without terminal locks, scrollback extraction or focus changes.
Pipe IO runs on one worker; the UI request queue holds at most eight requests and
each reply waits at most five seconds. Error `-32000` indicates an unavailable/full
queue; `-32001` means the request expired or was canceled before execution.

If execution started but its reply is unavailable, `-32002` reports an unknown
outcome; inspect current state before retrying. Closing stdin
or breaking the stream detaches automation and leaves the windows running.
This launch mode can combine with `--layout PATH`, or with directory and startup
command options. Inspection flags remain incompatible. Stdio alone opens no socket
and does not attach to an existing process. Additional targeting, subscriptions
and cmux compatibility remain pending.
The native GUI-to-pipe path passed a macOS smoke check covering restored layouts,
zoom and target selection across two windows. Visual focus, OS activation and
other-platform acceptance remain pending. Reproduce with
`mise run smoke-live-rpc` on Unix with a usable GUI session.

`mise run smoke-live-sessions` additionally checks running shell state through tab,
workspace and workspace-merge transfers, including closure of emptied windows.
The fixture sets `RMUX_STARTUP_ACTIVATE=0` so startup does not take keyboard
focus from another application. This opt-in override also applies to layout and
session launches; ordinary launches still activate their windows. Explicit
automation requests with `activate: true` continue to activate a window.

When `RMUX_RENDER_METRICS` is set at launch, `surface.list` additionally includes
per-terminal `render_metrics`: cumulative paint/prepaint counts and timings,
parsed output bytes, output notifications, row reuse/rebuild counts, cache
releases, and busy counters. Reading them does not reset counters, write a file,
take an engine lock, or activate the window. Compare two snapshots of the same
surface to measure activity; these are internal render timings, not presentation
or input-to-photon latency. The fields are absent when diagnostics are disabled.

## Unix socket automation

To enable automation when launching rmux normally from Finder or a desktop
launcher, add an absolute path to Settings JSON and restart rmux:

```json
{"socket_directory": "/absolute/existing/parent/automation"}
```

This is opt-in: `null` or omission leaves the socket disabled unless the environment
variable is set. `RMUX_SOCKET_DIR` takes precedence over the file. Reloading
settings does not replace a live endpoint; changing this setting requires a
restart. The CLI still needs `--socket PATH/rpc.sock` or its own `RMUX_SOCKET_DIR`.
It does not read rmux's settings automatically. Do not create the endpoint directory
in advance; rmux creates it privately and removes it on normal quit.

If startup reports that the automation directory already exists, another running
instance may own it. This commonly happens when launching `mise run run` while
the installed app is open: both use the same saved settings. Quit the other
instance first, or give development a separate unused directory, for example
`RMUX_SOCKET_DIR="$HOME/.rmux-automation-dev" mise run run`. Existing paths are
never automatically removed or replaced, including files and symlinks.

Alternatively, for opt-in Unix socket automation, launch with
`RMUX_SOCKET_DIR=/absolute/new-directory mise run run`. The parent must exist;
the endpoint directory must not. Connect to `rpc.sock` inside it using the same
newline-delimited JSON-RPC protocol and live methods. This also works alongside
`--rpc-stdio-live`; clients share the bounded UI dispatcher. The directory is
mode 0700 and socket 0600. Same-user clients can control the app. At most eight
connections are served, with ten-second read and five-second write timeouts;
idle clients should reconnect. No idle polling or network listener is added.
Normal quit removes the endpoint if its identity still matches. After a crash,
choose a new directory or manually inspect/remove the stale one. Startup failures
appear in the app and are logged, leaving the GUI running without the socket. Windows named pipes and
caller-scoped permissions remain pending. `mise run smoke-socket` checks two live
clients, shared mutations, reconnection and normal-quit cleanup on macOS/Unix.

## Command-line client

Build the lightweight external client with `mise exec -- cargo build -p rmux-cli`.
`rmuxctl help COMMAND` or `rmuxctl COMMAND --help` shows command-specific usage
without a socket or a running app. A leading `--socket PATH` is also accepted for
help without opening that path. `rmuxctl --version` prints the client build version.
Help flags are recognized in these dedicated forms; text after `--` remains literal
input for commands such as `send`.

Connection failures identify the endpoint and state that no request was sent.
Check the running app, configured socket path and current-user permissions.
Once sending starts, a timeout, broken connection or malformed reply can leave
the result unknown. Inspect app state before repeating a command that changes it;
rmuxctl does not automatically retry. Transport failures exit with code 2 and
write diagnostics to stderr, leaving stdout for JSON responses.

## Shell completion

`rmuxctl completions bash|zsh|fish` prints shell setup without requiring a running
app or `RMUX_SOCKET_DIR`. With `rmuxctl` on your PATH, enable it for the current shell:

```sh
# Bash
source <(rmuxctl completions bash)
# Zsh (after compinit in your shell setup)
source <(rmuxctl completions zsh)
# Fish
rmuxctl completions fish | source
```

The scripts complete supported friendly command names, command-specific flags,
`--focus`/`--zoomed` boolean values, directions and supported `read-events --kind`
values. Event names come from the same protocol list as server capabilities;
already-selected kinds are omitted. Completion uses the installed CLI version.
The scripts do not contact rmux, enumerate live IDs, or
complete raw RPC JSON. Save the generated script in your shell's startup setup
if you want it enabled in later sessions. Bash and Zsh wrapper handling has been
checked locally; Fish runtime verification remains pending.

## Run rmuxctl

The macOS bundle also includes it at `Contents/MacOS/rmuxctl`, without a global
install or PATH change. It has no desktop renderer or terminal-engine dependency:

```sh
target/debug/rmuxctl --socket /absolute/new-directory/rpc.sock workspace.list
target/debug/rmuxctl --socket /absolute/new-directory/rpc.sock workspace.rename '{"workspace_id":"ID_FROM_LIST","name":"Build"}'
```

Alternatively, export `RMUX_SOCKET_DIR` and omit `--socket`. The client prints the
complete JSON-RPC reply; exit status is 0 for success, 1 for an RPC error and 2
for usage/transport failure. It never retries mutations automatically because a
lost reply can have an unknown outcome. Requests are capped at 64 KiB and replies
at 8 MiB. Alongside raw method calls, the client supports `list-windows`, `list-workspaces`,
`list-panes`, `list-panels`, `select-workspace --workspace ID`,
`rename-workspace --workspace ID NAME`, `focus-panel --panel ID`,
`send --surface ID [--paste] TEXT`, and `read-screen --surface ID` (optionally `--scrollback`
or `--selection`). Select/focus accept `--activate` to request OS activation;
otherwise they change the target selection without requesting OS activation.

Use `--` before positional text starting with a dash. All output remains JSON.
Lists cover the whole process by default. Narrow workspace/pane/panel lists with
`--window ID`; pane/panel lists also accept `--workspace ID`. Combined filters
intersect, and a well-formed missing or mismatched target produces an empty list.
Malformed IDs and unsupported filters are errors. Filtering does not focus or
create anything. Ref/index resolution, implicit caller targets and the rest of
the cmux CLI remain pending. Unsupported flags
are rejected rather than ignored.

## Create splits

Use `split-pane` to create a new terminal beside an explicit pane:

```sh
rmuxctl split-pane --pane PANE_ID --direction right --focus false
# Equivalent raw RPC:
rmuxctl pane.split '{"pane_id":"PANE_ID","direction":"right","focus":false}'
```

Add `--ssh DESTINATION` (`ssh_destination` in RPC) to create a separate SSH session
in the new pane. For example, `rmuxctl split-pane --pane PANE_ID --direction right --ssh production`.
Both local and SSH RPC splits run PTY startup and first-frame/color preparation in the background; completion
rechecks the target and limits. Color changes during startup are applied before insertion.
An unavailable executable leaves the source process and layout intact. A successful
reply means the SSH client was started, not that remote authentication succeeded.
Without this option, RPC splitting creates a local shell even beside an SSH tab.
The optional cwd is always a local launch directory, never a remote path.


Use `left` or `right` for a side-by-side split, and `up` or `down` for a stacked
split. The new pane appears on the requested side of the target. Optional `--cwd` (`cwd` in RPC)
must be absolute; otherwise the new terminal inherits the target pane's cached
working directory. Its font settings follow that pane too. The reply contains
`pane_id`, `surface_id`, and `workspace_id` for subsequent layout operations.
Focus stays unchanged by default; `focus:true` selects the new terminal and
`activate:true` additionally activates its window. Successful splitting exits
pane zoom. A failed shell start preserves the existing split tree and zoom.

RPC creation is limited to 64 panes per workspace and respects busy-window guards.
Interactive and RPC split creation, including Break Tab, stop at 32 nested splits, matching saved-layout
validation; shallower sibling panes remain splittable.

## Move and join panes

Live layout commands use explicit IDs from the list commands:

```sh
rmuxctl move-panel --panel SURFACE_ID --workspace DESTINATION_WORKSPACE_ID
rmuxctl move-workspace --workspace WORKSPACE_ID --window DESTINATION_WINDOW_ID
rmuxctl set-pane-zoom --pane PANE_ID --zoomed true
```

Moves reuse the existing transfer operations and preserve running terminal
processes. They select the destination; pass `--activate` to additionally request
OS window activation. Zoom accepts an explicit `true` or `false`; enabling it
selects that pane's terminal within its window without requesting OS activation.
Busy, missing and invalid destinations retain the RPC error behavior. These are
rmux command forms, not a claim of complete cmux CLI compatibility.

## Focus history (v0.1.4+)

Use `rmuxctl focus-back --window ID` or `rmuxctl focus-forward --window ID`.
Both support `--activate` and offline shell completion. Obtain the window ID
from `rmuxctl list-windows`; neither command assumes a currently focused window.

`window.focus_history` takes an explicit `window_id`, a `direction` of `back`
or `forward`, and optional `activate: true`. It navigates the same per-window
terminal history as the menu actions, skipping closed terminals. Example:

```sh
rmuxctl window.focus_history '{"window_id":"4294967297","direction":"back"}'
```

The result contains `window_id`, `moved`, and the destination `surface_id`.
At the history boundary, `moved` is false and `surface_id` is null; no focus or
OS activation changes. Busy windows return `-32003`, missing windows `-32004`,
and invalid IDs/directions/fields `-32602`. Activation is opt-in and only occurs
when navigation moves. This changes focus, not the terminal's shell history.

## Send keys and pasted text

`send-key --surface ID KEY` sends one symbolic press/release tap, for example
`Enter`, `Escape`, `Up`, `F5`, `Ctrl-c`, `Alt-Left` or `Shift-Tab`. The CLI also
accepts C-/M-/S- modifier prefixes, Return/Esc/BSpace aliases, and single Unicode
characters. It uses the terminal's negotiated keyboard encoding, not hard-coded
escape sequences, and preserves focus/viewport. Raw `surface.send_key` takes
`surface_id`, a lowercase named `key` (or a literal character), and optional
`control`, `alt`, `shift` booleans. A busy parser returns `-32007` before queueing;
other input failures return `-32006`. Multi-key sequences, held keys and --force
semantics remain pending.

`send --paste` sets `paste:true` on `surface.send_text`. It uses Ghostty's current
bracketed-paste mode, preserves viewport/focus, and queues the complete encoded
payload before later input. Both raw and paste automation text are capped at
16 KiB UTF-8. A busy parser returns `-32007` without queueing input; an exited
terminal, pending paste or unavailable input queue returns `-32006`. No implicit
newline is appended. Without `--paste`, input retains the existing raw behavior.

## Send and list notifications

`notify --surface ID --title TITLE --body BODY` posts into rmux's existing
notification panel and unread indicators without changing focus. Each surface
retains up to 32 notifications, newest first within each terminal.
`dismiss-notification --surface ID --revision NUMBER` removes one message using
the exact identifiers returned by `list-notifications`. It returns
`dismissed:false` for an unknown, evicted, or already dismissed revision; it does
not clear newer messages or switch focus. Revisions are unsigned 64-bit integers.

`list-notifications` lists non-dismissed messages
and accepts optional `--window`/`--workspace` filters. These are in-app messages.
Optional OS banners are controlled by `native_notifications` and the notification
focus policy in Settings; OS permission and delivery support still apply.
The raw methods are
`notification.send`, `notification.list`, and `notification.dismiss`; dismissal
requires `surface_id` and the returned `revision`, and returns `dismissed:false`
if the message was dismissed, evicted by the history limit, or is unknown. Shell OSC notifications and RPC messages
share UI revisions while tracking shell updates independently. Titles/bodies are
bounded and control characters removed. The full cmux notify/reply/clear contract
is still pending. `surface.list` also includes its latest non-dismissed message
as `notification` (or null).

## Replay events

Use `rmuxctl system.capabilities` to discover the running app's event API. Its
`result.events` object lists the protocol version, supported kinds and filters,
page/retention/wait limits, gap reasons and whether push subscriptions exist.
Standalone discovery reports `events: null`; older releases may omit the field.
Check capabilities before using a kind that may not exist in an older app.

Read one page with the CLI:

```sh
rmuxctl read-events --limit 128
rmuxctl read-events --after 'CURSOR_FROM_PREVIOUS_RESULT' --wait-ms 3000
rmuxctl read-events --surface SURFACE_ID --kind surface.exited --wait-ms 3000
```

Commands print the JSON-RPC response, with the page under `result`. Keep the
returned `result.cursor` as a string; use it for subsequent calls. This command
reads one page unless `--follow` is supplied, and never retries failed requests. Offline help
and Bash/Zsh/Fish completions include its options.

Live stdio and Unix socket clients can call `events.read`:

```json
{"jsonrpc":"2.0","id":1,"method":"events.read","params":{"limit":128}}
```

The result contains `events`, `cursor`, `has_more` and `gap`. Pass the returned
cursor as `params.after` on your next request, including after reconnecting to
the same running app. Treat cursors as opaque strings. A request without `after`
starts at the oldest retained record. Limits are 1–128 (default 128); when
`has_more` is true, read the next page before waiting for new events.

To follow continuously from the CLI:

```sh
rmuxctl read-events --follow --kind workspace.created --kind workspace.closed
```

Each stdout line is a complete JSON-RPC response batch, flushed immediately.
The next request carries the printed batch's cursor. Empty timeout batches are
also printed as checkpoints; retention/restart gaps remain explicit in `result.gap`.
Following defaults to a 3,000 ms wait; `--wait-ms 0` is rejected with `--follow`.
Ctrl+C stops the client. RPC errors print once and exit 1; transport failures exit
2 without retrying. Resume with `--after` using the last printed cursor and the
same filters. A closed output pipe ends cleanly. Slow output consumers do not
hold a server subscription: the next read can report a retention gap instead.
This uses the existing bounded long-poll API, not a push subscription.

Filter with optional `surface_id`, `workspace_id` and `kinds` (an array of up to
16 distinct supported event names). All supplied filters must match; an empty
kinds array accepts all kinds. The CLI uses `--surface ID`, `--workspace ID` and
repeatable `--kind KIND`. Workspace filters select workspace lifecycle/location records,
not events from terminals inside that workspace. Supplying both resource IDs
therefore matches no current event kinds.
Unknown kinds and malformed IDs are rejected. IDs may refer to closed resources,
since their retained events remain readable. Cursors advance past skipped
records, so keep filters consistent while following a stream; changing filters
does not replay previously skipped events. `has_more` means more retained records
remain to scan, which may not match the filter. Waiting readers wake only for
matching events; a timeout can advance the cursor past unrelated activity.

Set `wait_ms` to an integer from 0 to 3000 (default 0) to wait for a change when
caught up. Available records and gap responses return immediately. A timeout
returns an empty page with the same cursor; otherwise the new page contains the
events that arrived. At most 16 reads may wait concurrently; excess waits return
RPC error `-32000`. Each waiter holds one coalesced wake-up, not a separate copy
of every event. Expiry or completion releases its slot. Disconnects may retain
a slot until the bounded wait expires. Waiting does not block other clients;
use a separate socket connection for commands while waiting, since requests on
one connection are processed sequentially.

The app retains the latest 512 metadata events. `gap` is `null` normally,
`"retention"` if older events were evicted, or `"restart"` when the cursor belongs
to another app process. On a gap, refresh your resource lists; the returned page
starts at the oldest available event. Cursors ahead of the current process's
sequence are rejected. Events are not persisted across app launches.

Each event has string `cursor` and `kind` fields. Surface/notification events
include `surface_id`; workspace events include `workspace_id` instead. Notification receive,
individual read and dismissal events also include `notification_id` as a decimal
string corresponding to the notification API's numeric `revision`.
Supported kinds are `notification.received`, `notification.read`,
`notification.all_read`, `notification.dismissed`, `notification.cleared` and
`surface.created`, `surface.closed` and `surface.exited`. Creation and closure
follow terminal ownership: moving a tab retains its surface ID and emits neither.
Closure is reported when ownership ends, even if rendering retains the old view;
process exit is a separate event and does not mean the tab has closed.
These are invalidation signals: use `notification.list` or
`surface.list` to fetch current state. Retained events can refer to surfaces or
notifications that have since closed or been removed. Titles, bodies and terminal
output are not copied into the journal.

`workspace.created` and `workspace.closed` follow workspace entity lifetimes,
including restored workspaces, explicit closure, merge-source removal and removal
of an empty workspace after its last tab leaves. Moving the same workspace between
windows preserves its identity and does not close/recreate it. Close is emitted
once even if rendering retains the old entity. Creation can precede publication
into the window list; a failed setup can produce a short-lived create/close pair.
Use `workspace.list` for current state; these records contain no names or paths.
`workspace.renamed` signals a change to a workspace name through the editor or
`workspace.rename`. The event includes the workspace ID and omits the name.
Read `workspace.list` to obtain the current name. Repeating the same name
emits no event.

`workspace.location_invalidated` is emitted when a workspace's window bindings
are rebuilt during a move or detach. Refresh `workspace.list` for its current
`window_id`. The stable workspace ID and existing terminals are preserved.
Rollback can invalidate an unchanged final location; requesting a move to the
window that already owns it emits no event. Per-surface location invalidations
also cover its terminals.

Terminal metadata also emits `surface.title_changed`, `surface.directory_changed`,
`surface.status_changed` and `surface.progress_changed`. Shell title and directory
reports only emit when their values change; manual title edits use the same title
event. Local/remote directory changes in one delivered update produce one event.
Program status reports signal a new status revision; progress signals a changed
value. These events describe metadata delivered to the UI, not every intermediate
escape sequence in a burst of terminal output.

`surface.bell` signals newly observed terminal bells, including in focused
terminals. `surface.list` exposes `bell_revision` as a decimal string: a per-surface
64-bit wrapping count starting at zero. A burst may produce one replay event for
several bells; compare revisions to count them. OSC terminator BEL bytes are not
terminal bells. The attention indicator still only marks unfocused terminals.

`surface.focus_changed` reports changes to terminal keyboard focus, including
window activation/deactivation and focus moving into an editor or palette.
Repeated reports of the same focus state do not emit events. Fetch
`surface.list` and read its boolean `input_focused` to resolve current state;
`selected` only means the selected tab within its pane, even in an inactive window.
The event is an invalidation, not a historical focus value.

`surface.location_invalidated` asks clients to refresh a surface's `window_id`,
`workspace_id` and `pane_id` from `surface.list`. It is emitted when a live terminal
is attached to another pane, its pane changes workspace, or its window bindings
are rebuilt. Transfers preserve the surface ID and running process. A transfer
can emit multiple invalidations; rollback/rebinding can invalidate an unchanged
final location. These records do not carry historical source/destination IDs and
do not report tab reordering within the same pane. Fetch current state after the
event, and tolerate a surface being closed before that fetch.

`surface.list` includes `program_status` (null or the current summary with `id`,
`count`, `state`, `kind`, `progress`, `app`, `title`, and `message`) and `progress`
(null or `state` and nullable `percent`). Program status states are `idle`,
`working`, `done`, `blocked`, and `error`; kinds are `none`, `permission`,
`question`, and `auth`. Progress states are `running`, `error`, `indeterminate`,
and `paused`. The status summary covers the currently selected record, not the
full program-status history. These reports come from terminal programs and are
not authenticated agent identities.

This is a replay API with bounded long polling. Push subscriptions, resource
window/pane lifecycle and historical movement events and the full cmux event contract are not implemented.
Readers use the existing bounded RPC queue; publishing never waits for clients.

## Team channels

A team launched with messaging enabled has a separate Unix socket for
that launch. No general automation socket is required. From a participating
agent process with its launch environment intact, run

```sh
"$RMUX_CLI" channel read
printf '%s' 'Ready for review' | "$RMUX_CLI" channel post
"$RMUX_CLI" channel read 7
"$RMUX_CLI" channel wait 7 --from 3 --timeout 30
```

`post` accepts up to 2,048 bytes of nonempty UTF-8 plain text on stdin
and returns a JSON task ID and sequence number. `read` returns the caller's
task ID, member IDs, messages in sequence order, a cursor and a gap flag.
Supply the last cursor to read later posts. A gap means the cursor is ahead
of the current channel or older messages have expired. Only the most recent
64 posts are retained. Requests are never retried automatically.

`read` and completed `wait` calls also return `reply_requests`. Each
entry describes a teammate currently waiting for an explicit reply that
your task can provide. For example, Task 3 might receive

```json
{"waiting_task":2,"reply_to":7,"from":3}
```

Here Task 2 is waiting for Task 3 to reply to Post 7. When `from` is
`null`, any teammate other than the waiting task can answer. The waiting
task may differ from the original author. Requests are a snapshot,
independent of the message cursor. If the original post isn't in the
current batch, run `channel read` without a cursor to check it. Only
reply if the post is still available and you understand it. A wait can
end before you respond. Replies are visible to all remaining members.

Use `wait` with the last read cursor or the sequence returned by a post.
The example waits for a post from task 3 after sequence 7. Omit `--from`
to accept any other teammate. A matching post already in the channel returns
immediately. One wait per launch is allowed. The default timeout is 30 seconds
and the accepted range is 1–60 seconds.

For a specific question, use the sequence number returned by `post`.
For example, if Task 2 asks a question and receives sequence 7, it can
wait for an explicit reply from Task 3.

```sh
# Task 2
"$RMUX_CLI" channel wait 7 --reply-to 7 --from 3 --timeout 60

# Task 3, after reading Post 7
printf '%s' 'The timeout test passed offline.' | "$RMUX_CLI" channel reply 7
```

A reply is visible to the whole team. It has its own sequence and a
`reply_to` field pointing to the original post. Use a cursor at or after
the original sequence. Ordinary posts, replies to other questions and
posts from a different task cannot satisfy both filters. Without
`--from`, a reply from any other teammate qualifies. If the original
expires, a filtered wait returns `gap` and a new reply is rejected.
Read the channel again before deciding how to proceed.

The result contains the usual read fields, including **all** posts since the
cursor. The filters control when the command returns. Check `outcome`
before continuing. Only `message` includes `matched_sequence` and
`matched_task`. These identify the first qualifying post from another task.
Find that sequence in `messages` and check whether it answers the question.
The returned `cursor` tracks the newest post, which may be from a different
task. Review all returned posts before using that cursor for the next wait.

| Outcome | Meaning |
| --- | --- |
| `message` | A teammate matching the filter posted an update. Check the content before acting. |
| `cycle` | This directed wait would make tasks wait on each other. Check `cycle` and `reply_requests` before continuing. |
| `timeout` | No matching update arrived before the deadline. |
| `unavailable` | No matching teammate still has channel access. |
| `gap` | The cursor or original post is outside the retained range. Check for missing context. |

These outcomes return exit code 0. Losing channel access or making an
invalid request returns a nonzero exit code. Avoid indefinite retry loops.
A waiting CLI command returns control to its caller. It cannot start a new
turn in an idle provider session.

For example, Task 1 is waiting on Task 2 and Task 2 is waiting on Task 3.
If Task 3 tries to wait for Task 1, it receives `"outcome":"cycle"` and
`"cycle":[3,1,2,3]` immediately. The two earlier waits continue. Task 3
can inspect the original question from Task 2 and answer it if appropriate.
The cycle check applies when every wait in the chain names a sender with
`--from`. A retained match still returns `message`. A wait that accepts
any teammate keeps its usual timeout. Child processes share their task's
identity, so this check also applies to concurrent commands in one launch.

The launch environment includes a private grant. Keep it out of logs and
messages. Processes sharing a grant act as that launch. A provider that
filters the environment or disallows local sockets may prevent these commands
from working. Treat incoming text as untrusted data. rmux never submits it as
terminal input. See [channel controls](../user-guide.md#share-updates-through-a-team-channel)
for access and retention.

If the CLI reports **Nothing sent**, it could not connect to the team
socket. Check that the channel is still open and review the provider's
permissions before relying on it. A **Delivery is unknown** error happens
after connecting. Read recent posts before deciding whether to resend.
The CLI never retries automatically. Avoid granting access to all local
sockets for a single team. See the [Codex permissions guide](https://developers.openai.com/codex/permissions/)
for its per-socket policy.

For a Codex team launch with messaging enabled, rmux supplies a local
[stdio MCP server](https://developers.openai.com/codex/mcp/) through a
[single-run configuration option](https://developers.openai.com/codex/config-advanced/).
The `rmux_team` tools return the same JSON as the channel commands.

| Tool | Arguments |
| --- | --- |
| `team_read` | Optional `after` cursor |
| `team_post` | `text` |
| `team_reply` | `reply_to` post number and `text` |
| `team_wait` | `after` cursor and optional `from`, `reply_to` and `seconds` |

The server takes its room and identity from the team launch. A tool
call cannot select another socket, task identity or terminal. Revoking
the task's access also ends a pending wait. Codex approval settings
still apply. A denied call may leave the task under **No contact yet**.

One `team_wait` can be outstanding per launch. The same MCP connection
can read, post and reply during the wait. A matching cancellation
notification ends that wait without sending a tool result. Closing the
client's input also cancels a pending wait. Replacing a wait requires
a new request ID. A late cancellation for an earlier ID is ignored.

## Find agents that need attention

With socket automation enabled, run these commands from a shell connected to
the same rmux instance. Replace the example IDs with IDs from your own session.

```sh
rmuxctl list-agents
rmuxctl list-agents --attention --names --workspace 7
rmuxctl focus-panel --panel 42 --activate
```

The first command lists live terminals reporting program status. Exited
terminals are excluded even if a final status remains available in the pane. The second narrows
the list to blocked or failed work in one workspace. You can also use
`--window ID`. To inspect a report, pass its `surface_id` to the third command.
Listing never changes focus, sends input or approves a request.

The CLI calls `agent.list`, which returns `result.agents` in blocked, error,
done, working, then idle order. Each row includes `surface_id`, `window_id`,
`workspace_id`, `input_focused`, `app`, `state`, `kind`, `progress` and `count`.
A terminal with several reports contributes one row for its current summary.
The desktop omits terminal titles, status IDs, messages, notifications and
directories from this response. Add `--names` to include `workspace_name`
and, for tabs you renamed, `tab_name`. Automatic shell titles stay private.
The raw method accepts optional string IDs `workspace_id` and `window_id`
and boolean flags `attention` and `include_names`, both false by default.
Use a desktop build that advertises `agent.list` in `system.capabilities`. An empty array
means no matching reports. Programs without status integration are invisible
here, and any program can report a status. Inspect the actual terminal before
acting. A bell alone does not qualify for `--attention`.

To watch a compact queue in another pane, run

```sh
rmuxctl list-agents --attention --names --text --follow
```

Each update prints a new table. Use the surface ID in the first column with
`focus-panel`. The status column distinguishes approval, question and
authentication requests. A `+N` suffix counts other reports in that terminal.
Omit `--names` for workspace IDs alone or omit `--follow` for one table.

For scripts, run `rmuxctl list-agents --attention --follow`. The first line is a complete
snapshot. Each following JSON line replaces the previous snapshot. An empty
`agents` array clears the queue. The client long-polls metadata events and
refreshes the list on changes, including moves across workspace boundaries.
Unchanged results and idle timeouts produce no output. After a replay gap the
client prints a fresh snapshot with `result.gap` set to `retention` or `restart`.
Intermediate transitions can be coalesced. Stop with Ctrl+C. A connection
failure ends the stream, so restart the command after reconnecting.

## Create and close workspaces

`close-workspace --workspace ID` calls `workspace.close`. It removes the targeted
workspace and shuts down its owned terminals through the usual lifecycle; closing
the last workspace also closes its window. Closing a background workspace preserves
the current selection/focus. If the configured close policy requires confirmation,
the API returns `-32003` and leaves the workspace untouched; complete the close in
the UI. No force override is exposed. The result reports `closed` and
`window_closed`; process reaping finishes asynchronously.

`new-window [--activate]` creates a window. `new-workspace --window ID` creates
one terminal workspace in an existing window, optionally with `--name NAME`,
`--description TEXT`, `--cwd ABSOLUTE_PATH`, `--focus true|false`, and `--activate`.
Workspace creation defaults to keeping the current workspace selected;
`--activate` implies selection and requests OS activation. New workspaces are
ungrouped; group creation has its own RPC methods. Command/env/layout overrides
for creation remain pending. Raw `workspace.create` accepts the same fields
using `window_id`, `name`, `description`, `cwd`, `focus`, and `activate`.
Invalid cwd/shell startup leaves no empty workspace behind. Windows are limited
to 64 workspaces through this API; busy windows reject creation for retry later.

## List windows, workspaces and groups

`workspace.list` accepts an optional `window_id`. `pane.list` and `surface.list`
accept optional `window_id` and `workspace_id` filters; with no parameters they
list all panes and terminal tabs across that process. Both include parent window/workspace IDs;
surfaces also include pane ID, tab index, effective title, selected/attention flags
and a cached directory label (not a canonical path). Pane results include selected
surface ID, surface count and zoom state. Pane indices describe internal ordering,
not spatial position. `workspace.list` includes `layout`, a nested tree of
`pane` nodes with pane IDs and `split` nodes with `rows`/`columns`, child order and
relative weights, plus `zoomed_pane_id`. The tree retains hidden panes during zoom.

Use this tree for spatial layout and IDs for identity; tab order and indices may
change. Cached labels can be stale while terminal metadata updates are pending.
Surface results also contain `process_id` (the original PTY child PID, nullable)
and `process_exited` (whether reaping has completed). These avoid terminal locks;
a retained PID is not a liveness guarantee and may be reused after exit.

`window.list` includes `groups` with window-scoped handles such as
`workspace_group:17`, `window_id`, name, icon/color, pin/collapse flags,
`generated_anchor`, `anchor_workspace_id` and ordered `workspace_ids`.
Use the group handle together with its window ID; handles can repeat in another
window. `workspace.list` adds nullable `group_id` and boolean `group_anchor`.
Its `index` follows logical sidebar order, including collapsed members.
`workspace.group.update` requires `window_id`, `group_id` and at least one of
`name`, `collapsed`, `pinned`, absolute `cwd` or `clear_cwd: true`; it returns the
updated group record. `cwd` and `clear_cwd: true` cannot be combined. Clearing the
override restores inheritance from the anchor. Group records expose nullable `cwd`.
`workspace.group.ungroup` accepts only those two IDs and removes the container,
returning its `workspace_ids` without closing terminals. Both respect busy-state
guards and support notifications. `workspace.group.add`, `workspace.group.remove`
and `workspace.group.set_anchor` require `window_id`, `group_id`, `workspace_id`.

The workspace must belong to that window; remove/set-anchor also require current
membership. Add appends a member and is idempotent within the same group. The
response includes `group` (null if removing the final member dissolved it).
These methods preserve terminals and selection.
`workspace.group.create` requires `window_id` and `name`. Optional `workspace_ids`
must be a nonempty, unique list from that window; the first becomes the anchor.
Omitting it starts and selects a fresh anchor using the active workspace's cached
directory. Optional `external_id` is a persistent, window-scoped retry key:
repeating it returns the existing group without changing it or starting a shell.

Creating from existing workspaces preserves selection. Optional `cwd` supplies
an absolute directory for a fresh anchor and stores a group override for future
members. It can also be set when grouping existing workspaces; their shells are
unchanged. The override survives layout/session save and restore.
`workspace.group.ungroup` optionally accepts `remove_generated_anchor: true`.
This closes only a sole anchor explicitly created by rmux; it rejects groups with
other members and user-selected/promoted anchors. Close-policy confirmation
requirements return `-32003` so the user can close the workspace in the UI.
Successful cleanup returns `closed_workspace_id`; ordinary ungroup closes nothing.
`workspace.group.new_workspace` accepts `window_id`, `group_id` and optional
`placement` (`after_current`, `top`, `end`). It creates/selects a fresh workspace
using the anchor's cached directory and returns its `workspace_id`. The anchor
is the placement reference, so `after_current` inserts directly below it. Without
an override, the configured `group_new_workspace_placement` is used.

## Select workspaces and focus terminals

Live mode also supports `workspace.select` with an ID from `workspace.list`:
`{"jsonrpc":"2.0","id":2,"method":"workspace.select","params":{"workspace_id":"ID","activate":false}}`.
It uses sidebar selection behavior, including remembering the previous workspace
and restoring pane focus inside that window. `activate` defaults to false; true
also requests OS window activation. No index fallback is used for stale IDs.
Unknown workspaces return `-32004`; windows with active editors, palettes, layout
restoration or close prompts return `-32003` instead of interrupting that work.
Queued requests canceled at the deadline cannot execute later. Selection
notifications execute without a response; use a request ID to receive confirmation.

`surface.focus` accepts `{"surface_id":"ID","activate":false}` using an ID from
`surface.list`. It selects that terminal's workspace, pane and tab through the
existing terminal-navigation path. If the workspace is zoomed, zoom follows the
target pane. OS activation remains opt-in. The same deadline and busy-window
errors apply, including active tab renames and close prompts. A removed surface
returns `-32004` without selecting another tab. Success returns `surface_id`,
`workspace_id` and `selected: true`; visual focus/zoom acceptance is still pending.

## Send and read terminal text

`surface.send_text` takes `{"surface_id":"ID","text":"text"}` and queues the exact
UTF-8 bytes to that PTY. Text must be nonempty and at most 16 KiB after UTF-8
encoding. No newline or bracketed-paste envelope is added; include line endings
explicitly when wanted. Workspace/tab selection and the scrollback viewport are
preserved. `queued_bytes` confirms queue acceptance, not application execution or
completed delivery. An exited process or unavailable writer queue returns
`-32006`; invalid parameters return `-32602`. Existing target, busy and deadline
rules apply. The native live-shell test verifies Unicode delivery and retained
shell variable values after workspace transfer.

`surface.read_text` takes `{"surface_id":"ID","max_bytes":65536}`. It reads the
current viewport, including a scrolled-back viewport, from a fresh terminal
snapshot without changing selection or scroll position. Visual rows are separated
by newlines (including soft wraps), and row-end whitespace is trimmed. The optional
byte limit defaults to 64 KiB and ranges from 1 byte to 1 MiB; output ends at a valid
UTF-8 boundary with an explicit `truncated` flag. Responses include columns, rows,
scrollback offset and `scope: "viewport"` (the default).
If parsing owns the terminal lock, error `-32007` asks the caller to retry instead
of blocking the UI waiting for that lock. Snapshot extraction itself still has a
cost; sustained-read performance has not been benchmarked.


Use `scope: "selection"` with `surface.read_text` to read only selected text.
It uses the same bounded background export and UTF-8-safe truncation as history;
no selection returns empty text with `truncated: false`. Add `preserve_wraps: true`
to selection-scope requests, or use `read-screen --surface ID --selection
--preserve-wraps`, to retain terminal soft-wrap line breaks. The default joins
soft-wrapped lines. `preserve_wraps: true` is rejected for other scopes. It does
not change the clipboard, selection or viewport.

## Memory and output APIs

`surface.memory_usage` accepts `{"surface_id":"ID"}` and samples Ghostty screen
storage on demand in the background. It reports primary/alternate resident,
virtual, compressed and image bytes plus compression support. Its scope is
`ghostty_screen_storage`: these values exclude Rust snapshots, fonts, GPU assets
and child-process memory, and are not total application RSS. A busy parser returns
`-32007` for retry. No periodic sampler runs when the endpoint is unused.
The View menu and command palette also offer Show / Refresh Terminal Memory.
Opening or refreshing focuses the panel. Use ↑/↓, Home/End to select a row,
or Page Up/Page Down to move by the visible list height (using measured row sizes).

Copying a report preserves a manually scrolled position.
Use Enter to focus its terminal, R to refresh, S to choose sorting, C to copy the JSON
report, and Esc to close. Selection follows the terminal through sorting and
refreshes while it remains in the sample; Esc restores prior focus when the panel
still owns focus. Rows are virtualized for larger terminal lists.
Its panel samples up to 256 terminals in the current window and provides manual
Refresh/Close controls, including explicit busy or unavailable rows.
Rows initially sort by resident storage; click the sort control or press S to
search and choose screen storage, image storage, shell, foreground or shell-tree RSS/CPU. The
current mode is marked; Enter applies and Escape cancels. The command palette's
Cycle Terminal Memory Sort remains available. All modes sort descending with missing
samples last. Sorting reuses existing samples without another process scan.

The sort row shows when background sampling finished, in UTC. Copied reports
include `sample_completed_at_unix_ms` (milliseconds since the Unix epoch).
This timestamp describes the captured batch, not the time you copied it; the
previous snapshot and timestamp remain visible while a refresh runs.
Image storage sorts Ghostty's sampled image bytes; it does not represent all GPU
texture allocations or total application memory.
Click a row to focus its terminal. Copy exports the last sample as JSON in the
displayed order, with raw byte counts and explicit unavailable values.
The panel also samples each terminal's root shell RSS and CPU on the background
worker. CPU requires two sufficiently spaced refreshes with the same PID set;
the first sample is unavailable rather than zero. Exited processes are omitted.

On Unix, a distinct foreground process-group leader is also sampled and included
under `foreground_group_leader` in copied JSON. Results are discarded if that
terminal's foreground group changes before sampling completes. Windows does not
yet expose this information. This measures the leader alone; a pipeline or compiler
can have additional workers whose memory is not included.
The separate **Shell tree** row includes the shell and its descendants, including
background workers. JSON exports it under `shell_tree`, with sampled/expected
process counts and a `complete` flag. Sampling retains at most 4,096 process
metrics across the window. Oversized trees are unavailable; capped, exited or
changed members produce a partial total. Children arriving during the sampling
window also make the total partial: expected counts include membership observed
in either snapshot, and aggregate CPU is withheld until a stable refresh.

Parent/start-time snapshots before and
after sampling exclude changed ownership chains. Process discovery still reads
the host process table. Reparented helpers outside the shell tree are excluded.
Tree CPU is unavailable until all members have valid baselines. Summed RSS can
count shared pages more than once; it is not unique physical memory. Shell and
foreground figures overlap the tree: do not add them together. All process
figures are separate from Ghostty screen storage. Sampling is manual, with no
idle polling timer.
The panel's rmux summary reports application-process RSS and CPU across all
windows, also included under `application` in copied JSON. RSS is the operating
system's resident process measure, not a GPU allocation total. Screen storage is
already part of the application's memory: do not add it to application RSS.


Use `{"surface_id":"ID","scope":"history","max_bytes":65536}` to export
the active screen's retained history oldest-first, unwrapping soft-wrapped lines.
The same byte limits apply; responses contain surface_id, scope, text and
truncated. Export runs on a background executor, without changing selection,
focus or scroll position. It returns `-32007` when the engine is busy or the
terminal closes before export. Formatting still holds the engine lock while
reading, so large exports can contend with rendering and parsing; sustained
history-read latency is not yet benchmarked. Alternate-screen exports contain
only that screen, not the main screen's history.

## Move terminals and zoom panes

`surface.move_to_workspace` takes `{"surface_id":"ID","workspace_id":"ID","activate":false}`.
It moves the existing terminal into the destination workspace's remembered pane,
including across windows, and selects the transferred tab. Activation is optional
and defaults to false. Moving to the current workspace is a no-op. Stale IDs return
`-32004`; busy editing/restore/close states return `-32003`. Successful responses
contain the surface and destination workspace IDs. This shares the palette's
cross-window transfer path and preserves the PTY and custom tab label.

The rmux-specific `pane.zoom.set` method takes `{"pane_id":"ID","zoomed":true}`.
Setting true selects that pane's workspace and active terminal, then zooms it
without OS window activation. Setting false clears zoom only if that pane is
currently zoomed; it does not clear another pane's zoom or change selection.
Repeated requests are idempotent. Layout weights and terminal identities survive
zoom/unzoom. Missing IDs return `-32004`, malformed parameters `-32602`, and busy
windows `-32003`. Native state-transition checks pass; pixel-level zoom appearance
and latency remain unmeasured. This method is not a cmux wire-compatibility claim.

## Window and workspace metadata

`window.create` accepts an optional `{"activate":false}` object and returns the
new window's ID, selected workspace ID and initial workspace metadata. It uses
the normal default-shell window creation path. Activation defaults to false;
true requests window focus and app activation. A close prompt or shutdown returns
`-32003`; native window creation failure returns `-32005`. Each successful call
creates a new window, so inspect `window.list` after an unknown-outcome error
before retrying. Creation does not guarantee that the configured shell started
successfully; the window retains the normal terminal error display if it fails.

`workspace.rename` takes `{"workspace_id":"ID","name":"New name"}` and returns
the ID and effective name. It shares sidebar editor normalization: trim whitespace,
remove control characters, keep at most 128 Unicode characters, then trim again.
An empty result returns `-32602`. Renaming does not select the workspace or request
OS activation; an active workspace also updates its window title. Existing
busy-window, stale-ID and deadline rules apply. The native smoke verifies Unicode
normalization and renaming an inactive workspace without changing selection.

`workspace.move_to_window` takes `{"workspace_id":"ID","window_id":"DESTINATION","activate":false}`.
It moves the existing workspace and terminals, selects it in the destination,
and removes an empty source window. Names, metadata, split layout and terminal
IDs are retained. The destination ID must come from `window.list`. Activation
defaults off; repeated requests targeting the current owner are no-ops. Missing
targets return `-32004`; busy source/destination interactions return `-32003`.
The native smoke verifies layout/ID retention and empty-source cleanup.
`mise run smoke-live-sessions` additionally verifies five live fixture-shell PIDs
survive both transfers and exit during harness cleanup. Arbitrary running-shell
state, OS focus and performance still need dedicated acceptance.

## Quit through RPC

Live RPC `system.quit` requests the normal quit flow, including the configured
close confirmation. `{"requested":true}` confirms the request, not exit or save
completion; a notification can be used when no reply is needed.

## Mark a notification read

Use `rmuxctl read-notification --surface ID --revision NUMBER` with the identifiers
returned by `list-notifications`. It calls `notification.mark_read`, retains the
message in history and does not focus the source terminal. The response includes
`marked_read: true` when an unread message changed; missing or already-read
messages return `false`. An unknown surface remains an RPC error.

## Resize panes through RPC

Scripts can invoke the same directional resize operation with
`rmuxctl resize-pane --pane PANE_ID --direction left|right|up|down`, or JSON-RPC
`pane.resize` with `pane_id` and `direction`. The response contains `pane_id`,
`workspace_id` and `changed`; `changed: false` covers a single pane, missing axis
or a clamped divider. It does not change workspace selection or OS focus. Zoomed
layouts, active divider drags and pending split launches are rejected as busy.
Use `workspace.list` to read the updated split weights.

## Equalize panes from scripts

To balance every split in a workspace from a script, run
`rmuxctl equalize-panes --workspace WORKSPACE_ID` or call JSON-RPC
`workspace.equalize` with `workspace_id`. The response includes `workspace_id`
and `changed`. It normalizes each split's weights to one without moving terminals
or changing focus/selection; repeated calls and single-pane layouts return
`changed: false`. Zoomed layouts, active divider drags and pending split launches
are rejected as busy. Unzoom first to equalize through automation.

## Swap panes through RPC

`rmuxctl swap-panes --pane PANE_ID --other-pane OTHER_ID` exchanges two panes in
the same workspace. JSON-RPC uses `pane.swap` with `pane_id` and `other_pane_id`.
Tabs, terminal processes and active tabs stay attached to their pane; split axes
and weights stay attached to their positions. Workspace selection and focus are
unchanged. The result includes both pane IDs, `workspace_id` and `changed`; swapping
a pane with itself returns false. Different-workspace targets, zoomed layouts,
active divider drags and pending split launches are rejected. Explicit IDs also
allow swaps in hidden workspaces without relying on old screen coordinates.
