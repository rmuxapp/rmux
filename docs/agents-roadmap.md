# Agents release readiness

This tracks work after v0.1.35. An item is ready once its user flow, failure and recovery paths, keyboard navigation, privacy controls and documentation have been checked. Record evidence as work lands. Keep unfinished features out of releases.

## Acceptance status · 22 December 2026

Eighteen of 27 entries meet the desktop criteria below. The remaining
9 have implementation coverage and need the checks listed here.
Integrated release approval is open. Native Windows runtime is deferred.

| Phase | Accepted locally | Remaining acceptance checks |
| --- | --- | --- |
| Lifecycle and review | Review Center, History, Activity, resume and hibernate | Passed with dedicated Codex and Claude Code. Shared Codex servers can omit recovery data. |
| Parallel work | Board, dependencies, templates, Review handoff, teams and messaging | Passed in isolated worktrees with explicit channel grants. |
| Visibility and context | Project memory, GitHub, Summary, usage, cost and context | Verify macOS banner delivery and click behavior after granting notification permission. |
| Remote supervision | None signed off on hardware | Pair and revoke on two computers. Use a physical phone over a real tailnet to check host identity, offline recovery, background push and mute. Test terminal ownership, lost connections and duplicate launch and resume requests against the selected host. |
| Schedules | Schedule editor, timing and permissions | Sleep through a run on hardware, confirm a single catch-up after waking and verify native alert delivery. On two computers sharing one authoritative board, disconnect, release and reassign the host. Confirm only one claim and no launch under the retired assignment. |

### Live subscription checks on macOS

Temporary PTY and offscreen desktop tests used synthetic prompts, disposable
repositories, Codex 0.179.0 signed in through ChatGPT and Claude Code 2.1.263
signed in through Claude Pro. Both recalled a prior answer after restart.
The desktop tests captured the original session and directory, hibernated
the provider and resumed from History. These tests explicitly enabled
capture. Ordinary timed starts do not enable it.

- **Codex** reported native status but sometimes omitted hook events after
  reusing its server. With reviewed hooks in a temporary profile and
  `RMUX_CODEX_NO_DAEMON=1`, a turn produced one History row, usage and
  a recovery target. A follow-up in the restored session returned the
  expected answer. Session identity can arrive after the next prompt.
- **Usage** matched the provider records for the test prompts. Codex
  reported 12,171 input and 8 output tokens, then 13,350 and 9 on resume.
  Cost and context were unavailable. Claude reported 8,853 and 8, then
  8,943 and 9 including cached input, 1% of a million-token window and
  estimated USD 0.023974 and 0.026198 at the two readings. These estimates
  do not establish charges. Two short runs supplied only startup zeros.
  A parser test checks that those remain unavailable until measured.
- **Team** members reached Review in separate worktrees. Retrying a third,
  deliberately missing client preserved both results. In a separate test
  Codex posted with one-time approval, Claude read and replied with correct
  attribution and the channel rejected revoked access.
- **Schedules** used the real clock and explicit approval for each provider.
  Codex reached Review once. Claude initially failed without a reply, then
  stayed queued after an approval change. The follow-up below separates
  those cases.

### Claude scheduled launch follow-up

An offscreen test with Claude Code 2.1.263 on macOS confirmed that the
first trust decision for a linked worktree is stored against the original
checkout. The prompt initially selected **No, exit**. Confirming that
selection reproduced one failed attempt with the **No result** reason.
The first run lacked terminal evidence to establish its exact cause.
The earlier test sent Enter after a fixed delay. The follow-up checked
the selected option before confirming trust for a disposable fixture.
Production rmux sends no input to the prompt.

Changing trust invalidated the old review. Two fresh approvals against
trusted checkouts each reached Review with one attempt. In one run a
second Claude session rewrote the profile while the timer was armed.
The raw file changed, the reviewed settings stayed equal and the task
started without further input. A separate build replaced the reviewed
rmuxctl during a wait and the task stayed queued with zero attempts.
The successful repeat used a dedicated copy of the launcher.

The profile regression covers startup and session counters, trust, tools,
MCP servers, unknown fields, invalid JSON and file permissions. On macOS
73 desktop checks passed, including schedule recovery, Inbox, simulated
sleep, runtime limits and notification logic. The opt-in launcher PTY
check and three CLI schedule tests passed separately. OS delivery and
physical sleep remain open.

### Device and host follow-up on 22 December

The development build and 96 focused tests passed. Both opt-in tests
passed separately. The scheduled PTY launcher used fixture providers.
Chrome sent 52 and 29 requests over two local SSH forwards despite an
sshd audit-session warning.

- An isolated iOS 27 simulator ran Safari against the loopback device
  server. A temporary harness requested access and approved the synthetic
  session. The first navigation could not connect. Reopening the address
  reached pairing, showed the host and a working Claude pane at 51%, then
  cleared the report and returned to pairing after desktop revocation.
  This exercise did not use a camera, a physical phone or Tailscale Serve.
- A disposable headless Chrome profile registered the shipped worker.
  Locally delivered browser push events with an empty payload and then
  synthetic private text left one generic notification with the same tag.
  No external push subscription, lock screen or OS click was tested.
- A temporary harness compiled the board, scheduler and lock code for
  macOS and Linux. On an OrbStack Mac folder, both sides acquired the
  same lock concurrently in both directions. One immediate read after
  replacement also returned incomplete JSON. Linux now rejects writes
  to assigned boards on the observed virtiofs share. Repeating the host
  change there stopped before the board was replaced.
- Two isolated Linux container identities on one native Linux volume
  respected the lock. The second identity could not queue for the first.
  After release, cancellation and reassignment, the old approval and
  retry were rejected. Three competing processes produced one claim,
  one attempt and one running task. This covers the claim boundary with
  synthetic dates and machine IDs. Physical computers, real disconnects
  and provider execution on a remote host remain open.

### Integrated local evidence

On macOS at 9f3236d with the working tree changes, `mise run test-agent-ui`
passed 233 checks. All six opt-in tests passed separately using the debug
CLI, local provider responses, Node 24 and headless Chrome. These covered
CLI and MCP channels, cancellation, team replies, the scheduled PTY
launcher and the two-host browser. Two OpenSSH forwards on one Mac carried
52 and 29 requests. The local sshd reported a macOS audit-session warning.
Push APIs and tailnet responses were simulated. Separate computers and
background delivery remain untested.

Both installed CLIs captured a session, resumed with prior context and
reported a rejected request in the offline fixture. The Codex default
sandbox denied the channel connection and delivered no message. The
permitted test connection succeeded. This offline run used no live billing or
authenticated GitHub requests. The desktop and CLI development build,
both hook integration scripts and two PTY smoke cycles with startup
activation disabled passed.

The Review keyboard test covers cancelled confirmation, a replaced
checkout, recovery after a changed diff, explicit save, a live original
session and a dependent task with zero attempts. Saving compares the
selected prerequisite under the board lock. A changed or deleted task
rejects the write. After final wording and selection changes, both handoff
tests passed in the offscreen GPUI harness. Inspected the prerequisite
and prompt at 1120 × 810 dark and 740 × 860 light. The user guide covers
draft recovery and prerequisite selection. Earlier evidence below records
the individual workflow checks and their limitations.

### Authenticated GitHub acceptance

Five focused tests passed, including a temporary integration test calling
rmux's production lookup against `rmuxapp/rmux` with authenticated read-only
requests. GitHub returned zero open issues and pull requests. The default
branch matched `origin/main` at `d48ba13` and had no check data. Local HEAD
was different, so this result says nothing about CI for the local changes.

A separate historical query supplied populated results to the same parser
and link builder. The REST API confirmed [issue 21](https://github.com/rmuxapp/rmux/issues/21),
[merged PR 10](https://github.com/rmuxapp/rmux/pull/10) and one successful
check on its head `8d501fb`. The standard view still requests open items only.
The parser rejected mismatched identity and a simulated missing permission.
Checkout replacement, navigation and privacy ran in fixtures. No account
permissions changed and no browser was opened.

### Local acceptance follow-up

The macOS desktop and CLI development build passed. Of 81 focused
checks, 80 passed in the regular test run and the opt-in scheduled
launcher PTY check passed separately with fixture providers. These
checks overlap with the initial desktop pass above.

- **Summary**. A temporary loopback adapter passed rmux’s chat completion
  request to the Mac’s on-device Foundation Models framework. The model
  correctly reported two completed agents, one blocked or failed agent,
  one ready task and one active schedule. The request contained synthetic
  counts and excluded the private task prompt and schedule name. The
  adapter ran only for this test. The product still requires a compatible
  local server. All six Summary checks passed in this harness.
- **Notifications**. A queued quiet notice now checks the original quiet
  period, snooze, live settings and saved consent before dispatch and
  again on activation. A temporary replacement for the OS sender observed
  no dispatch after snooze, then a fresh two-minute quiet notice. The
  scheduled alert reported one failure and one result awaiting review
  without task text. Simulated delivery failure preserved app state.
  macOS permission, banner display and actual click routing remain open.
- **Recovery**. Two watchers saw a simulated 24-hour gap on a minute
  schedule. Revoking consent during the first poll prevented its write.
  Two simultaneous catch-up attempts produced one two-step workflow with
  the dependency intact and no launch. A fresh watcher and a stale replay
  did not duplicate it. Runtime expiry, history, overlap, interrupted
  setup, retry and clock rollback passed separately. No system clock
  changes or physical sleep were used.
- **Keyboard and layout**. Inspected offscreen GPUI renders of Review,
  blocked task inspection, Summary, Devices and schedule review at
  1130 × 800 dark and 740 × 800 light. Corrected singular file and
  location counts in Summary and checked both layouts again.

## Lifecycle and review

- [x] Review Center. Navigate files and highlighted diffs, verify which tests ran, inspect staged and unstaged changes and explicitly choose Git actions. Handle binary files, large patches, concurrent edits and missing repositories.
- [x] Searchable local history. Find a session after its terminal closes or rmux restarts. Respect privacy, retention and deletion settings.
- [x] Resume and hibernate. Verify provider session identity and working directory before resuming. Never stop a session without confirmation and a supported recovery path.
- [x] Collapsible activity feed. Preserve event order and navigation across windows. Bound memory and suppress sensitive previews.

## Parallel work

- [x] Task board with persisted transitions, cancellation and retries.
- [x] Parallel teams with isolated worktrees and recovery from partial launches.
- [x] Explicit messaging channels with revocation and attribution.
- [x] Dependency scheduling with cycle checks, failure handling and duplicate launch prevention.
- [x] Reusable workflow templates with review before execution.

### Review handoff

- [x] **Hand off to agent**. Choose the next provider, verify the worktree
  and edit the exact prompt. Optionally select a prerequisite before
  queuing the dependent task. Preserve the
  original session and require explicit launch. Isolated worktrees require
  a reviewed commit or a separate transfer to include uncommitted edits.
  Summary keeps its separate optional AI briefing.

## Visibility and context

- [x] Provider usage and cost with source, units and unavailable states.
- [x] Context window and session health indicators with freshness.
- [ ] Configurable stalled session alerts with snooze and deduplication.
- [x] Project-scoped memory with visible sharing controls and deletion.
- [x] Work summary with optional local AI handoff, explicit sharing controls and accurate Git and task counts.
- [x] GitHub issues, pull requests and CI with repository identity and permission checks.

## Remote supervision

- [ ] Opt-in device pairing, access controls and revocation for multiple machines.
- [ ] Mobile dashboard with explicit host and connection status.
- [ ] Privacy-aware push notifications.
- [ ] Secure terminal access with reconnect and input ownership checks.
- [ ] Remote launch and resume with target confirmation and duplicate request protection.

## Phase 5 · Scheduled tasks and workflows

Local queueing is implemented under **Agents → Tasks → Schedules**.
Dependency gates determine which tasks are ready. A schedule determines
when to create a new run. Launch defaults to manual. On Unix a window can
approve the first ready step of one upcoming run. For recurring single tasks,
the user can approve three specific runs with a review gate between them.
A separate workflow approval covers one occurrence in dependency order.
Schedules can be assigned to one macOS or Linux host on a single board.
Live multi-machine behavior remains open. Provider checks cover the installed CLI versions and reviewed local inputs.

- [x] **Agents → Schedules**. Schedule a saved task or an entire workflow.
  Review the prompt, provider, model, target repository, starting revision,
  isolated worktrees and dependencies before enabling a schedule. Support
  keyboard access to create, test, pause, resume and delete.
- [x] **Timing**. Offer one-time runs, recurring presets and five-field cron
  expressions with an explicit time zone. Preview the next three runs.
  Test invalid dates, daylight saving transitions and time zone changes.
- [x] **Permissions**. Queue for review by default. Allow unattended launch
  only with explicit approval for the reviewed configuration. Require new
  approval when prompts, tools, permissions or targets change. Respect
  privacy mode and disabled Agents. Never bypass provider approval prompts.
- [ ] **Recovery**. Persist each scheduled occurrence once across windows,
  restarts and sleep. Skip overlapping runs by default. Record missed runs
  and offer one catch-up run without replaying the backlog. Check partial
  team failures and preserve completed work on retry.
- [ ] **Limits and history**. Support runtime and concurrency caps. Show cost
  limits where enforceable and explain missing provider data. Record run
  status, skip reasons and links to the terminal, review and worktree.
  Surface failures and approval requests in Inbox with optional alerts.
- [ ] **Remote follow-up**. Bind a schedule to one authorized host. Verify
  that reconnecting, revoking a host or changing ownership cannot duplicate
  a launch or silently move execution to a different computer.

## Validation

Use the mise tasks for focused coverage. Check real desktop layouts at narrow and wide widths and exercise keyboard-only operation. Test local functionality offline. Validate remote boundaries, disconnects and revocation before enabling remote features. Native Windows runtime validation remains deferred. Publication is a separate decision.

### Current evidence

The dedicated Agent view uses an existing terminal in its owning window.
A focused run passed 57 desktop tests and two related CLI and terminal
tests. Virtual windows covered opening a second window’s session, returning
to the original pane, switching agents and inspector tabs, a narrow panel,
losing the report and sending input to one of two local cat PTYs.
Git fixtures covered tracked, binary and untracked file counts, direct
branch review, grouped bases, stale registrations, source navigation and
independent scrolling. Offscreen desktop captures used synthetic reports,
a local PTY and temporary checkouts at 1280 × 880 and 680 × 740.
Real provider redraws after resizing, accessibility and native key dispatch
are still open checks. Session activity shows observed status transitions.
Checkout totals include edits made by other processes.

Devices has an experimental per-window, read-only status view. The host
starts after confirmation and approves individual grants by matching the
browser code. Tests exercise cross-origin refusal, pre-approval denial,
disconnect, expiry, stale snapshots, revocation, maximum grants, denied
control routes and privacy shutdown. A temporary headless Chrome run at
390 × 780 paired with a real loopback listener using synthetic reports,
displayed three agents and cleared cards after revocation. Offscreen GPUI
renders cover the approval flow. Physical mobile devices, cross-machine SSH forwarding,
multiple machines and independent security review remain unverified.

Tailscale Serve is an opt-in alternative on Unix. A foreground helper
watches the parent pipe. A separate single-use QR invitation grants status
access directly. Nine focused tests plus an offscreen render passed.
Fixtures checked exact HTTPS origin, rejected public or mismatched banners,
proxy arguments, parent disconnect, ticket rotation, expiry, replay,
credential separation, revocation and cancellation. SSH mode rejects
simulated tailnet requests. A headless phone page at 390 × 780 with mocked
HTTPS responses verified fragment removal, layout, revocation and reload.
Live Serve, certificate issuance, scanning with a phone and actual process
teardown on a real tailnet remain unverified.
Web Push for attention transitions has per-device desktop permission and
browser opt-in. Eleven focused tests passed, including provider URL checks,
signature verification, empty content, rate limiting, mute and revocation.
A 390 × 780 headless browser fixture with mocked push APIs covered enabling
and muting alerts and removing the dashboard after revocation. Offscreen
GPUI covered the paired device row. Live delivery, browser subscriptions,
Home Screen installation and physical background wake remain unverified.
A separate desktop confirmation grants one paired device up to ten
minutes of read-only terminal text for a selected agent. Sixteen focused
tests passed, including denial across devices, revocation, expiry, stale
host and device checks, changed agent identity, disabled previews, hidden
cells, oversized output and scrolled history. A 390 × 844 headless Chrome
fixture paired with an offscreen GPUI host over actual loopback HTTP.
It opened and hid the synthetic PTY output, reopened it, and cleared the
text after desktop revocation while keeping status available. Dark and
light screenshots used synthetic reports. Foreground process groups are
sampled where available and are not proof of provider identity.

A desktop invitation lets one device draft one answer to a directly
launched local agent question for up to 90 seconds. Desktop review is
required for each paste. Nineteen focused tests passed, including PTY
checks for exact bracketed bytes without Enter, local input, wrong
question, permission and authentication prompts, invalid text, a second
device, replay, withdrawal, expiry, paused screens and revocation during
review. A headless phone browser and offscreen desktop exercised the
loopback request, review and paste flow with a synthetic question.
Live devices and providers, independent review and interactive terminal
ownership across reconnects remain open.

Devices can request a single saved task launch or exact history resume
after the desktop offers that target for five minutes. The phone confirms
the host and target, then the desktop reviews and approves the request.
Approval consumes the request before preparing the background workspace.
The normal task lease, dependency checks and provider session validation
apply. Thirty-three focused tests passed across remote access, tasks and
history. They cover wrong devices, duplicate submission and approval,
withdrawal during desktop review, stale contact, revocation, background
launch and resume after hibernation with a fixture client recording just
the provider, resume verb and session ID. A loopback browser and offscreen
desktop exercised a launch with a synthetic task and local test executable.
Physical phone and live provider checks remain outstanding.

GitHub in Worktrees previews origin locally, then requests an explicit read
of open issues, pull requests and combined check states. Fixture tests cover
origin changes before and during lookup, malformed and partial responses,
access and identity mismatch, link construction, keyboard navigation, returning
to Worktrees and privacy mode. Offscreen renders use simulated data. Live
authenticated GitHub and native browser opening remain unverified.

Summary has headless coverage for shared worktrees, task dependencies, excluded
text, narrow and wide layouts, confirmation cancellation, privacy mode and
loopback HTTP responses. Offscreen renders use test data. Live model and native
window checks remain open. The Claude PTY fixture also checks status reporting
after changing directories and launching directly in interactive zsh and bash.

- Review is available through Agents → Worktrees → Compare changes. The local
  implementation includes directory-grouped paths, paged diffs, lexical
  highlights, visible terminal test summaries and confirmed index actions.
- `mise run test-agent-ui` passed 45 checks. The temporary Git fixture covers
  edits that cancel across scopes, stale work, the wrong branch, preserving
  unstaged content, a binary file and a combined patch over 4 MiB. A virtual
  GPUI window exercises keyboard navigation, cancellation and confirmed staging.
- Native 780×700 and 1120×700 renders exposed incorrect selection via
  symlinked worktree paths. The fix resolves Git roots off the UI thread.
  Both layouts now show the selected file beside its diff. The Git test
  covers a nested directory under a symlink and a disappearing repository.
- Review labels terminal test output by agent, workspace and pane. Revision
  attribution still needs a recorded test run. Long filenames and accessibility
  need further visual checks.
- Local History requires saved consent and pauses immediately in privacy mode.
  The latest 200 summaries are searchable and removable. Virtual tests
  cover closing the original window, opening History in a second window,
  deletion, file permissions, preserving an unreadable archive and retry.
  Two separate native fixture launches showed four then eight records.
  The History follow-up below covers the updated path labels.
- The combined Agents, Mission Control and settings filters passed 68 tests
  with runtime shaders and virtual GPUI windows.
- Activity Feed records up to 128 status transitions in memory. Three virtual
  tests cover window scope, replacement sessions, navigation, retention,
  filtering and both close controls across 760×520 and 1420×720 layouts.
  A real desktop visual check is deferred to avoid interrupting the user.
- Opt-in Resume uses the provider's exact session ID and a per-launch
  private Unix socket. The combined headless run passed 84 tests across
  desktop, CLI and protocol. Synthetic fixtures cover duplicate launches,
  invalid identities, changed branches, replaced files and deleted history.
  Live provider compatibility remains open.
  Native window checks are deferred to avoid changing desktop focus.

- Hibernate requires confirmation, a recoverable completed turn, and a
  matching terminal, session, archive record and provider environment.
  The original pane remains available after shutdown. A combined 85-test
  headless run covered stale reports, unsent input and active processes.
  Six focused History and Hibernate checks passed after keyboard navigation
  was added. The virtual lifecycle fixture exercises keyboard confirmation,
  cancellation, stopping only the selected PTY, persisting the outcome,
  and resuming in a fresh workspace with the exact ID and no task argument.
  This fixture uses a local test client. Real provider retention and
  resume behavior, accessibility and native layout still need verification.

- The local task board under Agents supports explicit prompt storage,
  prerequisites, review before launch, approval, cancellation and retry.
  Tasks require manual dispatch. A per-attempt lock prevents requeueing
  while the previous terminal runs. Matching Done and Error reports advance
  only the original attempt. Cancellation stops tracking and leaves the
  process untouched.
- The combined headless run passed 88 tests across CLI, desktop and protocol.
  A virtual board fixture exercised cancel and save, prompt argument fidelity,
  launch through a fixture client, a PTY completion report, explicit approval
  and privacy mode. Storage tests covered cycle rejection, approval gates,
  duplicate claims, retries, stale writes, permissions and a corrupt file.
  Further checks include concurrent app instances, interrupted launches,
  layout and accessibility.

- Team dispatch has a review screen, explicit confirmation, atomic task
  claims, per-task process leases and separate Git worktrees. The combined
  desktop, CLI and protocol run passed 90 tests. Six focused Git, board and
  team checks passed after the retry and post-checkout checks were added.
  The virtual three-member exercise cancelled the first confirmation,
  then started two concurrent fixture processes around a failed middle
  launch. It verified literal prompts, a clean original checkout, preserved
  worktrees and a new retry destination. Additional tests checked collisions,
  stale plans, atomic claims and duplicate dispatch. Real-provider behavior,
  abrupt app termination during launch, and native layout remain unverified.

- Workflow templates preserve independent task settings and prerequisite
  graphs. The 93-test headless run covered legacy board loading, saving
  and removing a workflow, cancellation, a per-run brief, deleted source
  tasks, dependency remapping, duplicate queue prevention, cycles, oversize
  prompts and full boards. The virtual keyboard fixture verified that
  queueing creates no workspaces. Native layout and accessibility checks
  remain open.

- Unix team channels are opt-in per launch. Posts are attributed to a
  launch grant, including children inheriting that grant. A local CLI
  round trip, separate team sockets, forged sender rejection, bounded
  messages, cursor gaps, dropped members and revocation were exercised.
  The combined headless run passed 96 tests. Eight focused checks passed
  after adding channel redraws and inheritance guards. They included
  a virtual privacy-mode change and team dismissal without process exit.
  To include the real CLI round trip, first build the debug rmuxctl via
  `mise exec -- cargo build --locked -p rmux-cli`, then run
  `mise exec -- env RMUX_TEST_CHANNEL_CLIENT="$PWD/target/debug/rmuxctl" cargo test --locked -p rmux-desktop --features ui-tests,gpui/runtime_shaders -- --include-ignored agent_channel_`.
  Live provider environment filtering and native layout remain unverified.

- Opt-in launch usage supports Codex request counts and Claude Code
  context and estimated session cost on Unix. The combined headless
  run passed 106 tests. Five focused checks passed after extending the
  virtual launcher fixture to verify default-off behavior, an expanded
  dashboard card and privacy revocation. The receiver test used the
  debug rmuxctl with synthetic input via RMUX_TEST_USAGE_CLIENT. It also
  covered malformed packets, provider mismatch and cleanup. Live hook
  delivery, Claude status line compatibility, keyboard access to launch
  toggles and native layout still need verification.

- Quiet alerts are disabled by default. A saved interval adds a local
  attention indicator and at most one notice per quiet period. The
  combined headless run passed 107 tests. Seven focused checks passed
  after extending timeout and snooze handling. The virtual test advanced
  the scheduler with a simulated old report, preserved Working, snoozed
  from the Inbox, changed the saved threshold twice without a duplicate
  notice, resumed progress and exercised muted, multiple-report and
  privacy cases. Native notification delivery, long sleep and wake,
  and live provider timing still need verification.

- Local project memory supports an explicit save, single-launch attachment
  and confirmed deletion. The combined headless run passed 110 tests.
  Fifteen focused checks then passed, including virtual keyboard editing,
  privacy revocation, cancellation and a fixture PTY launch that received
  notes while the persisted task stayed unchanged. Storage tests checked
  stale edits, malformed files, folder replacement, symlinks, access mode,
  mismatched providers and deletion after a move.
- A separate temporary GPUI test renderer used the macOS font system
  and a Metal texture with synthetic reports and terminal output. The
  1050 × 810 dark-theme captures exposed a cramped Inbox heading, an
  inconsistent workspace badge and a clipped last line in the dashboard.
  Rechecked the rendered cards after adjusting the preview line budget.
  Native window behavior, accessibility, other viewport sizes and real
  provider launches still need checking.

- Team channels now support a bounded wait for another task's post. Eight
  focused desktop and CLI tests passed with the debug rmuxctl, including
  sender filtering, timeout, a cancelled CLI process, simultaneous posts,
  gaps, duplicate waits, member exit and revocation. Virtual GPUI covered
  privacy and partial team launch. Offscreen 1280 × 880 dark and 720 × 740
  light renders showed a live CLI wait with synthetic tasks. An idle agent
  still needs another turn. Live provider tool use remains unverified.

- Review handoff uses **H**, provider selection, an editable prompt and
  confirmed local task creation. Ten focused tests plus one offscreen render
  passed. A virtual GPUI test used a temporary Git repository and local PTYs
  to check cancellation, edits during confirmation, refresh, saved prompt
  content, provider choice, preservation of the original terminal and privacy
  cleanup. Dark 1280 × 880 and light 720 × 740 captures used a fixture
  checkout. Native keyboard routing, accessibility and live provider execution
  remain unverified. The task targets the current checkout at launch. Review
  does not freeze files or copy uncommitted changes into new worktrees.

### Local schedule evidence

Fifteen focused desktop tests passed across schedules, tasks, teams and
workflows. Temporary boards and controlled timestamps covered four concurrent
pollers, permission changes, lease contention, a full board, overlapping runs,
reload, one catch-up, paused schedules and removing the source workflow.
Calendar tests covered invalid dates, leap days and daylight saving gaps and
folds. A simulated mismatch between a stored timestamp and its rule left
other tasks accessible. Virtual GPUI covered keyboard creation, pause, resume
and deletion. Offscreen dark and light renders at 1280×880 and 720×740 used
sample tasks and a simulated due time. Live sleep/wake, unattended provider
execution and remote ownership have not been validated.

The follow-up suite passed 18 focused tests. A virtual GPUI window covered
confirmation, cancellation, revocation and privacy changes. A temporary Git
repository, real PTY and stand-in CLI exercised isolated checkout, model
and prompt arguments, changed prompt, binary fingerprint and commit checks,
duplicate attempts, slot contention and preserving the active workspace.
A simulated clock drove one window timer through a single dispatch.
An accelerated timer stopped the PTY and marked an unreported attempt
failed. This does not establish live provider behavior, coverage of external
plugins or managed policy, or a full wall-clock scheduling cycle.

### Designated host evidence

Assignment uses a per-schedule fingerprint of the system identity and a
fresh assignment ID. The task board checks the ID when claiming manual,
team, device-requested and automatic starts. Release pauses future runs
and retires the assignment. Pending work stays locked to its original
assignment and already claimed work can continue. Independent boards
have no distributed coordination.

36 focused tests passed. Two simulated identities on one temporary board
covered offline time, catch-up, unavailable identity, stale assignment,
duplicate polling, rejection of foreign task and team claims, release,
deletion and reassignment with clock rollback. The macOS keyboard fixture
used the system identity for assignment, release and reassignment. A timer
fixture launched a stand-in provider once under a host assignment.
Offscreen GPUI rendered sample schedules at 1280 × 880 in dark mode and
720 × 740 in light mode. Live tests with two computers, a Linux host,
sleep and wake, and a real provider remain outstanding.

### Run history and Inbox evidence

32 focused tests passed across schedules, Tasks, Inbox, worktrees, Review,
handoff, teams and workflows. A two-step workflow fixture opened a linked
worktree and diff after the terminal lease ended, then restored the selected
run after a new event arrived. Git fixtures rejected a moved checkout, a
renamed branch and a stale attempt after retry. A local PTY test followed
the terminal after its completion report. Virtual Inbox tests covered
scheduled failures, review and ready items, hidden completed filters, stale
selection and privacy mode. Offscreen renders used sample data. Live
cross-window moves, external provider sessions and optional scheduled
notifications still need verification.

### Scheduled task alerts

The local watcher offers count-only alerts for new failures, reviews and
ready steps. Saved opt-in and privacy settings gate both the popup and the
background desktop request. Opening the Scheduled Inbox never approves or
launches a step. A pinned summary can stay visible while the alert appears.
An active handoff draft or dialog prevents the alert from replacing it.

51 focused tests passed across schedules, settings, notifications, Summary,
Inbox, Review and related task flows. Fixtures covered silent startup,
coalescing, retries, immediate claims, popup expiry, stale clicks, routing
and privacy. Dark 1280 × 880 and light 720 × 740 offscreen renders used
sample data. Native OS delivery and clicks, sleep and wake, and simultaneous
real windows still need live verification.

### Bounded recurring approval evidence

50 focused desktop tests passed. A simulated clock drove three distinct
launches in temporary Git worktrees with real PTYs and a stand-in provider.
Each later claim required the original attempt after exactly Submit and
Approve. A changed attempt was rejected, and no fourth launch was authorized.
A virtual window timer encountered an overlapping terminal on the second
date, recorded the overlap and dropped the remaining approval. Virtual UI
tests covered cancelling, switching scope, confirming and revoking.
Offscreen renders covered dark and narrow light layouts. These tests do
not cover live providers, real calendar waits or unattended workflow chains.

### Scheduled workflow evidence

53 focused tests passed. A two-step fixture with a prerequisite later in
the saved list launched in dependency order in separate Git worktrees.
An accelerated window timer with real PTYs and a stand-in CLI held the
second step until approval and terminal exit, then passed the second
step's model. Checks rejected a stale attempt, mismatched occurrence
position, expired or revoked approval and duplicate launch. Virtual UI
tests covered invalid model input, confirmation, revocation and scrolling
to the second field with Tab. Offscreen dark and narrow light renders
used sample tasks. Live mixed providers, sleep during a chain and external
policy changes still need validation.

### Scheduled launch file checks

Single-task and workflow reviews now expose the file paths checked for
each step. Host checks include the resolved executable path, selected
system policy files, and bounded scans of provider settings, rules,
hooks and skills. A Git tree listing from the reviewed commit supplies
the expected project files. The new worktree must match those paths,
executable bits and raw blob contents before the provider starts.

39 focused tests passed. Temporary Git and local configuration fixtures
covered same-length edits, added rules, managed settings, links, deleted
instructions and an ignored Claude settings file with clean Git status.
An injected post-checkout Codex setting failed the attempt before the
stand-in executable wrote its marker. Six affected tests passed again
after layout and ancestor scan changes. Offscreen GPUI at 1280 × 880
and 720 × 740 used synthetic host paths and a temporary Git commit.
External tool behavior, live providers, server or OS-managed policy
and concurrent edits after the last check remain outside this evidence.

### Scheduled provider selection

Single-task and workflow reviews show the provider path and its resolved
target when different. A versioned desktop-to-rmuxctl command carries
the absolute path and Unix file identity. Both hook-enabled launches
and direct execution recheck metadata before starting the reviewed
alias. Neither searches PATH again for the provider.

58 CLI and protocol tests and 26 schedule tests passed on macOS. The
desktop PTY test ran the built rmuxctl with stand-ins for Codex and Claude,
verified literal prompt and model arguments and hook directories, and
rejected a retargeted link. CLI tests also covered deleted and modified
executables, invalid arguments and decoys on PATH. Both provider hook
integration scripts passed. Offscreen GPUI renders at 1280 × 880 dark and
720 × 740 light used example paths. Live accounts, programs selected by
shims and replacement between the final check and execution remain
outside this verification.

### Mobile host identity and reconnect

Each tab shows the sharing session ID in its title and labels the host,
device and connection separately. Five failed polls clear the display
and pause retries. Reconnect uses only the existing in-memory grant.
Revocation or a changed host clears the session. Hiding the page clears
the screen, draft and launch confirmation and invalidates pending reads.

For the optional browser check, use an existing Chrome executable and
Node 24 from mise. Set `RMUX_TEST_SCREENSHOTS` to an existing directory
to capture the dark, light and disconnected states.

```sh
RMUX_TEST_CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  mise exec -- cargo test --locked -p rmux-desktop --features ui-tests,gpui/runtime_shaders \
  agent_remote_two_host_browser -- --ignored
```

17 focused remote tests passed. The expanded browser test passed again
with a synthetic terminal. Two real loopback listeners served separate
headless Chrome tabs at 390 × 740 dark and 320 × 740 light. A short
simulated outage required reopening terminal text. A longer one expired
the screen grant while status recovered under the same device ID.
Revoking one device while its tab was hidden left the other connected.
Both listeners ended with no paired devices. This exercises two sharing
sessions on one Mac. Separate machines, physical phones, cross-machine SSH forwarding
and a live tailnet remain unverified.

### Review checkout identity and recovery

Review rechecks the checkout before changing the index or saving a handoff.
On Unix this includes the Git directory device and inode. A refresh can
fall back to the scope overview when the selected file disappears.
Confirmation still requires the original file. Locked and detached
checkouts show a read-only explanation. Narrow layouts group scope tabs
and stack the file list above the patch.

Eight focused Git and Review tests passed on macOS. Temporary repositories
covered an identical replacement clone for both staging and handoff,
locking after preview, detached HEAD, missing paths, a reverted selection,
binary and oversized diffs and independent index and working-copy edits.
Virtual keyboard tests covered cancel, stale approval, refresh and retry.
Offscreen GPUI rendered a temporary linked worktree at 1280 × 880 dark and
720 × 740 light, including a lock acquired while confirmation was open.
These checks cannot exclude a filesystem change after final validation.
Terminal test summaries still lack revision provenance.

### Review handoffs at launch

New handoffs retain the original checkout identity in the task settings.
The task board shows the reviewed branch. The launch form keeps the
source read-only and explains how isolation affects live edits. Retries
and workflow copies retain the source independently of the worktree
created for a particular attempt. Manual and device-requested launches,
teams and scheduled starts check the source before claiming work and
again during setup. Existing tasks without a saved identity keep their
original behavior. A live handoff follows edits and commits on the same
branch. It does not preserve a snapshot of the patch.

On macOS, 23 focused tests passed across review, tasks, teams, workflows,
schedules and device requests. The handoff fixture checked persistence,
attempted removal of the source identity, an identical replacement clone,
a branch switch, a lock, subsequent edits and keyboard traversal. The
replacement test uses Unix filesystem identity. Offscreen GPUI renders
covered 1280 × 880 dark and 760 × 820 light. The tests used temporary
repositories and did not send a handoff to a live provider.

### Isolated handoff revisions

New handoffs store the reviewed commit in the task base independently of
the editable prompt. Manual isolation, team planning and scheduled starts
use that commit even after the original branch advances. A dependent
workflow step with an unverifiable review base stops approval before any
step starts. A handoff with a recorded checkout and a moving base can
still launch in the original checkout. Isolation requires a new review.

On macOS 56 focused tests passed. A local shell launched through the task
board read the reviewed bytes in its own Git worktree after the source
advanced and acquired new edits. The original edits stayed in place.
A two-step schedule fixture checked both reviewed commits and rejection
of a moving base. The separate scheduled PTY test passed with the built
rmuxctl and fixture provider scripts. No live provider was invoked.
Offscreen GPUI showed the populated isolated branch and destination
with visible launch controls at 1280 × 880 dark and 760 × 820 light.

### Review test evidence

On Unix, **T** in Review opens Tests for an unlocked checkout with agent
previews enabled. A typed command requires separate confirmation. The
last run stays in memory with its arguments, local start time, HEAD,
duration, process status and up to 8 KiB of combined output. Git diffs
against HEAD for the index and working tree are compared before and
after execution and on refresh. Terminal excerpts remain unverified.

Eleven Git and Review tests passed on macOS. Local processes covered
quoted arguments, output clipping, exit 7, timeout, cancellation,
changed tracked contents, staging and rejection of stale launch input.
Virtual keyboard tests covered cancel, confirmation, focus restoration,
a stale result after refresh and privacy clearing. Offscreen GPUI ran
a local test script against a temporary linked checkout, then changed
the tracked source and refreshed at 1280 × 880 dark and 720 × 740 light.
The comparison excludes untracked and ignored files, transient changes
between samples and external dependencies. Exit status cannot prove
individual test coverage.

### Review command cleanup

On Unix a dedicated helper owns a process group for each Review test.
It watches a private socket and stops its group if the app disappears.
Normal completion, cancellation and timeout also clean up workers in
the group. The helper accepts no program name, target PID or output.

Six focused tests passed on macOS. Killing a fixture parent closed the
shell and worker output channel while an unrelated process survived.
Other cases covered a background worker after normal command exit, loss
of the helper, timeout, Stop, command results and keyboard confirmation.
The combined desktop and CLI debug build passed. The built desktop
helper rejected a bad handshake and stopped its shell and worker on
socket closure. A separate process calling setsid survived as expected
and was explicitly cleaned up by the fixture. This is process-group
cleanup only. Linux runtime and simultaneous loss of the helper and app
remain unverified.

### History checkout identity

Resume and Hibernate check the saved Git directory and common directory
identities, or that a plain folder is still outside a Git checkout. A
named branch may advance. A detached checkout requires the full saved
commit. Reports for the same saved target retain its original file and
directory identities. A reported branch switch must match the same Git
checkout. Records predating these checks remain searchable and point users
to the provider for recovery. History shows shortcuts on the selected
row and groups narrow actions beneath the session details.

14 focused macOS tests passed, then seven affected tests passed after
the layout and Hibernate changes. Fixtures covered matching detached
prefixes, replacement Git and common directories, changed provider files
followed by status updates, broken worktree pointers, legacy records and
restoration. A virtual window created Git metadata during confirmation
and verified that Hibernate left the PTY running. After restoring the
folder, recovery with a fixture client succeeded. Offscreen GPUI used
synthetic records at 1280 × 880 dark and 720 × 740 light. Live provider
retention, native keyboard dispatch and changes after the final filesystem
check remain unverified.

### Phase 1 follow-up — concurrent recovery

Desktop and reviewed mobile resumes now reserve the exact provider and
case-normalized session ID before launch. Participating macOS and Linux
processes sharing the same home directory use nonblocking open file
description locks on a private, empty file. The reservation survives
pane disposal until process exit and PTY output drain. A separate rmux
process can refuse a duplicate without gaining control of the terminal.

18 focused macOS tests and the desktop development build passed. A child
process verified conflicts, independent providers and IDs, and cleanup
on exit without destructors. Fixtures also checked symlink and hard-link
rejection, shutdown of a real local cat PTY after dropping capture, team
launch, Hibernate and reviewed mobile recovery. The lock cannot coordinate
independent CLIs, older builds, distinct lock files or other machines.
Linux runtime behavior and live Codex and Claude sessions remain unverified.

### Phase 2 follow-up — partial team recovery

After a partial launch the board selects the first failed assignment.
Requeue stores a fresh branch suggestion for an attempted isolated task
and retains the previous checkout links until the next launch. Compact
rows fit three assignments above the detail panel in narrow windows.
Background task edits, team claims and checkout binding wait up to 200 ms
for brief board contention before reading and comparing the task revision.
Process ownership checks still return immediately.

14 focused macOS tests and the desktop development build passed. The virtual
team test launched two local fixture clients around a missing client, closed
the channel, requeued the failed member by keyboard and verified that the
replacement received the original prompt in a new Git worktree. Both other
terminals stayed open with unchanged task records. Other checks covered
a stale approval racing cancellation, temporary lock contention, colliding
branch paths and requeue before first launch. Offscreen GPUI renders used
synthetic task states at 1280 × 880 dark and 720 × 740 light. Live provider
retries, native keyboard handling and interruption during checkout remain
open checks.

### Phase 2 follow-up — interrupted team preparation

Team claims persist a preparation marker before Git runs. The task board
shows Preparing and prevents submission for review during setup. Before
launch, rmux rechecks checkout identity, the exact task and host eligibility.
On Unix it also verifies the reviewed commit, branch and common Git folder.
Once the provider could have started, the preparation marker is absent.
Board refresh recovers abandoned preparation under both board and attempt
locks, preserving cancellations, checkout links and uncertain dispatches.

15 focused macOS tests and a desktop development build passed. A separate
test process held four assignments during a refresh and exited without
dropping its locks in application code. Refresh recovered exactly two
assignments, one before checkout and one after binding. A cancelled member
and one past the launch boundary stayed unchanged. A branch rename stopped
a fixture launch. Offscreen GPUI showed recovered sample data in dark
1280 × 880 and light 720 × 740 windows. Killing Git mid-write, live
providers and a crash after the final dispatch marker remain unverified.

### Phase 3 follow-up — session health and usage freshness

The selected agent Summary separates status report age, elapsed time,
progress, quiet duration, remaining Inbox snooze and usage sample age.
Claude readings include a context bar when supplied. Codex labels the
latest request and unavailable fields. Usage can reset the quiet timer
only for the matching provider. Claude redraws, omitted metrics and
capacity changes alone do not count. Codex completion events count
even without token values.

13 desktop and two CLI tests passed on macOS with a development build.
A local PTY and Unix socket exercised mismatched usage, matching activity,
snooze clearing, notice deduplication and receiver shutdown. A fixture
hook sent numeric usage through the local rmuxctl executable. Offscreen
GPUI rendered sample Codex and Claude data and the snoozed Inbox at
1280 × 880 dark and Claude at 660 × 780 light. Live provider delivery,
OS notification banners and physical sleep behavior remain unverified.

### Phase 3 follow-up — project memory at launch

The memory editor shows the source branch or detached revision on Unix
and separates local storage from the single-launch sharing decision.
A save gives each note a fresh revision. Recreating identical text
cannot reuse an earlier attachment. The launcher keeps permission
revocable during background work, rechecks the repository and note
before spawning the provider and coordinates that handoff with rmux
saves and deletes. Isolated launches also verify the created checkout
on Unix. Task launches recheck the saved assignment and host eligibility.

17 focused macOS tests and the desktop development build passed. Virtual
windows exercised privacy revocation after queuing a launch and a successful
local PTY fixture delivery. Storage fixtures checked legacy note upgrades,
branch changes, deletion conflicts and identical replacement notes.
Offscreen GPUI rendered sample notes at 1280 × 880 dark and 690 × 740
light. The final check cannot retract an already dispatched prompt or
prevent external filesystem changes after verification. Live provider
handling and native keyboard accessibility remain unverified.

### Phase 3 follow-up — schedules in the work summary

Summary shows scoped Git totals alongside agent reports. Profile-wide
task counts separate host restrictions from dependencies and preparation
from dispatch. The next local schedule and its time stay on the desktop.
The optional AI handoff uses reviewed snapshot counts even if the board
changes during confirmation. Only the optional relative file list can
add filenames to that snapshot.

14 focused macOS tests and the desktop development build passed. Tests
covered shared worktrees, schedule ownership, paused and missed runs,
privacy, changes during confirmation, keyboard navigation to schedules
and a loopback model fixture. Offscreen GPUI rendered synthetic reports
at 1280 × 880 dark and 760 × 820 light. Live model quality and physical
multi-host operation remain unverified.

### Phase 3 follow-up — GitHub checkout changes

The local preview binds the owner and repository to the resolved worktree
and Git directory, including device and inode on Unix. Loading checks that
binding before and after the request. Opening a link verifies it again
locally. The view shows the snapshot time and limits shortcuts to available
actions. Privacy and profile changes clear the panel. A request already
sent cannot be recalled.

Eight focused macOS tests and a desktop development build passed. Git
fixtures exercised an origin change and a replacement Git directory with
an identical remote. GPUI recorded a selected issue URL and verified a
changed origin prevented a subsequent open. Offscreen renders used sample
data at 1280 × 880 dark and 720 × 740 light. Live GitHub authorization,
server-side repository transfers and native browser behavior remain
unverified.

Pull requests and issues now keep independent selections by number across
refreshes. When the selected item leaves the results, the panel removes
the browser action and prompts for a new selection. The GPUI fixture
reordered both lists, switched tabs, removed the selected issue and
verified that Enter left the previous URL unchanged. Ten focused tests
passed. Offscreen renders covered the pull request list at 1180 × 850 in
dark mode and the missing issue at 740 × 850 in light mode. Both used
sample responses.

### Phase 4 follow-up — mobile screen expiry and draft privacy

The browser counts request time against the screen grant and the six-second
frame lifetime. An offline event invalidates pending reads and clears the
screen and unsent drafts immediately. Hide terminal sits above the output
and reply controls. Closing the view leaves an already submitted reply
pending until withdrawal, cancellation, approval or expiry.

17 focused remote checks passed. The expanded two-host Chrome check also
passed separately, as did the desktop development build. At 390 × 740 dark
and 320 × 740 light the browser exercised a shortened deadline, an offline
event between polls, reconnect, draft submission and withdrawal, hiding a
tab and revocation during an open terminal with an unsent draft. The local
PTY fixture recorded no input. Both loopback hosts ran on one Mac with
synthetic reports. Mobile OS suspension and physical network changes remain
unverified.

### Phase 4 follow-up — alert approval and subscription changes

The phone must name the current desktop alert grant when enabling or
muting notifications. A late permission prompt cannot enable alerts for
a replacement grant. A delivery failure belongs to one subscription,
even if a phone mutes and then subscribes at the same endpoint again.

17 focused remote tests passed. The final three alert and browser checks
and the desktop development build also passed after the subscription
identity change. The optional two-host browser check now includes a
separate isolated document running the dashboard at 320 × 740 in both
themes. Simulated notification and worker APIs exercised permission denial,
revocation while subscribing, paused setup, declined replacement, mute and
cleanup on failure. No push service was contacted. Real OS permissions,
background wake and delivery on a physical phone remain unverified.

### Phase 5 follow-up — visible approval scope

Upcoming dates distinguish automatic starts from queue-only occurrences.
The manual preview identifies provider defaults and checkout behavior.
Remaining approved steps retain their model, commit and worktree details
in memory in execution order, mapped back to the correct step cards.
A mismatched schedule hides those details and offers refresh or revocation.
Long reviews support Page Up, Page Down, Home and End.

27 focused tests and the desktop development build passed. Coverage includes
a workflow with reversed dependency order, advancing to a different model,
revocation, changed snapshots, three-run dates and keyboard scrolling. The
real rmuxctl launcher used local provider stand-ins in a PTY. Offscreen GPUI
rendered synthetic workflows at 1280 × 880 dark and 735 × 790 light. Model
availability and account policies at live providers remain unverified.

### Phase 5 follow-up — interrupted setup and terminal outcomes

Automatic claims now record preparation before worktree creation. The
launcher clears that marker under the board lock before starting the PTY.
Opening or refreshing Tasks can recover a preparation whose run lease
has been released. Once launch is possible, recovery leaves decisions
to the user. An unchanged attempt can record a runtime limit, setup
failure, missing result or provider error without storing terminal text.
Tasks, run history and the Scheduled Inbox display the reason until the
next attempt starts.

41 focused checks passed. Eight final checks passed after refinements
to Inbox, requeue and preparation labels. The desktop development build
succeeded. Tests used a local PTY and a virtual clock for timeout, dropped
a lease after Git checkout to simulate interruption and checked that late
reports leave retries and reviewed tasks alone. Offscreen GPUI rendered
synthetic failures at 1280 × 880 dark and 760 × 820 light. Actual process
crashes, overnight sleep and live provider timing remain unverified.

### Phase 5 follow-up — recovery across process death

Tasks, run history and the Scheduled Inbox now flag **Check result**
when a scheduled step may have started but its run lock is free on the
assigned host. This observation is local and transient. Reading the Inbox
doesn't change a task or initiate a retry. Setup recovery also checks host
ownership before changing a task.

Two macOS tests killed a disposable test process with SIGKILL and started
a fresh process against the same board. Both verified that a concurrent
refresh left the live owner alone and a stale claim could not replay the
occurrence. Interruption after binding a real Git worktree during setup
preserved that worktree and recovered to Failed. Interruption after a
local fixture client wrote its marker kept the task open and blocked the
next occurrence as an overlap. The clock was supplied by the test.
These checks cover the scheduler process boundary. A crash of the full
desktop UI, machine sleep and live provider behavior remain unverified.

43 focused tests passed and the desktop development build succeeded.
Offscreen GPUI renders used synthetic tasks in dark and light themes.
The narrow Scheduled Inbox now places the status after the task name
so longer labels have room.

### Phase 5 follow-up — sleep and clock changes

The runtime limit starts at terminal setup. While a scheduled terminal
runs, rmux checks elapsed time every five seconds using a clock that
counts sleep on [macOS](https://github.com/apple-oss-distributions/Libc/blob/main/gen/clock_gettime.3)
and [Linux](https://man7.org/linux/man-pages/man3/clock_gettime.3.html).
The ordinary executor timer remains armed in parallel. A missing initial
clock reading leaves only that timer. A later failed reading is retried.
Stop requests after wake depend on the app getting CPU time.

32 scheduling tests passed. A simulated multi-day sleep expired a
three-date approval. Moving civil time back to the original minute
didn't revive it. One manual catch-up succeeded and a duplicate failed.
A separate test advanced elapsed time independently of the executor,
including a transient clock failure. Three focused checks passed after
refinement, including a real local fixture PTY with a virtual timeout.
The desktop development build passed. Offscreen GPUI showed the sleep
rule in both approval editors at 1280 × 880 dark and 760 × 820 light.
Physical suspend, live providers and Linux runtime remain unverified.

### Phase 1 follow-up — History after restart and deletion

A fresh test process opened 15 synthetic summaries saved by its parent.
Two GPUI windows searched the archive. Deleting a record in one window
updated the other and preserved its search and second-page selection.
Both a new report during Delete and an additional session during Clear all
invalidated confirmation. A fresh confirmation cleared both views and the
parent verified removal on disk. Separate running processes still need
manual refresh. Deletion compares the reviewed data under the file lock.

12 focused History, Resume and Hibernate tests passed, including opt-in,
privacy, the 200-entry cap, file permissions, corrupt archive recovery
and resume checks. The development build passed. Offscreen GPUI showed
folder and branch labels, keyboard selection and filtered counts at
1280 × 880 dark and 760 × 820 light. These used fixture data. Native
assistive technology and live provider behavior remain unverified.

### Phase 1 follow-up — live Activity navigation

Activity keeps a visible keyboard selection on the same report as new
events arrive. A count in the header jumps to the latest report, as does
Home while the feed has focus. Switching scope resets that count. When
the selected event leaves the 128-report buffer, Enter cannot substitute
another event. Users can select again with the arrow keys.

20 focused checks passed, followed by six covering the updated resize,
scope and navigation behavior. The regression test measures the selected
row against the viewport after bursts of reports and a resize from
1380 × 820 to 760 × 600. It exercises the count button, eviction and
keyboard recovery. The desktop development build passed. Offscreen GPUI
renders with synthetic events covered 1280 × 880 dark, 760 × 820 light
and privacy mode, which removes workspace and pane labels from the feed.
Live provider timing and native accessibility remain separate checks.

### Phase 1 follow-up — Review file selection and long paths

Review preserves filename endings in the list and separates the full name
from the folder above the diff. Paging through files selects and loads a
file on that page. Page Up and Page Down scroll within the current diff
page. A single binary file has an explanation and no index action.

16 focused checks passed, then three navigation and confirmation checks
passed after scroll refinements. A disposable Git checkout held 18 similarly
named staged files with literal brackets and a binary file. Virtual keyboard
navigation crossed a file page, checked selection bounds at two sizes,
scrolled a 150-line change, switched diff pages and confirmed Unstage.
Only the named file left the index and its working copy remained.
The desktop development build passed. Separate offscreen GPUI renders
showed nested names and binary changes at 1280 × 880 dark and file
navigation at 760 × 820 light. Native accessibility remains unverified.

### Phase 2 follow-up — matching team updates

A successful channel wait identifies the first qualifying post by sequence
and sender. The channel shows each current member’s latest wait and flags
matches outside the retained history. A match verifies the sender and
sequence only. The receiving agent must still interpret the post.
When the displayed room closes, Next channel can reach the last open room.

Ten desktop checks and three CLI and terminal checks passed, including a
local rmuxctl round trip, identical posts from multiple senders, member exit,
revocation, retention rollover, client cancellation, privacy and switching
channels after closure. The desktop development build passed. Offscreen GPUI
renders at 1280 × 880 dark and 760 × 820 light used local CLI clients and
sample messages, including a teammate losing access during a wait.
Live provider behavior remains unverified.

### Phase 2 follow-up — blocked task navigation

The board and schedule history distinguish waiting tasks from queued work
blocked by a failed or cancelled prerequisite, including indirect failures.
Host locks keep priority. B follows a direct prerequisite toward the nearest
stopped task. Esc retraces the path after a requeue. The picker explains
cycles before submission. Referenced tasks explain why deletion is unavailable.
The locked board mutation still checks cycles, references and readiness.

Eleven focused task, workflow and run history checks passed along with the
desktop development build. A virtual four-task board covered cycle prevention,
keyboard and mouse navigation past an unrelated queued prerequisite, a
blocked delete, requeue, continued approval gating and returning two steps.
Offscreen GPUI renders used sample tasks at 1280 × 880 dark and 760 × 820
light. These checks did not exercise live providers or native accessibility.

### Phase 5 follow-up — workflow progress and recurring launch checks

Schedules distinguishes waiting for a result, review, terminal closure and
the scheduled terminal slot. Enter opens the exact pending step from a
matching schedule snapshot. The panel shows the workflow deadline and
separates the previous auto-start outcome from the next run's controls.
Recurring single-task approvals recheck the previous approved attempt
under the board lock after checkout and before creating the terminal.

Nine focused checks and the desktop development build passed. One test
removed the prior result during checkout, retained the worktree and verified
setup failed before the test provider started. Another opened the earlier
of two tasks for review and removed and restored a prerequisite. The changed
revision ended automatic progression without creating the second worktree.
Offscreen GPUI captures at 1280 × 880 dark and 760 × 820 light used a
temporary Git repository, simulated time and a local test provider.
Physical sleep and live provider behavior remain unverified.

### Phase 4 follow-up — mobile request confirmation across reconnects

Review, confirmation and withdrawal use separate controls. Review shows
the target and host together and moves keyboard focus to Back. Reconnecting
drops confirmation. The client counts status transit time against the
offer lifetime and ignores pre-submission status responses after a request.
Only a fresh pending status enables withdrawal. The desktop still checks
the exact ticket, device and deadline and requires its own approval.

17 focused remote checks passed. The two-host browser check also passed
after separating Review and Confirm, as did the desktop development build.
Headless Chrome at 320 × 740 light and 390 × 740 dark verified a saved
task offer, simulated offline and online events, an expired local deadline,
a delayed status response, repeated clicks and withdrawal. The browser
observed one request and one withdrawal. Both listeners ran on loopback on
one Mac. No provider was launched. Physical phone behavior and remote
provider startup remain unverified by this check.

### Phase 4 follow-up — mobile reply lifetime and delayed responses

The phone accounts for time in transit against the reply deadline separately
from the terminal grant. It clears a submitted draft immediately and waits
for fresh status before offering withdrawal. The desktop rejects withdrawal
without a pending draft. The editor wraps long lines and measures UTF-8
bytes. Pasted line breaks and oversized text stay visible for correction.

17 focused remote checks passed. After the wrapping change the two-host
Chrome check and desktop development build passed. The browser exercised
512 and 513 bytes, pasted line breaks, independent reply expiry, delayed
status and submission responses, hiding and reopening during submission,
repeated clicks and withdrawal. One draft and one withdrawal reached the
request handler in the browser and the local terminal recorded no input.
Screenshots used 390 × 740 dark and 320 × 740 light emulation, a synthetic
question and loopback listeners. Native phone keyboards remain unverified.

### Phase 3 follow-up — missing counts and measurement precision

The current CLI distinguishes an unmetered Codex completion from a
SessionStart reset. Summary counts completed request reports since the
last reset and leaves missing token values unavailable. A legacy all-null
Codex packet is treated as a reset because its origin is ambiguous.
A fresh matching usage update suppresses the live quiet badge immediately
on render. Earlier notices stay in notification history. CLI and desktop
format context basis points and estimated USD to preserve small charges
and keep the displayed percentage consistent with the warning threshold.

12 desktop checks, three CLI checks and the combined development build
passed. The built CLI delivered synthetic Codex completions and a session
reset to a desktop monitor. Two Claude status line fixtures verified the
numeric datagrams and CLI output for 89.99%, 90%, USD 0.000001 and missing
cost. Offscreen GPUI renders at 1280 × 880 dark and 660 × 780 light used
synthetic reports. Live provider delivery and billing remain unverified.

### Phase 5 follow-up — missed run recovery

Schedules and the matching Run history entry offer one manual catch-up
or dismissal with the scheduled date and time zone in the confirmation.
Dismissal clears the pending offer and keeps the event, tasks and future
dates intact. Both actions compare the selected schedule with the stored
revision under the board lock. Recovery controls wait for any active
automatic approval in the app to end.

42 focused tests passed on macOS. Simulated wake times covered cancellation,
historical selection, stale confirmations, duplicate attempts, an unassigned
computer, dismissal across board reloads and the next scheduled occurrence.
The scheduled PTY test used rmuxctl and fixture providers. Offscreen GPUI
rendered the schedule at 1280 × 880 dark and 760 × 820 light and the
history controls at 760 × 820 light. Physical sleep and cross-machine
timing remain unverified.

### Phase 4 follow-up — sharing after sleep and delayed status

On macOS and Linux, pairing, session expiry, device heartbeats, screen
grants, reply tickets, launch offers and push eligibility now use the
same suspend-aware elapsed clock as scheduled runtime limits. Clock
failure prevents a new sharing session and expires existing access on
the next check. Other platforms retain the standard monotonic clock.

The browser checks both wall and monotonic elapsed time since the last
successful status request started. After six seconds, or a backward wall
clock jump before that start, it clears reports, terminal text, unsent
replies and request confirmation. A new poll must reestablish access.
While visible, it checks twice per second and before sending a reply or
launch request. A suspended page cannot act until the browser runs it.

23 focused checks passed on macOS, including the two-host Chrome test.
A simulated 15-minute gap invalidated a pairing invitation and stale
reports. A failed clock reading invalidated pending access. Headless
Chrome held a status response across a simulated forward clock jump,
attempted to send a draft and observed zero submissions. Releasing the
response did not restore the old screen. A backward jump cleared it
without user input. Screenshots used synthetic reports at 390 × 740 dark
and 320 × 740 light. Both listeners were local. Physical sleep, mobile
OS suspension, a real tailnet and Linux runtime remain unverified.

### Phase 2 follow-up — inspecting matched posts

In Team channel, select a member and press Enter to inspect the post
that satisfied their latest wait. The reader shows the sender, every
member whose latest wait matched that post and previews of the previous
and next messages. Matching a sender and sequence does not establish that
the message answers the question. Use the arrow keys to check context,
M for the newest post and Esc to return to the same list position.

The reader tracks the channel and post number. New arrivals cannot move
the selection. When a post leaves the 64-message buffer or the channel
closes, the reader drops the content from view. The selection stores no
message body.

macOS coverage includes a local rmuxctl client and a GPUI fixture with
two waits matching one post, keyboard navigation, long-message scrolling,
buffer rollover and closure. Offscreen dark and narrow light renders use
synthetic messages. Live provider conversations remain unverified.

### Phase 5 follow-up — calendar review across time zones

Schedule creation, upcoming runs and auto-start review show the equivalent
local date when the computer’s offset differs at that instant. They flag
repeated minutes and explain cron rules where either day field can trigger
a run. The stored time zone and approval instants remain unchanged.

38 macOS schedule tests passed, including a real rmuxctl PTY with fixture
providers. Calendar tests cover midnight rollover, changing the viewing
zone, a missing system zone, differing seasonal offsets, repeated minutes
and day-of-month or weekday matching. GPUI checks guard date column width
during schedule creation and auto-start review. Offscreen 720 × 640 dark
and 1180 × 820 light previews used fixed dates with Chicago as the viewing
zone. No system settings were changed. Physical travel and live provider
execution remain unverified.

### Phase 5 follow-up — reviewing missed workflows

Run history shows saved steps below the current catch-up offer. The
recovery card and confirmation identify the first available steps, the
total step count and the local date when different. Opening another run
starts at the top. Returning to Schedules preserves its scroll position.

39 schedule tests passed on macOS. A keyboard fixture simulated two
missed periods, inspected the saved workflow, moved between runs and
returned to the original scroll position. Catch-up created exactly two
queued tasks, with the first waiting on the second, and cleared the
offer. Offscreen dark 740 × 620 and light 1130 × 1020 renders used
sample prompts. This exercise did not involve a real sleep cycle or a
live provider.

### Phase 3 follow-up — report age after suspend

On macOS and Linux, usage and status ages include system suspend. A
missing or reversed clock reading displays **Age unknown**. Stale usage
warnings precede compact metrics. Quiet checks still use awake time.

14 focused macOS tests passed including synthetic hook input through
rmuxctl and a virtual dashboard with quiet alerts enabled. A simulated
15-minute sleep aged both readings without triggering a quiet badge.
Refreshing usage left the status age intact. Offscreen GPUI renders used
synthetic Claude Code metrics at 1190 × 820 dark and 720 × 700 light.
The narrow header now wraps its controls only when they need the space.
Physical sleep, Linux runtime and live provider timing remain unverified.

### Phase 1 follow-up — test evidence across edits

Review compares the commit, staged diff, unstaged diff and non-ignored
untracked paths independently. It reports changes between the start and
exit snapshots separately from changes found on refresh. Untracked file
contents are never inspected by this comparison. Missing path evidence
leaves tracked evidence visible. The snapshots do not detect transient
changes between samples.

19 focused macOS tests passed. Temporary Git repositories covered an
empty commit, ignored output, untracked renames, edits, staging, process
exit, cancellation and privacy cleanup. A virtual keyboard run used
touch to create an untracked file, then refreshed after a tracked edit.
Offscreen 1250 × 850 dark and 780 × 850 light captures show both warnings
beside Exit 0. Non-UTF-8 path records and unavailable enumeration used
synthetic inputs. This filesystem rejected an actual non-UTF-8 filename.

### Phase 1 follow-up — distinguish saved sessions

History supports inline expansion with Space, page navigation and local
timestamps with UTC offsets. Deletion identifies the saved task, folder
and branch when present. A missing or duplicate ID prevents ambiguous
archive updates. If another window removes an earlier result, expanded
details follow the same session. Removing that session collapses details
and selects the nearest remaining match.

13 macOS history, hibernation and resume tests passed. A new process
loaded 15 archived summaries. Two virtual windows searched, paged,
expanded and deleted entries, including stale confirmations. Storage
checks covered the 200-entry limit, invalid timestamps and preservation
of an archive with duplicate IDs. Offscreen GPUI captures used sample
summaries at 1240 × 830 dark and 740 × 850 light. Provider sessions were
fixtures. Live provider recovery remains unverified.

### Phase 4 follow-up — mobile session expiry

A pairing response bounds the lifetime of the in-memory grant before
the first status poll. Approved tabs show time remaining for host access.
Status updates can shorten the local deadline. Sleep, reconnects and
delayed responses cannot grant additional time on the host. A phone
clock jump or slow request can shorten the browser's estimate.

22 focused macOS checks passed. Headless Chrome paired with two local
listeners and verified a pending tab hid its countdown. After revocation
and fresh pairing, the first host advertised a six-second deadline.
A longer synthetic update could not extend it. While offline, the tab
cleared the session, host and device IDs, and reconnect controls. The
other tab continued to submit and withdraw a fixture request. Captures
used 390 × 740 dark and 320 × 740 light viewports. A physical phone,
live Tailscale network and real push delivery remain unverified.

### Phase 3 follow-up — review one-time memory sharing

The launcher shows the selected provider and combined prompt size after
Attach once. Preview prompt (P) uses the same formatter as launch. An
oversized prompt leaves the attachment available for correction. Launch
still verifies the saved revision, repository and sharing permission.

Seven focused macOS tests and the desktop development build passed.
Coverage includes the exact 8,192-byte boundary with UTF-8 text, rejecting
an oversized combination, keyboard scrolling, detaching, and revoking
sharing during launch preparation. Offscreen GPUI captures used sample
data at 1080 × 810 in dark mode and 740 × 750 in light mode. This pass
did not send project notes to a live provider.

### Phase 5 follow-up — Git configuration at scheduled launch

Checked files groups the configuration files that supply settings to Git,
including active includes. Review captures origin order and file fingerprints.
Startup checks the source again and compares the new checkout before
starting a provider. A branch-specific include can therefore stop startup
after worktree creation. The failed setup retains the checkout for review.

40 focused macOS scheduling tests passed. A temporary repository covered a
same-size edit to an included file and a conditional include activated only
by the scheduled branch. The latter left a failed setup and no fixture
provider output. A virtual window exercised two pages and confirmed Enter
could not approve from the file list. Offscreen GPUI renders used sample
paths at 1180 × 800 dark and 740 × 750 light. These checks cover file
sources reported by Git, with no claim about provider plugins, changes
after verification or live provider behavior.

### Phase 2 follow-up — recovery for all task launches

Every task claim now saves Preparing. Manual and team launches hold the
board lock across the final transition and provider startup, so cancellation
saved first prevents the launch. The task board checks for abandoned setup
and unknown outcomes for manual, team and scheduled work. Refresh only
fails abandoned attempts known to be in setup. Check result keeps the
decision with the user. The Scheduled inbox still excludes manual tasks.

59 focused macOS tests passed. A virtual task board covered a cancelled
claim, a lost plain-folder setup, a released launch with no result, review
and requeue by keyboard. The team subprocess covered process lock release
with both prepared and dispatched assignments. Tests also exercised
scheduled crash recovery, a remote request, isolated review handoff and
a manual launch with a local PTY and fixture client. Offscreen GPUI
captures used sample data at 1180 × 800 dark and 740 × 790 light.
These checks do not establish the state of an external provider after
rmux exits or guarantee that a provider process exited with its terminal.

### Phase 2 follow-up — replies to specific channel posts

Team members can use `channel reply POST` and filter a wait with
`--reply-to POST` and an optional sender. The reader previews the original
and opens it with O. Only its sequence number is stored with a reply.
Once the original leaves the shared 64-post buffer, filtered waits report
a gap and the channel rejects new replies to that post.

Two CLI and twelve desktop checks passed on macOS. Real rmuxctl processes
used a local team socket to wait through an unrelated post and receive
the linked answer. Additional fixtures covered wrong senders, different
questions, spoofed attribution, access loss, expiry and keyboard navigation.
Offscreen GPUI renders at 1160 × 840 dark and 740 × 790 light show sample
messages. Live provider use of the commands remains unverified. Replying
cannot wake an idle provider or type into its terminal.

### Phase 3 follow-up — Inbox snooze and keyboard review

A snooze uses the earlier of the awake and suspend-aware deadlines.
If the suspend-aware clock is unavailable, the awake deadline still
applies. The quiet threshold continues to measure awake time only.
S snoozes or restores one request. R queues completed work for review
or returns it to Completed without approving task dependencies.

17 focused macOS checks passed, including simulated sleep, clock loss,
two simultaneous blocked agents, a changed selection before review,
quiet notice deduplication and matching provider progress. Offscreen
GPUI captures used sample reports at 1180 × 800 dark and 740 × 750
light. A narrow detail heading that rendered as an ellipsis now wraps.
The fixture checks heading bounds and matching action heights. Physical
suspend and notification banner delivery were not exercised.

### Phase 5 follow-up — return to Scheduled after review

Esc from the task board returns to the originating Scheduled Inbox.
The return selection tracks the local board, task, attempt and phase.
If the selection no longer matches, the next task requires confirmation
before it opens. Rows show task numbers alongside preview names so
recurring work with identical names is easier to distinguish.

A GPUI keyboard test opened the second task, returned to it, then
approved it through a separate board update while the board was open.
Returning again required confirmation before opening the remaining
failure. Offscreen macOS renders used sample tasks at 1180 × 800 dark
and 740 × 850 light. The desktop render exposed truncated task names
that a row width assertion alone missed. The fixture used local board
updates and simulated alerts. Native alert delivery remains unverified.

### Phase 5 follow-up — task visibility and automatic continuation

The task board identifies review results holding up an approved launch.
Scheduled approval prompts warn about automatic continuation even when
this process cannot match the task to an active approval. Opening a task
and changing layout reveal the selected row after the list has new bounds.

The GPUI regression test reproduced a fifth row extending past the
viewport on entry. It now checks full visibility on entry, at 740 pixels
and again at 1180 pixels. The scheduled workflow fixture opened the
active step by keyboard, backed out of approval, confirmed on the second
attempt and verified that the next step waited for terminal exit before
starting with its reviewed model. Offscreen light and dark renders
covered the warning and Scheduled Inbox navigation. The test used local
terminals, a simulated clock and a fixture provider.

### Phase 4 follow-up — mobile controls after a short sleep

Terminal text, replies and device requests use the earlier of browser
elapsed time and wall time to check expiry. Their countdowns use minutes
and seconds. A reply expiring clears the draft and leaves a still-valid
terminal visible. A delayed frame cannot reopen an expired view.

18 remote tests passed on macOS. Headless Chrome advanced only the wall
clock by 1.5 seconds with one second left and a fresh host status. The
browser sent no late reply or launch request. A delayed terminal response
arrived after local expiry and the text stayed hidden. Renders covered
390 × 740 dark and 320 × 740 light. Both listeners ran on loopback.
Physical sleep, a live tailnet, push delivery and remote provider launches
remain outside this fixture.

### Phase 1 follow-up — recovery checks during command preparation

Hibernate checks that the current user can execute rmuxctl and the
provider before stopping a terminal. Both Hibernate and Resume recheck
the saved record and checkout after command lookup. A settings change
that withdraws recovery permission invalidates a pending History
confirmation, even if the user turns recovery back on. Resume checks
permission again before starting the provider.

The macOS fixture retained the original process after disabling the
helper or revoking recovery during confirmation. Switching the session
file during command preparation and toggling privacy during a queued
resume both left the workspace count unchanged. Restoring the file and
confirming again opened the recorded session ID without sending the
original prompt. Offscreen GPUI captures at 740 × 850 light and 1180 ×
800 dark used temporary files and local terminals. These checks do not
prove that a live provider can restore a particular conversation.

### History and task lock lifetime

Concurrent checks encountered intermittent busy locks on fresh temporary
boards and archives. Duplicating the open file descriptor reproduced a
lock that outlived the last rmux owner. History writes and recovery leases
now explicitly unlock at the end of ownership. The Unix regression test
keeps a duplicate descriptor alive through reacquisition, verifies that a
background owner still excludes competitors and checks that closing the
duplicate cannot release the new owner's lock.

### Phase 2 follow-up — workflow review and concurrent edits

Template review and automatic workflow planning share prerequisite order.
The board keeps assigned IDs stable and selects the first ready task after
queueing. Review supports keyboard scrolling and refresh. Refresh keeps a
brief only for an exact workflow match and never confirms the new queue.

A GPUI test changed the next task ID during confirmation, checked that
no partial batch appeared, refreshed, reviewed the new IDs and queued
both tasks with the original brief and remapped dependency. Replacing
the template under the same name cleared a second brief. Page Up, Page
Down, Home, End and Tab were exercised at 740 × 480. Offscreen renders
at 1180 × 900 dark and 740 × 850 light used synthetic checkout tasks.
The queue test used local files and started no provider.

### Phase 5 follow-up — resume after a clock change

A paused schedule previews the next eligible run in the saved zone and
shows the local equivalent when the offset differs. Resume confirms that
date and checks it again under the board lock. A missed confirmation
window leaves the schedule paused. The saved next occurrence sets a lower
bound even after a clock rollback, so resuming cannot replay minutes
skipped during an earlier wake. Expired one-time runs explain how to
schedule a new date.

A board fixture simulated an hour of missed runs, persisted a pause,
reloaded the board, rolled the clock back and checked that only one
workflow entered the queue at the saved boundary. Additional checks
covered stale confirmations and one-time expiry. Offscreen GPUI renders
used a New York schedule with Chicago local time at 1200 × 820 dark and
740 × 850 light. These checks used synthetic dates and a test profile.
Physical sleep and host clock changes remain unverified.

All 47 focused schedule and summary tests and a macOS desktop development
build passed. The keyboard test also checked the date and zone in the
Resume prompt.

### Phase 5 follow-up — retrying one workflow step

Run history selects the first failure on entry, counts completed, failed
and blocked steps, and offers **Q** to requeue just the selected failed or
cancelled task. It uses the board's host, revision and terminal lock checks.
Refresh and requeue preserve the selected occurrence and step when present.
Compact rows leave room for recovery actions above the prompt on narrow
windows.

A keyboard fixture created three dependent tasks in a temporary Git
repository and simulated provider results. An open run lock prevented
requeue. After its release the middle step returned to Ready with a new
branch proposal. The previous checkout stayed linked until launch, the
approved first step remained unchanged and the last step could only start
after approval of attempt two. Offscreen GPUI captures used a 1230 × 815
dark window and a 740 × 850 light window. No live provider participated.

All 58 focused schedule, task, team and workflow tests passed, along with
the macOS desktop development build.

### Phase 5 follow-up — test a saved schedule

**T** rehearses manual queueing on the assigned host, including after a
hypothetical resume. It uses the normal queue operation on an in-memory
board and checks the stored schedule and proposed tasks again after
inspecting the steps. The report lists prerequisites first and identifies
provider setup errors, missing folders and conflicting Git destinations.
Leaving the view discards the result. No approval is needed or granted.

The keyboard fixture used a temporary Git repository, reversed dependency
order, a branch collision and a retest. It compared board bytes and the
worktree list before and after testing. Additional checks covered a missing
folder, simulated provider failure, cancellation, a schedule advancing
during inspection and a previous run still open. Offscreen GPUI captures
at 1190 × 825 dark and 740 × 850 light used simulated provider availability.
The test covers manual launch preparation. Live authentication, actual
provider responses and automatic launch policy are outside its scope.

All 63 focused tests and the macOS desktop development build passed.

### Phase 4 follow-up — mobile attention filter

The phone dashboard filters blocked, quiet and failed agents using the
same categories as desktop push alerts. The filter stays selected when
the last issue clears, across tab switches and when reconnecting under
the same grant. A disconnect clears the counts and all cards. A fresh
session starts with All. Unchanged cards stay in place as reports arrive.

All 18 remote tests and the macOS desktop development build passed.
Headless Chrome paired with two loopback listeners. Six synthetic reports
covered all states, clearing the last issue, preserving keyboard focus
and an unchanged card, offline scrubbing, reconnecting with new alerts
and removing stale rows. Screenshots covered 320 × 740 light and 390 ×
740 dark. These were simulated mobile viewports on one computer. Physical
phones, separate machines, a real tailnet and live push remain unverified.

### Phase 1 follow-up — Activity reading position and privacy

Activity follows the selected report until the reader scrolls away.
Incoming reports and layout changes then anchor the first visible report
by ID while it remains available. A partially visible row can align to the
top. Home returns to the newest report.

Privacy mode drops program-supplied labels from retained feed events.
Cards, Inbox, the agent picker, the dashboard sidebar and macOS menu use
numbered locations. Live terminal contents and other workspace views remain
visible when opened.

Forty focused tests and the macOS development build passed. GPUI fixtures
covered bursts, resizing, switching privacy while reading, a picker already
open and the menu snapshot. Offscreen dark (1260 × 780) and light (740 ×
850) renders used synthetic reports. The native menu popover and physical
trackpad were not exercised.

### Phase 1 follow-up — Review preview warnings

Review counts clipped lines and lines with escaped controls across the
entire patch. J jumps to the first affected diff line across pages.
Embedded control characters and directional formatting marks are displayed
as Unicode codes. Affected files have no Stage or Unstage action.

All 22 focused Git, Review and handoff tests and the macOS development
build passed. Temporary repositories covered a pending index change after
a new edit, ordinary tabs, both sides of the 2,048-character limit and
the absence of an index prompt for a staged fixture. Offscreen GPUI
renders at 1280 × 880 dark and 740 × 850 light showed the jump to line
159 of 192. The fixture's staged bytes were unchanged. This check covers
specific controls and clipping, not all visually similar Unicode text.

### Phase 5 follow-up — recovery after releasing a host

When an assignment ends, Tasks can reconcile interrupted setup once its
run lock is free. A potentially dispatched attempt stays open for manual
verification. Tasks, Run history and the Scheduled Inbox explain why the
old step cannot restart. A foreign or unavailable machine ID alone does
not permit recovery of an active assignment.

67 focused tests and the macOS development build passed. Two subprocess
tests released a pinned schedule while a worker held the run lock, killed
that worker during setup or after dispatch, then checked the persisted
board from a fresh process. The fixture provider recorded zero and one
starts respectively. Temporary boards also covered deletion, stale retry
requests and simulated foreign and unavailable system IDs. Offscreen
1220 × 830 dark and 740 × 850 light renders showed the setup failure.
This was one Mac with local locks and a stand-in provider. Shared storage
across separate computers and live providers remain unverified.

### Phase 4 follow-up — bind device replies to a fresh screen

A reply invitation clears the prior viewport. Status identifies the
question, while only a subsequent matching screen response carries the
submission ticket. A desktop pause or changed viewport invalidates pending
review even if the same text returns. The mobile editor repeats the host
and numbered pane and clears its ticket when hidden. Desktop approval and
terminal input checks still apply. Receiving a frame cannot prove someone
read it.

21 focused remote and device tests passed. The two-listener browser test
passed after correcting an asynchronous assertion, followed by the desktop
development build. Checks included status-only attempts, wrong devices,
old questions, changed and restored screens, withdrawal, reconnect and
exact bracketed paste without Enter in a test PTY. Headless Chrome used
synthetic reports at 390 × 740 dark and 320 × 740 light on one Mac.
Physical devices, live providers and a real tailnet remain unverified.

### Phase 2 follow-up — finding unanswered posts

Channel reads and wait results list outstanding reply requests the caller
can answer, even when the cursor already includes the question. Entries
contain only task and post numbers. Enter opens the original post during
a specific wait, after timeout or when the requested member is unavailable.
A matched wait still opens the matching message.

22 focused channel, task and team tests and the macOS development build
passed. Local rmuxctl processes checked discovery after a cursor, an
unrelated update and a matching reply. Socket tests covered directed and
open requests, member removal, timeout and loss of access. GPUI checked
keyboard and mouse navigation. Offscreen renders used sample messages at
1170 × 830 dark and 740 × 850 light. Live provider behavior remains
unverified. Agents must read the channel or already be waiting for a post.

### Phases 1 and 3 · Installed CLI compatibility

Codex CLI 0.179.0 reported each turn through both native OSC 7501 and
rmux hooks. Matching idle, working and completed reports now count once
in the dashboard, details and hibernation check. A second report with
different state, progress, message or title remains separate. Questions
and permission requests keep the original input checks.

On macOS, build the local client and run the opt-in compatibility test
with installed CLIs. Append `claude` or `codex` to check just one.

```sh
mise exec -- cargo build --locked -p rmux-cli
mise exec -- python scripts/test-offline-providers.py
```

The test uses temporary profiles and PTYs, a local response server and
macOS sandbox-exec. It accepts only rmux's generated hooks in the fresh
Codex profile. Claude Code 2.1.263 and Codex CLI 0.179.0 with
`--no-daemon` both reported idle, working and done, 120 input tokens and
8 output tokens. After terminating the first process group, each CLI
resumed the same session ID and included the prior answer in a follow-up
request. This checks installed client behavior with synthetic responses.
Account authentication, billing, background daemon behavior and live
model responses remain unverified.

Eight terminal tests and eight desktop tests passed, including a PTY
replay that showed one Codex card with the expected usage. The macOS
desktop and CLI development build passed.
Offscreen GPUI used a background test terminal on the dashboard and in
the wide agent view at 1190 × 820 dark. The narrow 760 × 780 light view
showed the Summary tab after pressing Shift-Command-J. The replay used
sample output and usage values from the offline test.

### Literal prompts and provider isolation

Manual tasks, team members, device-approved tasks and scheduled launches
separate the prompt from provider options with `--`. Resume replaces that
separator with the provider's explicit resume argument after validating
the session ID. Hook selection ignores command names after the separator.

The macOS offline test verified that Claude Code 2.1.263 received
`resume` and Codex CLI 0.179.0 received `review` as the final user message.
Both sent the earlier assistant answer before the next user message.
The development build, 12 CLI tests, 11 dashboard and recovery tests,
the scheduled launcher PTY and both provider integration scripts passed.

A separate Codex server in a temporary profile accepted an authenticated
loopback connection and completed a synthetic request. It emitted native
terminal status but no rmux hook events, usage or recovery identity.
This server did not inherit the launching terminal's environment. The
macOS sandbox blocked automatic daemon management at the process check,
so default daemon behavior is still unverified.

### Agent View across turns

Focusing a completed result in Agent View keeps its report available.
The inspector follows the same terminal and reporting program across
turns. Elapsed time, activity and checkout data still track each turn.
An unrelated replacement program returns the user to the dashboard.
Dashboard and inspector badges use the same colors. A usage-enabled Codex
launch reporting only native status now shows missing-data guidance and
withholds previous measurements.

Four terminal focus tests and 13 desktop tests passed along with the
macOS development build. A local PTY replay covered a completed native
report, late hook, follow-up turn and a replacement program. Offscreen
GPUI captures showed the guidance at 1190 × 820 dark and 720 × 650 light
and the follow-up at 1190 × 820 light. These checks use synthetic reports.

### Phase 5 · Recheck launch times at provider startup

The desktop passes the reviewed start and exclusive cutoff to rmuxctl
using the private v2 scheduled launch command. The launcher checks its
wall clock after file verification and hook preparation. This covers a
pause between desktop setup and CLI startup. The first step has the
scheduled minute. Follow-up steps keep the original workflow cutoff.
The approval screen shows both dates and their local equivalents when
offsets differ. Expiry prevents starting a provider. It does not stop a
running terminal, which has its own runtime limit.

The macOS development build, three scheduled CLI tests and 48 desktop
schedule tests passed. A real rmuxctl PTY with temporary Codex and Claude
scripts rejected expired times without invoking the scripts. It launched
during a valid window and rejected a replaced executable. The non-PTY
tests also rejected future, reversed, empty and excessively long windows.
After updating the date layout, four focused tests passed, including
keyboard navigation and date alignment at 720 × 640. Offscreen workflow
renders used synthetic tasks at 1160 × 880 dark and 770 × 870 light.
Sleep was simulated with timestamps. Physical suspend during startup and
live provider charges were not tested.

### Phase 4 · Device request recovery

Each pairing numbers launch and resume offers independently. The desktop
shows the same number in Devices and during approval. After a new offer
arrives, the phone can recover the last submitted outcome from the same
grant. The receipt retains only action, number and outcome in memory.
Unused offers cannot displace it. The random single-use ticket still
authorizes submission and withdrawal. Desktop approval remains mandatory.

Four focused macOS checks and the development build passed. Headless
Chrome used two local listeners and synthetic tasks. The test discarded
successful submission and withdrawal responses, recovered the pending
state, then showed the prior cancellation alongside a fresh offer for
the same task. It checked the exact POST sequence and clearing on loss
of contact. Inspected 390 × 740 dark and 320 × 740 light captures.
Rust tests covered peer separation, expiry, revocation, simulated outcomes,
background launch and resume after hibernation. Physical phones, a live
tailnet and paid provider sessions remain unverified in this check.

### Phase 1 · Test evidence for large checkouts

On Unix, Review reads each tracked Git diff in chunks for test verification.
The staged and unstaged streams each have a 64 MiB limit and a 15 second
deadline. The preview stays capped at 4 MiB. Select a smaller file and
press **T** to check the whole worktree. The result card separates the
command, exit status and any changes detected during or after the run.

26 focused Git, Review and handoff checks and the macOS development build
passed. A temporary checkout exceeded the combined preview limit. A local
command appended to the large file while another file was selected. Review
detected the edit and a subsequent index change. Separate checks exercised
an exact byte limit, one byte over and a failed Git command with output.
Offscreen GPUI renders at 1160 × 900 dark and 760 × 850 light used a
temporary repository and local shell check. Native accessibility remains
unverified.

### Phase 1 · Review output by keyboard

The Tests panel shows the final six lines. Tab expands the retained output and
Esc restores the command draft. Page Up and Page Down scroll the Tests
page or the expanded reader. Home and End navigate the reader without
changing command editing shortcuts. The result card flags truncation
separately so the warning is visible even in a short preview.

26 focused Git, Review and handoff checks and the macOS development build
passed. A 760 × 540 virtual window checked field focus, paging, both ends
of 160 lines, Enter without a run prompt and draft restoration. Offscreen
GPUI captures used 51 lines from a local fixture at 1180 × 900 dark and
760 × 820 light. The first narrow render exposed a missing gap before
the line count. Rechecked the corrected spacing and the last output line
above the shortcut guide. Native keyboard and accessibility checks remain
open.

### Phase 5 · Duplicate schedules

Scheduling the same saved snapshot with equivalent timing offers to open
the existing schedule. Enter opens it and Esc returns to the timing editor.
Saving checks the board again under its lock. One-time dates compare the
instant. Recurring rules compare the zone, hours, minutes and calendar
matches across every possible weekday and month length. An edited prompt
or a distinct task ID still identifies separate work. Existing schedules,
approvals and history stay intact.

51 desktop scheduler tests and the macOS development build passed. Tests
covered equivalent cron syntax, leap days, Sunday aliases, day-field
semantics, different zones, a stale save after another writer, paused
schedules, changed prerequisites and keyboard navigation. The launcher
test used rmuxctl with local provider fixtures. Inspected offscreen GPUI
renders at 1160 × 760 dark and 720 × 640 light. These checks used temporary
boards on one computer. Live multi-machine coordination remains unverified.

### Phase 5 · Pending approval after another instance releases the host

The approving window checks the saved schedule before opening an auto-start
review and watches for board changes while waiting for the launch minute.
A changed assignment, missing schedule or unreadable board ends approval
and frees the slot for another review. Stale controls give way to the
reason and a refresh shortcut. On Unix the watcher also checks file identity
to catch an atomic replacement with unchanged size and modification time.
The final claim and startup checks still run under the board lock.

54 scheduler tests and the macOS development build passed. A second process
released the assignment on a temporary board. The first process retained
approval through an unrelated edit, retired it on the next simulated
15-second check, rejected stale controls and reloaded the released state
with R. No worktree or task was created. Additional tests covered deletion,
invalid board data and same-size replacement. Offscreen GPUI renders covered
1160 × 760 dark and 720 × 640 light. This exercised two processes on one
Mac. Shared storage on two physical machines remains unverified.

### Phase 2 · Follow direct replies in busy channels

Inspecting a post groups retained direct replies newest first, separate
from nearby traffic. R opens the latest direct reply. O returns to its
original while retained. Expiry removes the original text without hiding
answers still in the 64-post buffer. The reader uses the current snapshot
and keeps no additional message history. Filtered waits still report a gap
when the original expires.

16 focused tests passed across the desktop and CLI, including the separate
rmuxctl socket round trip. The macOS development build passed. A GPUI
fixture covered interleaved replies, a departed author, keyboard and mouse
navigation, and expiry of both the original and an older answer. Offscreen
renders covered 1160 × 800 dark and 740 × 850 light. No live provider
session was involved.

### Phase 3 · Recover project memory drafts after conflicting saves

A conflicting save keeps the draft visible and shows the saved note from
the same locked read, or reports its deletion. K acknowledges that version
without writing or attaching anything. S checks the revision again. R asks
for confirmation before reloading from disk. Error formatting omits note
contents.

Eleven memory and usage tests and the macOS development build passed.
The GPUI test wrote competing revisions to a temporary profile, scrolled
the comparison, checked repeat edits and deletion, recreated the note,
then canceled and confirmed reload. Offscreen renders covered 1160 × 800
dark and 740 × 850 light. The fixture simulated a second editor by writing
through the storage API in the same process.

### Phase 3 · Project memory across windows

A two-second background check watches the local file while the editor or
an attachment is open. Changes to the reviewed note clear its preview and
attachment. M reopens memory and X returns without attaching. Drafts stay
open for comparison. The file stamp is only a refresh hint. Save and
launch still check the reviewed revision under lock.

Seven focused tests and the macOS development build passed. Two GPUI
windows shared one temporary profile. Deleting a note through one editor
cleared the other preview on the next simulated tick. The task survived,
unrelated edits preserved the attachment, and competing drafts required
review. Tests also covered same-size file replacement and peer release of
a schedule using the shared file stamp. Offscreen renders covered 1160 × 800
dark and 740 × 850 light. These were virtual windows in one process.

### Phase 3 · Project memory across processes and launch retries

After launch preparation consumes a one-time attachment, a failure now
requires a choice before retry. M reopens memory. X returns to the task
without a note. The notice distinguishes changed and deleted revisions.

Nine focused memory, device launch and review handoff tests passed with
the macOS development build. A separate test process deleted the note
during preview and again between prompt assembly and final authorization.
The first deletion cleared the preview on the next simulated tick. The
second prevented a marker command from starting. Enter and a direct retry
were blocked and X preserved the task. A peer deletion during the exclusive
launch lease returned busy. Offscreen GPUI renders covered 1160 × 800 dark
and 740 × 850 light. This used a temporary profile and local test processes,
without live provider calls.

### Phase 5 · Identify overlapping tasks in run history

New overlap events record the first blocking task ID and phase under the
board lock. History separates the reason at queue time from the last
refreshed state. Enter opens the prior task. Its terminal, checkout and
changes are available when applicable. The skipped run has no steps to
retry. Legacy Overlap events remain readable. Older development builds
cannot decode the new BlockedBy outcome on a shared board.

55 scheduler tests and the macOS development build passed. Coverage
included a failed task holding its lease, queued and running tasks, review,
missing and invalid task references, history size reservation, and keyboard
navigation to a temporary Git checkout and back. Offscreen GPUI renders
covered 1160 × 800 dark and 740 × 850 light. The PTY test used rmuxctl
with fixture providers. Live provider and multi-machine validation remain open.

### Phase 5 · Recover a schedule after the board fills

A run skipped for capacity now offers one manual catch-up, including
one-time schedules. A newer missed or full occurrence replaces the
offer. Overlaps stay skipped. Schedules and Run history show current
task slots against the saved step count. B opens Tasks for review.
Removing a task requires confirmation. The final queue operation checks
space, overlap, assignment and revision under the board lock.

57 scheduler tests and the macOS development build passed. A two-step
fixture began with one free slot. A competing edit during confirmation
left the entire workflow unqueued. After refresh one manual catch-up
preserved dependencies and a duplicate was rejected. A separate one-time
test filled the 4 MiB storage budget with templates, verified that making
space alone queued nothing and recovered both steps. GPUI rendered
1160 × 800 dark and 740 × 850 light offscreen. The rmuxctl PTY test
used fixture providers. No live provider or second physical host was used.

### Phases 1 and 2 · Rejected requests and task recovery

The installed Codex CLI reported an immediate HTTP 400 through native OSC
7501, followed by delayed idle and working hooks. The task board required
one identified result and could leave this attempt dispatched. A bare native
Codex error and its bare idle, working or error hook now appear as one
launcher error in either order. Approval requests, other jobs and distinct
progress remain separate. Raw reports still govern input and close checks.

When a local terminal holds a failed, cancelled or completed attempt, Tasks
shows J to inspect it and withholds requeue and deletion. The board lock
and attempt lease still enforce availability across processes.

Nine terminal and 37 desktop tests passed along with the macOS development
build. The GPUI test replayed the observed sequence through a PTY, verified
the saved failure, checked blocked edits, jumped to the terminal and
requeued after shutdown. Offscreen renders covered 1020 × 720 dark and
720 × 760 light. Separately, scripts/test-offline-providers.py verified a
successful turn, resume with context and a rejected request using installed
Claude Code and Codex clients in disposable profiles against a local server.
This does not test live account policy or network failures.

### Phase 4 · SSH pairing during a disconnect

The waiting tab now gets the host ID and remaining invitation time from
each pending status response. It charges the request time to the countdown
and keeps the earlier deadline across reconnects. It hides the code when
offline, hidden or out of time. Only confirmed approval displays the device
ID and agent list. The desktop hides Review access and its A shortcut
after ten seconds without a check-in. N still rejects the request. Approval
continues to check the code, host, deadline and device presence.

23 focused checks passed, including a two-listener headless Chrome test
with a disposable profile. The 390 × 740 dark and 320 × 740 light tabs
covered a reconnect without extra time and local countdown expiry before
approval arrived. A separate host test paired 95 seconds into an invitation,
reconnected with 15 seconds left and rejected approval at expiry. Four
desktop checks passed after the keyboard guide and timer polish. These
fixtures used one computer and loopback. Physical phone, cross-machine SSH forwarding
and separate-machine behavior remain unverified.

The macOS development build passed. Offscreen GPUI renders covered the
870 × 790 offline view and the 1150 × 760 connected request. The desktop
and mobile screenshots use separate invitations.

### Phase 4 · Mobile supervision through OpenSSH

On macOS, run the two-host test through disposable local OpenSSH forwards.
It uses the installed ssh, sshd and ssh-keygen, temporary keys and a private
known-hosts file. No system SSH configuration changes are needed.

```sh
RMUX_TEST_DEVICE_SSH=1 \
RMUX_TEST_CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
  mise exec -- cargo test --locked -p rmux-desktop --features ui-tests,gpui/runtime_shaders \
  agent_remote_two_host_browser -- --ignored --nocapture
```

The browser and hosts run on the same Mac, so Chrome maps each connection
to a separate local forward while retaining the original Host and Origin.
The test checks Chrome's response ports and requires a mismatched Host to
fail. The fixture server listens on loopback, permits only the two rmux
destinations and disables shell sessions. Closing the first forward while
terminal text is visible tests outage detection without a browser offline
event. Restoring the forward and reconnecting must recover the same host
and device without restoring the expired terminal view.

All 23 focused remote and device checks passed with SSH enabled, followed
by the macOS development build. Chrome observed 43 responses through one
forward and 29 through the other. The unprivileged sshd logged a macOS
audit session warning. Authentication, forwarding, interruption and
recovery succeeded. The 390 × 740 dark view shows the SSH port to restore.
The 320 × 740 light Tailscale recovery screen used a simulated HTTPS
environment. Physical phones, a live tailnet and separate machines still
need validation.

### Phase 3 · Link GitHub checks to a commit

The GitHub snapshot compares the selected checkout’s HEAD with the
default branch and each pull request head. The comparison uses full
commit IDs locally. Refresh tracks changes by pull request number across
reordering. The query uses the [GitHub pull request fields](https://docs.github.com/en/graphql/reference/pulls)
`headRefOid` and `statusCheckRollup`. A changed head can have missing
checks. Duplicate item numbers or malformed commit IDs invalidate the
snapshot. The local commit is never included in the query.

Seven focused tests and the macOS development build passed. Tests used
temporary Git repositories, command stand-ins and synthetic GitHub data.
They covered a changed commit with the same displayed prefix, reordered
pull requests, missing checks, malformed IDs, duplicate numbers, denied
access, changed origins and checkout replacement. Offscreen GPUI renders
covered 1150 × 830 dark and 720 × 740 light. Authenticated GitHub requests
and browser navigation outside the test environment remain unverified.

### Phase 5 · Retry and host release across processes

Tasks and Run history check for locks held by another process when the
board loads or refreshes. The observation stays in memory. The underlying
mutation still checks the lock if ownership changes after refresh.

On one Mac, a second process reported a workflow step as failed while
holding its lock. Requeue stayed unavailable and a direct retry failed.
After the process exited, **R** restored **Q** and only that step returned
to the queue. A separate test released the designated host after checkout
creation. The checkout survived, the fixture provider never started and
the retired assignment could not retry the step.

All 69 scheduling and task tests passed. Seven focused checks and the
macOS development build passed after the spacing and wording edits.
Offscreen GPUI renders covered the locked state at 1160 × 810 in dark
mode and both states at 740 × 860 in light mode. Separate physical hosts
and live provider sessions remain unverified for these races.

### Phase 4 · Find blocked agents after a disconnect

When a terminal or request is above the agent list, an amber count beside
Agents jumps to the Needs attention filter. New reports update the count
without moving focus. Clearing the last issue removes the shortcut and
keeps the filter selected. Losing status clears the count.

The two-host browser check changes a synthetic Codex report from Working
to Blocked during a network outage. After reconnect, the jump focuses
the filter while terminal text and the reply editor stay closed. On the
second host the jump keeps an unsubmitted launch confirmation intact.
The browser checks that the selected card fits in view and that a previous
request receipt takes up space only when present.

All 22 focused device and remote checks passed. The separate browser
test passed over two local OpenSSH forwards on one Mac, followed by the
macOS development build. Headless Chrome captured 390 × 740 dark and
320 × 740 light views. Physical phones, assistive technology, a live
tailnet and separate computers remain unverified for this change.

### Phase 4 · Interrupted Tailscale invitations

A QR claim consumes the invitation once. Only the first status request
with the returned device key transfers that connection to Paired devices.
Until then the original deadline applies and the desktop offers **P** to
replace the code or **N** to cancel. A lost response leaves no long-lived
device. Confirmed devices retain their original host deadline.

All 25 focused remote and device checks passed with the macOS development
build. Tests covered a lost response one millisecond before expiry, a
replacement during connection, a delayed first request, cancellation and
a second device timing out while another stays connected. The browser
checked a wrong port, an interrupted claim, a rejected invitation, clearing
an unsubmitted link when leaving the tab and connecting with a new link.
Offscreen GPUI renders covered 1100 × 780 dark and 720 × 770 light, with
a 320 × 740 light recovery form in Chrome. The SSH paths used two real
loopback forwards. Tailscale Serve and browser HTTPS responses were
simulated separately. Physical phone and live tailnet checks remain open.

### Phase 2 · Circular waits in team channels

A new directed wait that closes a chain of unresolved directed waits
returns the task IDs in order and the caller's current reply requests.
Earlier waits stay active. A retained answer takes precedence, and a
wait without a named sender can still accept a post from another member.
The channel links to the incoming question until it leaves the buffer.
The reader shows **R** only while a direct reply is available.

18 focused CLI, channel and team tests and the macOS development build
passed. Two rmuxctl processes exercised the circular wait and subsequent
reply over a local socket. A three-member socket test covered a longer
cycle, invalid cursor, retained answer, open wait and subsequent replies.
GPUI exercised Enter on the affected task and checked the reply shortcut
before and after an answer. Offscreen renders covered 1120 × 800 dark
and 740 × 850 light. These tests did not exercise live model decisions
about whether to read or answer a request.

### Phase 2 · Channel contact and installed providers

Team channel counts the current members whose grant has made a valid
read, post, reply or wait. A grant can be used by a child process.
The count proves contact only. It cannot prove message comprehension
or ongoing connectivity. Revocation and closure clear the corresponding
contact records. The CLI now distinguishes failure to connect from an
unconfirmed delivery after connecting.

Run the optional macOS test with installed CLIs and disposable profiles.

```sh
mise exec -- cargo build --locked -p rmux-cli
mise exec -- cargo test --locked -p rmux-desktop --features ui-tests,gpui/runtime_shaders \
  offline_team_provider_roundtrip -- --ignored --nocapture
```

Claude Code 2.1.263 ran in a PTY with local model responses requesting
two fixed Bash commands. It read the waiting task's question and replied
through the room socket. A separate rmuxctl process matched the sender,
post and text. Codex CLI 0.179.0 could not nest its command sandbox inside
the offline PTY sandbox on this Mac. The separate codex sandbox command
denied the default connection and passed both operations with only the
fixture socket explicitly allowed. This does not establish that the
interactive Codex provider can use the channel under its normal policy.
No production provider permission changes were made.

20 focused tests and the macOS development build passed. The original
offline tests for session capture, usage, resume and failure reporting
also passed for both providers. Offscreen GPUI renders covered 1120 × 800
dark and 740 × 850 light. Live model behavior remains unverified.

### Phase 2 · Codex channel tools during team launches

The opted-in team launcher supplies a local rmux_team stdio server for
Codex through one CLI configuration override. The launch passes the names
of the socket and grant variables to the server. The grant value stays out
of the override. The four tools use the CLI's channel validation and the
same room, membership, retention and revocation checks. The server has
no terminal or general automation tools. Active waits support cancellation
and concurrent channel operations as described below.

The offline_team_provider_roundtrip check above now exercises interactive
Codex CLI 0.179.0 as well as Claude Code 2.1.263. The default Codex shell
sandbox denied the direct socket read. In a disposable read-only Codex
session, the local model fixture then asked for team_read and team_reply.
The PTY test accepted each expected prompt for one call. A separate
rmuxctl process matched the attributed reply. The launcher does not answer
permission prompts. No saved configuration or shell permissions changed.

22 focused CLI, channel and team tests passed. Checks included unsupported
methods, invalid text and filters, matching a directed wait, revocation
during a wait, and denied reads and posts after revocation. Real CLIs
used local model responses on macOS. Live model choices, managed policy
environments and other CLI versions remain unverified.

After the review layout change, the two-provider test and team launch
test passed again, followed by the macOS development build. Offscreen
GPUI renders covered 1150 × 900 dark and 740 × 850 light with **I**
to preview the exact provider and shared instructions.

### Phase 2 · Cancel a Codex channel wait

The stdio bridge now reads additional requests while one wait is active.
A matching cancellation or input EOF releases that wait. The channel checks
the caller's grant and a private per-wait key. A retired reader cannot
overwrite a replacement wait, and the dashboard distinguishes Cancelled
from Disconnected. No cancellation key appears in the dashboard or tool
arguments.

23 focused checks and the macOS development build passed. A separate
rmuxctl process exercised concurrent reads and replies, duplicate waits,
wrong IDs, another member attempting cancellation, immediate replacement,
late cancellation, a matched reply and EOF. That check passed 50 additional
runs. The installed provider tests covered normal reads and replies with
local model responses. Cancellation was driven directly over stdio.
Offscreen GPUI renders showed a cancelled wait beside two other tasks at
1120 × 800 dark and 740 × 850 light.

The offline provider check now sends **Esc** to Codex CLI 0.179.0 after
rmux registers a directed team_wait. The test waits for both Cancelled in
the channel and idle in the terminal before sending a follow-up prompt.
Codex starts a second wait in the same session. Task 1 replies only after
that wait registers. The test checks that Codex returns the matching task,
post number and text to the local model fixture and finishes the turn.
Offscreen GPUI captures at 1040 × 730 showed Waiting, Cancelled and Matched
during this sequence. Live model decisions and interruption in other CLI
versions remain unverified.

### Phase 5 · Review an older catch-up offer

Run history reserves one of its 24 entries for an unresolved missed or
board-full occurrence. **M** opens that entry and its saved steps directly.
Old boards that already discarded the entry cannot recover its reason.
When open work prevents a catch-up, **B** opens a blocking task. The
card prefers a ready prerequisite over a queued dependent. Run history
still reports the first blocker observed at the time of each skip.

The persistence check saved and reloaded both kinds of offer after 30
later events, then verified dismissal releases the reserved slot. The
GPUI check advanced a two-step workflow through 26 later dates, opened
the ready prerequisite, jumped from the newest entry to the retained
one and dismissed without changing tasks or history. Offscreen renders
covered Schedules and Run history at 1150 × 880 dark and 740 × 860 light.
All 60 focused scheduling tests passed on macOS, including the rmuxctl
PTY fixture. The development build passed. These checks used local test
boards and simulated dates.

### Phase 5 · Schedule controls and model corrections

The shared Agents primary style inherits button padding. GPUI checks at
740 and 1150 points verify matching top and bottom edges, keycap alignment,
right padding and the 8-point gap between New schedule and Refresh. The
task and team checks compare adjacent primary and secondary actions.

Single-run and workflow approval now focus the first invalid model ID and
show the reason beside the field. Tests checked that no confirmation opens
on invalid input, the error scrolls into view and correction permits normal
approval. The workflow test uses reversed dependency order. Validation
checks syntax only. Account access and model availability depend on the
provider.

63 focused tests and the macOS development build passed. Offscreen GPUI
renders covered the toolbar at 1150 × 880 dark and 740 × 860 light and
the invalid workflow field at 720 × 640 in both themes.

### Phase 4 · Withdraw a pending reply with the terminal hidden

While sharing remains active, the paired device can inspect reply status
and withdraw its pending draft without requesting another terminal frame.
The host checks the device, live screen grant and question together under
the same lock as desktop approval. Status alone cannot submit text.
Existing clients can still cancel using the original frame ticket.

All 20 remote tests and the macOS development build passed. The two-host
Chrome fixture used two disposable OpenSSH forwards on one Mac. It lost
the responses after sending and withdrawing a draft, then recovered the
desktop decision from status. The browser recorded one submission, one
withdrawal and no extra frame reads. A new question on the same view
kept the editor closed until a fresh frame arrived. The host tests also
rejected a different device, a mismatched view, replay and withdrawal
after approval. Screenshots covered 390 × 740 dark and 320 × 740 light.
Physical phones, separate computers and a live tailnet remain unverified.
