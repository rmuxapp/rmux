# rmux user guide

rmux keeps project workspaces, terminal tabs, and split panes together in one
native desktop app. Start with the everyday workflows below; detailed settings
and scripting instructions have their own pages.

> **Preview status:** Features and platform support are still evolving. Saving a
> session restores its layout with fresh shells—it does not preserve running
> processes. See [current progress](progress.md) for acceptance status.

## In this guide

- [Try the browser demo](#try-the-browser-demo)
- [Install and open rmux](#install-and-open-rmux)
- [Your first workspace](#your-first-workspace)
- [Everyday shortcuts](#everyday-shortcuts)
- [Arrange workspaces, tabs, and panes](#arrange-workspaces-tabs-and-panes)
- [Search, copy, and paste](#search-copy-and-paste)
- [Browse files](#browse-files)
- [Connect over SSH](#connect-over-ssh)
- [Save and restore your layout](#save-and-restore-your-layout)
- [Customize rmux](#customize-rmux)
- [Mission Control](#mission-control)
- [Agents dashboard](#agents-dashboard)
- [Notifications and diagnostics](#notifications-and-diagnostics)
- [Help and feedback](#help-and-feedback)
- [More detailed guides](#more-detailed-guides)

## Try the browser demo

Open [rmux.app](https://rmux.app/#demo) to try Mission Control without installing
the app. Choose **2 waiting**, open **Checkout** and click **Approve tests**.
Switch to **Agents** to see the completed test run. Open the remaining question
and type `python` or `typescript` followed by Enter. The agent conversations,
test results and progress percentages are simulated.

Switch between **Map**, **Rows** and **Focus** with **1**, **2** and **3**.
Click a terminal to open it, or search for a tab or split by name and press
**Enter**. Try renaming a terminal from its right-click menu, then find it
again in Mission Control. Browser shortcuts can be reserved by the browser
or operating system. Use the on-screen controls in that case.

Sessions use bundled sample commands:
`help`, `ls`, `logs`, `clear`, and `echo <text>`. They cannot access your files or
run programs on your computer. Refreshing the page starts fresh.

Right-click a workspace or group in the sidebar to rename it, edit its appearance,
pin it, or close it. **Show Workspace Actions** opens the active workspace menu
from the command palette. Use arrow keys to move, type to find an action,
**Enter** to run it, or **Esc** to return to the terminal.

Right-click a tab to split, rename, move, or close tabs. **Shift+F10** opens the active
tab's menu. When a tab is split into multiple panes, each split shows a slim header bar
that you can double-click to zoom or drag to rearrange splits and tabs. Right-click terminal output for copy, paste, selection, find, split, and
scrollback actions. These menus are also available through **Show Tab Actions**
and **Terminal Actions** in the command palette.

**Copy with Line Breaks** keeps the terminal's visible row breaks; normal copy
joins lines that wrapped at the pane edge. **Clear Scrollback** removes older
history while keeping the current screen. Multiline sample paste runs complete
lines and leaves the final unfinished line ready to edit. Sample input is limited
to 4 KiB. If the browser denies menu clipboard access, use your keyboard paste
shortcut instead.

Sample command lines support **Left/Right**, **Home/End**, **Backspace**, and
**Delete**, including insertion in the middle of a line. **Option+Left/Right**
on macOS (Alt or Ctrl+Left/Right elsewhere) moves by word. On macOS,
**Cmd+Left/Right** moves to the start/end and **Cmd+Backspace** deletes back to
the start. **Ctrl+A/E** also moves to the start/end; **Ctrl+U/K** deletes from
the cursor to the start/end. Long drafts scroll within the pane as you move.
**Up/Down** (or **Ctrl+P/N**) recalls commands from that terminal's sample history.
Moving past the newest command restores your unfinished draft and cursor. History
stays in memory, is limited to 32 entries / 16 KiB per terminal, and is cleared
when that sample session closes or the page refreshes. Consecutive duplicates
and empty commands are not added.

Rename a workspace with **Cmd+Shift+R** (Ctrl+Shift+R elsewhere) or double-click
its sidebar name. Use the palette to pin workspaces or create, rename, and close
workspace groups. Closing a group removes its sample sessions.

Use **Edit Workspace Description**, **Edit Workspace Color**, or **Edit Workspace
Icon** in the palette to personalize the sidebar. Groups have their own color
and icon commands. Choose a preset or type a value, then press **Enter** to save
or **Esc** to cancel. Empty input clears the value. Editing a workspace inside a
collapsed group reveals it automatically. These changes last until you refresh
the demo.

**Cmd+=**, **Cmd+-**, and **Cmd+0** increase, decrease, and reset terminal text
size (Ctrl elsewhere). New tabs and splits inherit the active terminal's size;
resetting one terminal leaves the others unchanged.

The demo shares rmux UI code and the Ghostty terminal engine. Desktop-only
features and some browser interactions are still being brought over.

## Install and open rmux

Download a package from [GitHub Releases](https://github.com/rmuxapp/rmux/releases).
Use the assets available for that release:

| Platform | Package | What to do |
| --- | --- | --- |
| macOS, Apple Silicon | DMG or ZIP | Move **rmux.app** into **Applications**, then open it. |
| Linux, x86-64 | tar.gz | Extract it and run `./rmux` in the extracted folder. |
| Windows, x86-64 | ZIP | Extract all files together, then open `rmux.exe`. Keep its DLL alongside it. |

Linux packages target Ubuntu 24.04-compatible systems with a graphical session
and working graphics drivers. Linux and Windows remain experimental; Windows
packages are unsigned. On macOS, use **rmux → Check for Updates…** for Sparkle
updates. Linux and Windows currently require manual updates.

Building from source? Use [Building rmux](building.md).
Using mise? See [Install with mise](install-with-mise.md), including archive selection and the minimum release age.

## Your first workspace

1. Open rmux and create a workspace for your project.
2. Rename it so it is easy to recognize in the sidebar.
3. Split the terminal to keep a shell, development server, or coding agent visible.
4. Open the command palette when you need an action you don’t remember.

A **workspace** is a project-sized collection of **tabs** along a single top tab
bar. Each tab holds one terminal by default and can be subdivided into **split
panes**—each split is an individual terminal without nested tab bars. Switching
between tabs or workspaces keeps all terminal processes running.

## Everyday shortcuts

These are defaults. Custom bindings appear in menus and the command palette.
Use **View → Keyboard Shortcuts…** (also in the palette) to search bound commands
by name or keys, such as `cmd shift`. The list shows each command’s preferred
binding in the context you opened it from; Enter runs the selected command.
It excludes unbound commands and does not list every text-editing key.

| Task | macOS | Linux / Windows |
| --- | --- | --- |
| Split right | Cmd+D | Ctrl+Shift+D |
| Split below | Cmd+Shift+D | Ctrl+Shift+E |
| Focus a neighboring pane | Cmd+Ctrl+Arrow | Alt+Shift+Arrow |
| Find in the current terminal | Cmd+F | Ctrl+Shift+F |
| Paste | Cmd+V | Ctrl+Shift+V |
| Close the focused terminal / split | Cmd+W | Ctrl+Shift+W |
| Rename the active tab | Cmd+R | Ctrl+F2 |
| Rename the focused terminal (split) | Cmd+Option+R | Ctrl+Shift+F2 |
| Rename the workspace | Cmd+Shift+R | Ctrl+Shift+R |
| Open Settings | Cmd+, | Ctrl+, |

On macOS, **Cmd+P** opens the command palette, **Cmd+T** opens a tab, and
**Cmd+B** toggles the sidebar. Menus and the palette also expose these actions
without requiring a shortcut.

## Arrange workspaces, tabs, and panes

Use the sidebar to switch workspaces. Pin frequently used ones, add a color or
description, and organize related workspaces into groups. A thin accent bar
marks the open workspace, Mission Control, or Agents. A dot beside a name
shows its custom workspace or group color. Selecting several workspaces for
grouping adds neutral outlines without moving the accent bar.

- **Resize a split:** drag its divider. Double-click to balance adjacent panes.
- **Focus one pane:** use **Toggle Pane Zoom** (or double-click a split pane's slim header), then toggle it again to return to the layout.
- **Find a tab:** open **Choose Terminal Tab** and search its title or directory.
- **Reorder and merge tabs or splits:** drag a tab along the workspace tab bar to reorder it, or onto the outer edge of another tab's terminal to merge it as a split. When a tab has two or more splits, drag a split pane's slim header onto another split's edge to re-split, onto its center to swap, or up into the workspace tab bar to break it out into its own tab.
- **Move work:** use **File → Split Right / Split Below**, right-click menus, or the palette’s move, detach, **Move Split to New Tab**, or merge actions.
  You can also drag a tab or a split pane header onto another workspace in the sidebar,
  including in the browser demo. The terminal keeps its contents.
- **Resize the sidebar:** drag its right edge; double-click to restore its width.
- **Arrange sidebar rows:** drag a workspace onto another row to reorder it,
  or onto a group to join it. Drag a group header to move the group together.
  The browser demo uses these same interactions; its layout resets on reload.

On desktop, choose **Rename Tab** from the tab menu or **Rename Terminal**
from a terminal’s right-click menu. Both also appear in the command palette.
Edit the name in place and press **Enter** to save. **Esc** or moving focus
cancels. Submit an empty name to return to automatic titles. Double-clicking
a tab or split header still toggles zoom.

Mission Control shows and searches the workspace, tab and terminal names
in Map, Rows and Focus. For example, name a tab “Payments” and its two
terminals “API” and “Logs”. Search for “Logs” and press **Enter** to jump
directly to that split.

Moving a live tab or workspace preserves its processes. Restoring a saved layout
starts new ones. Close confirmations depend on your configured close policy.
When a close or quit dialog appears, press **Esc** to cancel. Use **Tab**
or the arrow keys to select a button, then **Enter** or **Space** to activate
it. With no button selected, **Enter** and **Space** cancel.

[Workspace, tab, and pane details →](guide/workspaces.md)

## Search, copy, and paste

Use **Find** to search the focused terminal. Use **Search Terminal Output…** in
the Edit menu or command palette to search across terminals.

Drag to select text, double-click a word, or triple-click a line. **Enter Copy
Mode** opens a stable history snapshot with keyboard navigation and selection,
while the terminal continues running. Named buffers let you save and reuse text.

On macOS, copying files in Finder and pasting into a terminal inserts quoted file
paths. File drops do the same on macOS/Linux. Clipboard images on macOS/Linux are
saved locally and pasted as paths; they are not uploaded to remote hosts.

[Search, clipboard, and copy-mode details →](guide/terminal.md)

## Browse files

Choose **Browse Terminal Directory…** to inspect the local directory reported by
the focused shell. You can filter entries, navigate folders, preview text or hex,
and open Markdown in a reading view.

Use **External Editor** to open a file with your configured editor. These tools
browse local files; an SSH terminal’s remote path does not grant remote browsing.

[File browsing and preview details →](guide/files.md)

## Connect over SSH

Choose **File → Connect via SSH…**, enter an SSH alias, hostname, or `user@host`,
and select **Connect**. To specify a port, use `ssh://user@host:2222`.

**File → SSH Hosts…** lists discovered aliases and saved destinations. rmux uses
your existing SSH client and configuration; authentication prompts appear inside
the terminal. A saved SSH target is not automatically reconnected during restore.

[SSH connection details and limits →](guide/remote.md)

## Save and restore your layout

- **Save Layout…** saves the current window’s workspace arrangement.
- **Save Session…** saves the arrangement across normal rmux windows.
- **Open Layout… / Open Session…** restore those arrangements with fresh shells.
- Named presets make frequently used arrangements available from the palette.

Session recovery is opt-in. Neither a layout nor a recovery checkpoint resurrects
running commands or terminal scrollback.

[Sessions, presets, and recovery →](guide/sessions.md)

## Customize rmux

Open **Settings** to adjust font size, padding, terminal themes, cursor behavior,
background opacity, and other preferences. Use **Save these settings** to retain
your changes.

Advanced options live in `config.json`, normally under `~/.config/rmux/` or the
configured XDG directory. **Open Settings File** opens it; **Reload Settings**
applies edits. No configuration file is created automatically.

[Settings and custom shortcuts →](guide/settings.md) ·
[Shell selection and integration →](guide/shells.md)

## Mission Control

Choose **Mission Control** at the top left, **View → Mission Control**,
or **Toggle Mission Control** in the command palette. The shortcut is
**⇧⌘M** on macOS and **Ctrl+Alt+O** on Linux and Windows. It opens with
your current terminal selected. Click any preview to jump to that pane.

| Key | Action |
| --- | --- |
| **1** | Map groups panes by workspace and tab. It preserves split proportions where space allows and wraps tiny panes in reading order. |
| **2** | Rows packs each workspace into a horizontal strip. |
| **3** | Focus enlarges the selected workspace. Click a workspace name to switch. |
| **Tab** or **Shift+Tab** | Cycle views while keeping your selection. |
| **Space** | Temporarily focus a workspace from Map or Rows. Press again to return. |
| **Arrows** or **Home** and **End** | Move between panes or select the first or last visible result. |
| **Page Up** or **Page Down** | Switch workspaces, including in Focus. |
| **/** | Search workspace, branch, tab, pane, app or status. Use Up or Down to return to navigation. |
| **Enter** | Open the selected pane. If the selected pane disappeared, confirm the replacement first. |
| **Esc** | Leave search, temporary Focus or a filter, then return to the terminal. |

Switch **All windows** to **This window** to narrow the results. Click the
waiting count to see blocked or failed tasks. Ordinary shells appear even
without Agents enabled. Visible previews show recent text and refresh every
half second. Search skips terminal output. The last explicitly chosen view
is saved beside your config in a file ending in `.mission-view`.

See [Mission Control settings](guide/settings.md#mission-control) to hide
previews before screen sharing or change the shortcut.

## Agents dashboard

Turn on **Settings → Agents → Enable Agents**, then save. The dashboard is
off by default. On the first normal launch of a release, a dialog asks
**Enable Agents?** unless you’ve already set a preference. **Enable Agents** saves just that choice and opens the
dashboard. **Maybe later** skips this release and **Don’t ask again** hides
this preview invitation. You can still change your mind in Settings.

Choose **Agents** above Workspaces to see all reporting terminals. The
sidebar count covers the current window. Switch between **All windows**
and **This window** in the dashboard. **Needs attention** shows blocked and
failed work, plus quiet agents if alerts are enabled. Cards keep their positions as status changes. Click a card or
move with the arrow keys and press Enter to open the actual terminal.
Space expands a preview. Escape collapses it or returns to your workspace.
If a selected report disappears, confirm the replacement before opening it.

While Agents has focus, press **1** for All, **2** for Needs attention,
**3** for Working, or **4** for Done. **Tab** and **Shift+Tab** cycle through
the visible filters. If completed agents are hidden, cycling skips Done and
**4** has no effect. Press **W** to switch between This window and All windows
without changing the status filter.

| Action | macOS | Linux and Windows |
| --- | --- | --- |
| Toggle dashboard | ⇧⌘A | Ctrl+Alt+A |
| Next agent needing attention in this window | ⌘⌥J | Ctrl+Alt+J |
| Notifications | ⌘⌥N | Ctrl+Alt+Shift+N |
| Program status in a terminal | ⌘⌥S | Ctrl+Alt+S |

On macOS the optional **rmux** menu bar icon shows an amber count for
agents needing attention. A ring shows the average progress of working
agents when they all report a percentage. Otherwise a spinner indicates
activity. With no requests or running agents, only the logo appears.

Click the logo to see **Needs attention**, **Working**, and **Completed**
across windows. Click a row to open its terminal, or use the arrow keys
and Enter. Escape closes the popover. **Open Agents** and **Mission Control**
stay at the bottom as you scroll. The popover shows workspace, tab, app,
pane and status labels. Terminal output stays private.
Opening a terminal can acknowledge a completion or error.
It never answers an agent or approves a command.

Only live terminals that report status appear here. A terminal with several
reports gets one card. Inspect the terminal before acting because programs
can supply their own labels. See [Codex setup](#codex-status-and-notifications)
and [Claude Code setup](#claude-code-status-and-notifications). Neither
provider configuration nor hook trust changes when you enable the dashboard.

### Monitor one window from another device

**Agents → Devices** (**D**) is experimental. Pairing grants read-only status. Sharing
starts off. Opening Devices alone starts nothing. Choose one method per window.

**Tailscale on macOS or Linux**

1. Connect the computer and phone to the same tailnet. This requires
   [Tailscale Serve](https://tailscale.com/docs/features/tailscale-serve),
   HTTPS and access to the selected port under your tailnet policy. The
   desktop expects Tailscale.app in /Applications or the Linux CLI at
   `/usr/bin/tailscale`. [Certificate logs](https://tailscale.com/docs/how-to/set-up-https-certificates)
   publicly list the computer’s full DNS name.
2. Press **T** and confirm **Start Tailscale**. rmux runs Serve in the
   foreground on a random HTTPS port for this window. It never starts Funnel.
3. Scan the QR code with your phone and open the link within two minutes.
   Anyone who can reach this service and scan the code gets immediate
   read-only access. Keep it out of screenshots and screen shares. Your
   scanner may keep a copy. Press **P** to replace a code or invite another
   device. A code works once. Use the device ID on the phone to revoke it.
4. Keep the tab open. **Waiting for the device** means the QR code has
   been used and rmux is waiting for the phone's first status request.
   The original two-minute deadline still applies. Press **P** to replace
   a pending connection or **N** to cancel it. Check **Paired devices**
   before retrying. If the phone already connected, revoke its device ID
   separately. A new code leaves existing devices connected.
5. If Serve stops, check Tailscale sign-in, HTTPS and permissions on the
   host before trying again. If you paste a link into the invitation form,
   switching away from the tab clears the field.

**Optional attention alerts over Tailscale**

Select a paired device with **↑↓**, press **B** and confirm **Allow alerts**.
On that phone, choose **Enable alerts** and grant the browser permission.
On an iPhone, add the dashboard to the Home Screen, open it there, paste
a fresh invitation for the same address, then allow alerts for the new
device ID. Keep the invitation private and clear the clipboard after use.
Only replace a subscription if other tabs at that address can stop receiving
alerts. If you decline replacement, the existing subscription stays in place.

Keep the page open while enabling alerts. If the phone loses contact or
you switch away during setup, check the alert status when you return.
Removing and granting desktop permission again requires a fresh opt-in on
the phone. A previous browser prompt cannot enable the new grant.

New Blocked, Error and Quiet states can trigger a generic notification.
The host sends an empty Web Push request directly to a supported Apple,
Google or Mozilla service. That service sees connection metadata including
the host IP, subscription and timing. No terminal output, provider, agent
name, task or device grant is included. The browser can show the site name
on the lock screen. Delivery depends on browser and OS policy. Alerts within
30 seconds are grouped, and a delivery failure requires enabling alerts again.

Closing the tab leaves alerts enabled until sharing ends. The tab keeps its
access key in memory only, so reopening the page requires pairing again.
Choose **Turn off alerts** on the phone, press **B** again on the desktop
to remove permission, or revoke the device. Already submitted alerts may
still arrive. Remove browser notification permissions in site settings.

**SSH**

Press **P** and confirm **Start pairing** to listen on a random IPv4
loopback port for this window.

1. On another computer, use the SSH local forward shown in Devices. Replace
   `user@host` with the login and hostname for the machine running rmux.
   Verify the SSH host key. On a phone, use an SSH client with local
   forwarding. Bind to `127.0.0.1` and use the same port on both ends.
   Keep SSH running. Never expose this HTTP service on a public interface.
2. On the viewing device, open the displayed `http://127.0.0.1:PORT`
   address and choose **Request access** within two minutes. For a local
   test on the same computer, open the URL directly.
3. Compare the host ID and code on both screens. Press **A** on the host to
   review and approve matching codes. Press **N** to reject unexpected
   requests. Anyone able to reach the port can request pairing.

Both screens count down the same two-minute invitation. The timer starts
when you open pairing on the computer. While waiting for approval, the
phone hides the code if you switch tabs or lose contact. The desktop
pauses **Review access** after ten seconds without a check-in. Reopen the
tab and check the tunnel to continue. Reconnecting keeps the original
deadline. If the request expires, start pairing again in **Devices** and
check the port. If you already approved it, wait for the phone to confirm
access before starting another request.

**Both connection methods**

Pairing shares status, progress, a generic provider label and numbered
locations for this window, including future sessions. Programs supply their
own status. The default view omits names, paths, prompts and terminal text.
Pairing alone gives no terminal access. A device can propose a reply only
when invited. Launch and resume requests require a separate offer and desktop
approval. A device cannot supply a command or send keystrokes.

On the phone, tap **Needs attention** to see only blocked, quiet and
failed agents in the shared window. The counts update as reports arrive.
When a shared terminal or a desktop request appears above the list,
an amber count beside **Agents** lets you jump to the agents that need
attention. After a reconnect, this jump leaves terminal text hidden.
Tap **View terminal** separately when you're ready to read it.
If the last issue clears, the filter stays selected so new issues appear
automatically. Tap **All** to restore the full list. The choice belongs
to this tab and survives reconnecting with the same grant. A fresh pairing
starts on **All**. Filtering leaves alerts, shared terminals and pending
requests unchanged.

A host session lasts up to eight hours from the start of sharing. After
approval, **Host access** shows the time remaining for that host. The
last five minutes show a countdown in minutes and seconds. Terminal
access, replies and offers have separate, shorter limits. On macOS and
Linux, the host counts time asleep. Sharing stops if its clock fails.

The tab clears its session at the deadline even if it is offline. A
suspended browser checks again when it resumes. A slow connection or a
forward jump in the phone’s clock can end local access early. To connect
again, open **Agents → Devices** on the computer. Scan a fresh Tailscale
invitation or use the new SSH address and port.

Up to four browser tabs can pair.
To monitor several computers, pair each in a separate tab. Use distinct
local ports for SSH tunnels. Match the **Host** ID in the tab title with
Devices on the computer. The **Device** ID identifies the specific tab to
revoke. Host IDs change when you restart sharing.

The tab keeps access in memory. Hiding it or losing the connection clears
agent details and terminal text. The tab checks access again when visible.
If the last status request is six seconds old without an update, the
tab clears the screen, unsent reply and pending confirmation and checks
the host again. A suspended browser can do this only once it resumes.
After five consecutive failures, automatic retries stop. Keep the tab open.
For SSH, restart the forward with the displayed port on both ends. For
Tailscale, check that both devices are on the same tailnet and that the
computer is still sharing. Tap **Reconnect to host**. The tab checks the
host ID and device access again. Reopen terminal text manually if the
desktop still allows it. If the screen grant expired during the outage,
share the terminal again from **Devices**. Reloading the tab
or losing the grant requires pairing again. **Disconnect** asks the host
to revoke access. If offline, revoke on the host too.

Leaving Agents keeps sharing active. Use **↑↓** and **Delete** in Devices
to revoke a device or **X** to stop all sharing for this window. The listener
also stops after the last grant and pairing request expire or are removed.
Closing the window, changing profiles, turning off Agents or enabling privacy
mode ends sharing. Already received data cannot be recalled.

#### Request a launch or resume from a paired device

1. On the desktop, highlight a ready saved task in **Tasks** or a closed,
   resumable conversation in **History**. Press **Y** for **Offer to device**.
   In History, leave the search field first. This takes you to **Devices**.
2. Choose the connected device with **↑↓**. Press **L** and verify the
   device code, host and exact label before choosing **Share offer**.
   A launch shares the provider, task number and workspace name. A resume
   shares the provider, folder name and first eight session ID characters.
   The prompt, full path and remaining history stay on the desktop.
3. On the phone, tap **Review request**, check the host and target,
   then tap **Confirm request** below **Back**. If the connection drops
   during review, check the target again after reconnecting. Once the desktop
   reports a pending request, **Withdraw request** is available until approval.
   Leaving the page does not withdraw an already submitted request.
4. In **Devices**, select that device and press **L** to review. Check
   the folder and prompt or provider session, then choose **Launch** or
   **Resume**. A new workspace opens in the background. Resume reopens
   the conversation without submitting the original task.

Match the request number on the phone and desktop before approving. Numbers
start at 1 for each pairing and are separate from saved task numbers. If
the connection drops, reconnect to check the outcome. The phone never
automatically resubmits a request. When a new offer arrives, the previous
submitted request’s action, number and result stay visible below it until
another submitted request finishes or the pairing ends. **Workspace opened**
confirms that the desktop opened a workspace. Check Agents for task progress.

Press **K** to cancel an outstanding offer. Each offer is single-use,
expires after five minutes and ends if the device loses contact for ten
seconds. Revocation stops pending requests. After approval, disconnecting
does not stop the launch. If the result is unclear, check the desktop
before retrying. A changed task, missing session or busy host can prevent
startup.

#### Share one terminal screen

1. With **Live terminal previews** enabled, highlight a working or blocked
   Codex or Claude agent in this window. Press **D** for Devices.
2. Use **↑↓** to choose a connected device. Compare its code with the
   browser, verify the workspace, tab and pane, then press **V** and confirm
   **Share screen**. Only share with a trusted device. Visible output can
   include passwords, prompts and paths. The host cannot prevent copying.
3. Tap **View terminal** in the browser. The text refreshes about every two
   seconds. Swipe inside it to inspect long lines. **Hide terminal** clears
   the display. It leaves permission in place. Press **V** on the desktop
   to stop this device’s screen access while leaving status available.

The sidebar shows **Screen on** while a screen grant is active. Each grant
lasts up to ten minutes. The host pauses output while the pane is scrolled
into history or a frame is unavailable or larger than 32 KiB. The viewer
omits hidden cells, color and interactive controls. Check the actual terminal
before making decisions.

A changed agent, numbered location or observed foreground process group
ends screen sharing. Turning off previews ends all screen grants. Losing
contact for ten seconds or an expired host snapshot also ends the grant.
Hiding the browser tab or losing the connection clears the terminal text
and any unsent draft. Tap **View terminal** again after returning or
reconnecting. If the grant expired, request fresh desktop approval.
**Hide terminal** also clears unsent text. If you already sent a draft,
**Draft pending** stays visible until the desktop resolves it. You can
tap **Withdraw draft** before desktop approval with the terminal hidden.

The phone shows separate minutes-and-seconds countdowns for a shared
terminal, a reply and a launch or resume request. A reply can expire
while the terminal stays visible. If your phone sleeps, rmux checks
the time again before submitting. The desktop makes the final decision
about whether a request is still valid.

#### Review a reply from a device

1. Share a screen as above. When a directly launched local Codex or Claude
   session reports a question, select the device and press **R** for
   **Request reply**. The terminal must have bracketed paste enabled.
   Permission and sign-in prompts are ineligible.
2. Tap **View terminal**. The editor appears after the phone receives
   a fresh view for this question. Check the host, workspace, tab and
   pane beside the editor. Enter one line of plain text (up to 512 UTF-8
   bytes) and tap **Send for review**. The counter measures bytes, so
   some characters count more than once. Long lines wrap. Remove pasted
   line breaks and any extra spaces at either end before sending.
   Never send secrets. Only one device at a time can propose a reply
   for that pane. The request expires after 90 seconds or when sharing
   ends, whichever comes first. Expiry clears the draft even when you
   can still view the terminal.
3. Press **R** on the desktop to review the draft. Verify the receiving
   program and the entire line before choosing **Paste once**. Programs
   supply their own status and can act immediately on pasted text. rmux
   queues the paste without pressing Enter. Check the terminal before
   submitting.

Sending clears the editor. If the connection drops, wait for the phone
to reconnect and check the reply status. While sharing is still active,
the phone can show **Draft pending** without fetching terminal text or
the contents of your reply. Use **C** on the desktop or **Withdraw draft**
on the device before approval. Hiding the screen alone leaves a sent
draft pending. If the session ends before you see the result, check
the desktop before trying again.
If the desktop pauses the shared screen or its visible text changes,
rmux cancels the reply, even if the same text comes back while the
confirmation dialog is open. Input or output after the request can
also invalidate it. If the question is still current, request another reply.

### Launch an agent

Open **Agents → New agent** (**N** while the cards have focus). Choose
Codex or Claude Code, browse to a trusted local project, enter the task
and name the workspace. The task wraps as you type. Press **Shift+Enter**
to insert a new line. Enable **Add shell split** for a second terminal
in the same directory. **Isolate in a Git worktree** checks out a new
branch beside the repository root, starting from HEAD or the revision
you enter. Existing uncommitted edits stay in their original directory.
If startup fails after checkout, inspect the new worktree before retrying.

The launcher requires the provider CLI on the app’s PATH and a sibling
`rmuxctl` executable. The macOS app also looks in `~/.local/bin`,
`~/.local/share/mise/shims` and `/usr/local/bin`. The task travels as a
single command argument and may be visible in local process listings.
Keep secrets out of it. Status reporting uses the provider setup above.
Permissions and authentication stay with the provider.

**Save preset** stores the provider, folder, workspace, base revision and
layout options beside the settings file in `config.agents.json` for the
default configuration. Use the same name to update a preset. Type a fresh
task and new branch for each launch. Neither is saved in the preset.

### Keep project memory

In **Agents → New agent** or a single saved task’s launch review, choose
the project folder and open **Project memory**. For keyboard access,
press **Enter** to leave a text field, then **M**.

- Press **E** to edit the note. **Shift+Enter** adds a line. Press
  **Enter** to finish editing, then **S** to save on this device.
- If the note changed elsewhere, compare your draft with the saved
  version below it. **Page Up/Down** scrolls the saved text. **K** keeps
  your draft without writing it. Edit as needed, then press **S** to
  replace the reviewed version or recreate a deleted note. A further
  change will prompt another comparison. **R** asks before discarding
  the draft and reloading from disk.
- Choose **Attach once** (**A**) to append the displayed saved note to
  the task for the selected provider. The launcher counts the task,
  separator and note together against the 8,192-byte prompt limit.
- Press **P** to preview the exact prompt locally. **Page Up**, **Page Down**,
  **Home** and **End** scroll through it. **Esc** or **P** returns to the
  launcher with the note attached. If the prompt is too long, shorten
  the task or press **X** to detach the note without deleting it.
- Opening the memory editor again clears the attachment. Review and
  attach again after changing providers or folders. If launch preparation
  fails after the size check, the one-time attachment is cleared. Press
  **M** to review and attach again, or **X** to continue without it.
  Pressing **Enter** on the warning cannot retry the launch.
- While editing or holding an attachment, rmux checks the local memory
  file every two seconds. If the saved note changes or disappears,
  rmux keeps unsaved edits for comparison. Otherwise it closes the old
  note or preview and clears the attachment. Press **M** to reopen memory
  or **X** to return to the launcher without a note. Neither choice starts
  the agent. Launch checks the attached version again before sharing it.
- **D** asks before deleting the note. If other projects have notes,
  the left and right arrows let you find them by path for deletion,
  including folders you moved or removed. Only the launch folder’s note
  can be edited or attached. **Esc** returns to the launcher.

Notes are plain text beside the settings file in
`config.json.agent-memory.json` for the default profile. Each exact
resolved folder has its own note, up to 4096 bytes across 128 projects
with a 2 MiB file limit. On Unix rmux also checks the folder’s device
and inode. On macOS and Linux, the editor shows the source branch or
detached commit when the folder belongs to a Git repository. The note
belongs to the folder across branches. If the repository, branch or
detached commit changes after review, reopen memory and attach again.
A new isolated worktree can receive the source folder’s explicitly
attached note on launch. Existing worktrees and subfolders
have separate notes. Privacy mode hides memory and clears pending
attachments and drafts.

rmux checks permission again just before starting the provider. Closing
the launcher, changing profiles or enabling privacy mode before that
check cancels sharing. Saving a replacement note or deleting and recreating
the same text also requires a new review. If a worktree was already
created during preparation, rmux leaves it available for inspection.

Saving a note alone sends nothing. Launching with an attachment sends
the combined prompt as a command argument, which may appear in process
listings, terminal output and provider history. Keep secrets out.
Deleting a note cannot recall previously shared copies. Saved tasks,
templates and presets exclude attachments. Team launches and resumed
sessions do not automatically receive notes.

### Read the cards

Elapsed time starts when rmux observes a report and stops on completion
or error. Previews can show a launch task, reported activity and test
summaries from visible output. Privacy mode hides that text. Git counts
for launcher sessions refresh periodically against HEAD. Click the counts
or **Worktrees** to inspect the local repository. A report can describe
an entire terminal, so review the actual session before acting.

### Focus one agent

On the dashboard, **Enter** jumps to the original pane and **Space** expands
a preview when previews are enabled. **V** gives the selected session the
whole window with a Summary and Activity pane. It focuses the existing
terminal in its owning window and makes that workspace active. No new
process starts. You can open a completed turn, read its summary and send
a follow-up without leaving Agent View. The elapsed timer restarts for
the new turn. If another program takes over the terminal, rmux returns
to the dashboard. The sidebar returns when you leave this view.

**T** switches between **All agents** and **Selected agent** on the dashboard
when Summary is available. **W** changes the dashboard’s window filter.
With Selected agent active, use the arrows to move between cards, **S**
for Summary, **F** for Activity, **Page Up/Down** to scroll and **R** to
refresh the checkout. **G** opens Worktrees and **E** opens the branch
diff. Activity shows recorded status changes for that session. Summary
shows available progress, usage and worktree data. File counts compare
the entire checkout with HEAD, so they can include edits by other people
or agents. Line counts exclude untracked and binary files.

In Agent view, ordinary typing, arrows, Enter and Esc go to the terminal
when it has focus. Use these shortcuts for the surrounding view.

| Action | macOS | Linux and Windows |
| --- | --- | --- |
| Return to Agents | ⌘⇧A | Ctrl+Alt+A |
| Cycle Summary and Activity | ⌘⇧J | Ctrl+Alt+Shift+J |
| Previous / next agent in this window | ⌘⇧H / ⌘⇧L | Ctrl+Alt+Shift+H / L |
| Open original pane | ⌘⇧Y | Ctrl+Alt+Shift+Y |
| Worktrees | ⌘⇧K | Ctrl+Alt+Shift+K |
| Review branch diff | ⌘⇧E | Ctrl+Alt+Shift+E |

The shortcut appears on the tab it opens next. In a narrow window the cycle
includes a terminal-only view. **Esc** closes
a full-width side pane. If the reporting session disappears, return to
the cards and choose a new target.

### Compare worktrees

Use the arrow keys to select a local agent and press **G** to open its checkout.
Press **G** before choosing a card to see the source picker. Choose an agent, the
current local terminal when its directory is known, or **Browse folder**.
**All repositories** groups the available sources by repository. Each group
uses its own primary worktree for comparisons. **New worktree** uses the selected
checkout’s repository in this view.

The repository header is read-only. Press **R** to refresh. Use **↑** and **↓** to
move through the filtered list.
The list and details scroll independently. **Page Up** and **Page Down** scroll
the details, which return to the top when you select another worktree.
Press **Esc** to return to Sources and again for Agents. **New worktree** creates a branch and
opens a shell workspace without starting a provider. The first worktree
is the comparison base. Git registrations marked prunable are hidden. Live
detached checkouts show their commit ID. Each row includes tracked changes since the
common ancestor and untracked file names. Line totals and **Compare
changes** cover tracked files only.
The bars show how many of each branch’s changed files also changed on the
other branch. Shared paths flag possible overlapping edits, even when Git can merge
them cleanly. **Clean & merged** lists unlocked secondary worktrees with
no local edits or unique commits. Review and remove them yourself in Git.

### Check GitHub issues, pull requests and CI

In **Agents → Worktrees**, select a local worktree and press **G** for
**GitHub**. This reads the local Git origin. Check the owner and repository
before pressing **R** (**Load from GitHub**). The lookup requires a signed-in
GitHub CLI (`gh`) on the app’s PATH and a single GitHub.com HTTPS or SSH
origin without embedded credentials. Privacy mode hides this feature.

The request uses your GitHub CLI account and sends the owner and repository
name with a read-only query. No local branch, diff, task prompt or terminal
output is included. The snapshot time shows when rmux received the results.
Press **R** to check again. There is no background polling.

Before loading or opening a link, rmux checks that the worktree and origin
still match the local preview. If they change, press **Esc** to return to
Worktrees and verify the repository again. Opening a link uses your browser
session, which may use a different account from the GitHub CLI.

Use **1** for open pull requests, **2** for open issues, or **Tab** to switch.
Each view shows the ten most recently updated items and the total open count
across the repository. Check badges summarize the default branch and each
pull request’s head. Missing check data does not establish that tests passed.

**Matches HEAD** means the full remote commit ID matched the selected
worktree’s local commit when the snapshot loaded. The panel shows the first
ten characters of each ID. Uncommitted edits are excluded. If the worktree
has no readable commit, the panel shows **Local HEAD unavailable**.
**Head changed** means the same pull request pointed to another commit in
the previous snapshot. It clears on the next unchanged refresh. Press **R**
after switching branches, committing locally or pushing changes.

Each tab remembers its selection by number when you switch tabs or refresh.
If the selected item leaves the latest results, **Enter** stays inactive
until you choose another item. An item can drop out of the top ten while
still open.

Use **↑↓** to select an item, **Enter** to open it in your browser and
**Esc** to return to Worktrees.

### Review changes

In Worktrees, select a worktree with the arrow keys and press **Enter**
or click **Compare changes**. Choose **1** for Branch (working copy
against the common ancestor), **2** for Staged (index against HEAD) or
**3** for Unstaged (working copy against the index). Each view has its own
file list. A staged edit can be reversed in your working copy and still
appear in Staged.

Use **↑↓** to select a file. **[** and **]** select the first file on
the previous or next page of 16 files. The list keeps the end of long
names visible. Hover for the path or check the filename and folder
above the selected diff.

Use **Page Up** and **Page Down** to scroll within a diff page and
**←→** to switch between pages of 120 lines. Press **R** to refresh
or **Esc** to return to Worktrees. If a combined diff exceeds
4 MiB, choose an individual file. Binary files have no text preview.
Review shows up to 2,048 characters per diff line. It displays embedded
control characters and bidirectional formatting marks as Unicode codes
such as `[U+202E]`. Tabs and ordinary line endings are preserved. If any
line is clipped or contains these controls, a warning appears above the
diff on every page. Press **J** to jump to the first affected diff line.
The number counts from the start of the displayed patch, including Git
headers. Select an individual file to check it separately.

Where available, test
summaries come from visible agent terminal output in the same directory.
They can predate the current changes. Privacy mode hides these summaries.

Select a tracked text file in Staged or Unstaged and press **S** to
request **Unstage** or **Stage**. Confirm the folder, branch and file in
the dialog. The action applies the entire reviewed patch to the Git index
and preserves your working copy. If the selected change disappears,
**R** returns to all tracked changes in that scope. If the branch or
checkout changes, press **Esc**, refresh Worktrees and review again.
On Unix, rmux also compares the Git directory's filesystem identity to
detect a replacement clone at the same path.
For locked or detached worktrees, binary files, files with preview
warnings and untracked files, use Git directly.

#### Run a test from Review

On macOS and Linux, press **T** for **Tests** in an unlocked checkout
on a branch. Enable Agents and terminal previews and keep privacy mode
off. Enter a command such as `mise run test` if your project defines
that task. Press **Enter** to inspect the command and directory, then
choose **Run**. Only run code you trust. The command has your account's
permissions, including file and network access. It uses the live worktree
even when you are reviewing Staged changes or a single file.

Use quotes around arguments that include spaces. rmux starts the program
directly with no interactive input, shell expansion, pipes or redirects.
**Esc** stops the running process group. Closing Review also requests a
stop. The time limit is 15 minutes. A helper watches the app connection
and stops the group if rmux exits unexpectedly. Workers still in the
group also stop when the command finishes, even on success. Programs
that start a separate session or process group can continue running.
Use a regular terminal for long-lived services.

**Last run** shows the command, local start time, short commit ID, elapsed
time and process exit status. Exit 0 only means the command succeeded.
Check the output for skipped tests and suite counts.

The Tests panel shows the final six lines of combined output. Use **Page Up**
and **Page Down** to scroll while editing. When output is available,
press **Tab** or choose **Expand** to read the captured output. **Home**
and **End** jump to the top and bottom. **Esc** or **Tab** restores your
draft command. rmux keeps at most the last 8 KiB and flags truncated output.

From Tests, press **Esc** to return to Review and **R** to compare again.
Closing Review or disabling previews clears the result.

rmux compares HEAD, staged and unstaged diffs, and the list of untracked
paths. **Changed during run** compares the start and exit snapshots.
**Changed since run** compares the exit snapshot with the latest refresh.
Both warnings can appear even when the command exited successfully.

The comparison only checks the names of untracked files. Editing one
without changing its path goes undetected. Ignored files, external
dependencies and transient edits between samples are outside the check.
If the combined preview exceeds 4 MiB, select a smaller file and press
**T**. Tests still check the whole worktree. rmux reads up to 64 MiB each
for the staged and unstaged Git diffs, including binary patches. If either
diff exceeds that limit, rmux stops before starting the command or marks
the result unverified if the limit is reached at exit.

If Git cannot list untracked
paths within its limits, rmux flags that part as unverified and keeps the
tracked results. Test summaries from other terminals remain unverified.

### Hand off a review to another agent

Press **H** in Review with a tracked change visible. Choose **1** for
Codex or **2** for Claude Code. Edit the suggested prompt, using
**Shift+Enter** for a new line. **Tab** switches between the prompt and
the provider shortcuts. **Esc** discards the draft and returns to the
same review. **Enter** asks for confirmation before saving to Tasks.

To wait for another task, press **D** on the provider shortcuts or click
**Prerequisite**. Press it again to cycle through tasks, newest first.
**X** clears the selection. Check the task number and prompt preview in
the confirmation. If that task changed, select it again before saving.
The new task waits for approval of the prerequisite and still requires a
manual launch. Add further prerequisites from Tasks with **D**.

The suggestion includes the scope, selected filename or file count and
short commit ID. Check this text before saving. rmux saves the edited prompt,
task settings, checkout identity and reviewed commit locally in plain text.
No patch or terminal transcript is attached. If the diff changes during
confirmation, rmux saves nothing. When the checkout, commit, scope and
selection still match, inspect the updated diff and press **H** to continue
the draft. Changing the selection or leaving Review clears it. If the
checkout changes or becomes locked, return to
Worktrees and refresh. Handoff requires the local board, privacy mode
off and an unlocked worktree on a branch.

The original session stays open. Launch the task separately when ready.
New handoffs keep the reviewed folder and branch fixed. If the branch
changes, the checkout is replaced or the worktree is locked, restore the
original checkout or review again and save a new handoff. On Unix, rmux
also compares the Git directory’s device and inode to detect a replacement
clone at the same path. Older tasks have no saved checkout identity.

By default the next agent sees the live checkout, including edits and
commits made since your review. Coordinate concurrent work before launching.

Choose **Isolate in a Git worktree** to start a new branch at the commit
shown in the handoff. Later commits, staged changes and working edits
stay in the original checkout. If the agent needs those changes, use the
live checkout or commit them and start a new review. Teams and automatic
scheduled starts always isolate. A handoff with a saved checkout but no
fixed commit requires a fresh review before an isolated launch.

### Plan work on the task board

Open **Agents → Tasks** with **B**. Press **N** to draft a task. Choose
a folder, agent, prompt and workspace. Optionally choose a new Git worktree
and a shell split. **Save task** asks for confirmation and launches nothing.
You can also save from the regular New agent dialog.

Saving a task stores its full prompt and launch settings in plain text in
`config.agents.tasks.json` beside your default settings. Keep secrets out of
prompts. Each profile can have up to 128 tasks. Privacy mode hides the board
and pauses task reporting. Disabling Agents leaves saved tasks on disk.

Use **↑↓** to select a task. Press **D** to choose a prerequisite with the
arrow keys and **Enter** to add or remove it. The picker flags cycles
before you save. A task becomes eligible for launch once all prerequisites
are approved and the host assignment allows it. Tasks saved directly on
the board require a manual launch.

Press **B** or select **Inspect** to follow an unfinished prerequisite.
The board prioritizes a path to a failed or cancelled task. Repeat **B**
to go deeper and **Esc** to retrace your steps, including after requeuing
a task. Choosing another task with the arrow keys or mouse clears that
path. A task referenced by another task cannot be deleted until you
remove the dependency or delete the dependent task.

| State | What to do |
| --- | --- |
| Blocked | A direct or indirect prerequisite failed or was cancelled. Press **B** to investigate. Requeuing alone does not approve the work. |
| Waiting | Work or approval is still pending on a prerequisite. Press **B** to inspect it. |
| Ready | Press **Enter** to review the prompt and folder. **Launch task** saves any edits and starts the agent. |
| Preparing | rmux has reserved the task. Wait for setup, or refresh with **R** after an interruption. |
| Setup failed | The agent did not start. Check the folder or any retained worktree before using **Requeue**. |
| Dispatched | Check the terminal. A completion report sends work to Review. If no report arrives, use **Send to review** or **Mark failed** manually. |
| Check result | rmux has no confirmed result and no longer tracks an active terminal for this attempt. Check the agent and files before using **Send to review** or **Mark failed**. |
| Review | Check the work and confirm **Approve** to mark it Done. Use **M** to mark it failed if it needs another attempt. |
| Failed or Cancelled | Press **J** to inspect the last attempt. Close its terminal to make **Requeue** available. For isolated retries, check the new branch suggestion in **Review launch**. The previous worktree stays on disk. |
| Done | Dependent tasks can proceed once their other prerequisites are satisfied. |

Open Tasks or press **R** after an interruption. For manual tasks, team
members and scheduled steps, rmux marks abandoned setup as failed only
when it can confirm the provider could not have started. If the agent
might have started, **Check result** leaves the decision to you. Refreshing
never launches a replacement or approves work.

**X** cancels tracking after confirmation. Cancellation recorded before
provider startup prevents the launch. An agent that already started keeps
running until you stop it. **Delete** removes a finished, failed or
cancelled task after confirmation once its terminal has closed and no
tasks depend on it.

### Save and reuse a workflow

Open **Agents → Tasks** and press **W** for Workflows. Press **N** to
start with the currently selected task. Use **↑↓** and **Space** to
include or remove tasks. A **Required** label marks a prerequisite that
will be included automatically. Press **Enter** to review the complete
set of prompts, folders, provider settings and dependencies. The review
shows prerequisites before dependent tasks. **Ready first** marks tasks
without prerequisites. Use **Page Up**, **Page Down**, **Home** and
**End** to read a long review outside the text field.

Use **Tab** to edit the workflow name. Press **Enter** to finish editing,
then **Enter** to open the save confirmation. Workflows keep independent
plain-text copies in the same local file as the task board. Deleting a
source task leaves the saved copy in place.

To reuse a workflow, select its name and press **Enter**. Use **Tab** to
add an optional brief to every new prompt. Check the expanded prompts and
folders, then confirm **Queue tasks**. Each copy starts with fresh IDs, no
approvals and no previous attempts. Isolated tasks keep their original
base and get a new branch. Dependencies refer only to the new copies.
Queueing selects the first ready task on the board. It does not start
any processes. Review and launch the ready tasks individually or as a team.

If another window changes the board, finish editing and press **R** to
refresh. Check the updated task numbers, branches and dependencies before
confirming again. Your brief stays in the review while the saved workflow
matches. If the workflow changed or disappeared, rmux clears the brief and
returns to the list, even if a replacement has the same name.

Press **Esc** to go back. **Delete** in the workflow list removes a
template after confirmation. Previously queued tasks remain on the board.

### Schedule a task or workflow

Open **Agents → Tasks** and press **L** for Schedules, then **N**.
Use **↑↓** to choose a task with its prerequisites or a saved workflow.
Each occurrence queues fresh copies for **manual launch by default**. Keep rmux open
with Agents enabled and privacy mode off for the local scheduler to run.

1. Choose **1** for weekdays at 09:00, **2** for daily at 09:00 or **3**
   for the top of each hour. Use **Tab** to edit the timing and time zone.
2. For a single run, enter a future local minute like `2030-01-02 08:30`.
   For recurring work, enter a five-field numeric cron expression such as
   `*/15 9-17 * * 1-5` for every 15 minutes from 09:00 through 17:45 on
   weekdays. Fields are minute, hour, day of month, month and weekday.
   Sunday is 0 or 7. Lists, ranges and steps are supported. When neither
   day field starts with `*`, either field can match. For example,
   `0 9 1 * 1` runs at 09:00 every Monday and on the first of every month.
   A Monday that falls on the first queues just one run.
3. Check the IANA zone, such as `America/Chicago`. It stays fixed when
   you travel. Recurring runs skip nonexistent minutes and use the first
   occurrence of a repeated minute. One-time runs require a unique time.
4. Press **Enter** to leave a field, then **Enter** to preview up to three
   dates and review every step. Use **Page Up**, **Page Down**, **Home**
   and **End** to read long prompts. Press **Esc** to edit or **Enter**
   to open the save confirmation.

If you see **Already scheduled**, press **Enter** to view the matching
schedule or **Esc** to edit the timing. This also works for paused
schedules. Opening one leaves its approvals and pause state unchanged.

rmux checks for an identical saved task or workflow snapshot with the same
timing. For example, `0 9 * * 1-5` and `00 09 * * 1,2,3,4,5` match in
the same time zone. One-time dates match by instant, even across zones.
A changed prompt or a different task ID can create a separate schedule.
Existing schedules stay intact, so check for overlapping work before saving.

When the scheduled time differs from your computer’s time, **Local**
shows the equivalent date and time on this computer, if available.
Check each date separately. The difference can change during the year.
The preview flags repeated minutes when clocks move back.

The preview shows the default model policy, directory, checkout type and
dependencies for each step. A manual launch uses the provider default and
the existing checkout or worktree base at launch time. Saving a schedule
does not pin a commit or authorize an automatic launch.

Under **Upcoming runs**, **Queue only** means this app has no automatic
launch approval for that date. **Auto-start** marks dates with approval.
The remaining approved steps show the reviewed model or provider default,
Git commit and destination worktree. Approval still depends on the launch
checks below. If the schedule differs from the approval, refresh with
**R** or revoke with **A** before reviewing again.

Schedules keep independent plain-text copies of prompts and settings in
the local board. Avoid secrets. Changing or deleting the source leaves the
schedule intact.

Use **P** to pause or resume. **Next run if resumed** shows the next eligible
time and its local equivalent when the offsets differ. Confirm the date in
the Resume dialog. If that date changes before rmux saves your choice, the
schedule stays paused. Review the new date and press **P** again. Resuming
skips paused times and keeps future tasks on manual launch. If a one-time
run passed while paused, create a new schedule for a future time.

**Delete** removes the schedule and history after confirmation. Existing
tasks and terminals remain. Recreate a schedule to change its settings or
if **Check timing** appears after time-zone rules change.

Use **R** to refresh and **Enter** on a schedule to jump to its latest
remaining task. Each of up to 32 schedules keeps up to 24 events.
An unresolved catch-up offer keeps its place in history alongside
the 23 newest events, even after many skipped runs.
When rmux misses a scheduled minute, the **Missed run** card shows the
date, zone, local time when different and number of saved steps. For
workflows, **Ready first** identifies steps without prerequisites, listing
up to two names and a count of any others. Press **M** to review the
pending missed run directly from Schedules or Run history. **H** opens
the newest event. Use **←→** to browse and **Page Up/Down** to inspect
the saved prompts, providers, checkouts and dependencies. **Esc** returns
to your previous position in Schedules.

In Schedules or on the matching Run history entry, press **C** to
queue one copy for manual launch or **D** to dismiss the offer.
Both actions ask for confirmation. Dismiss keeps the history and
future dates unchanged. Only one catch-up is available per schedule.
After several missed times, rmux records the first missed minute it
observes and skips the backlog. A later missed period or full board
replaces the offer.

**Skipped · Board full** also offers one manual catch-up, even for a
one-time schedule. The card shows how many task slots are available
and how many the whole workflow needs. If there are too few, press
**B** to review Tasks. Removing a finished task requires confirmation.
Return to Schedules with **L**, refresh with **R**, then press **C**
to queue once or **D** to dismiss. If the board hits its storage limit
even with free slots, remove unused tasks or templates before retrying.
rmux checks space again when you confirm and queues all steps together.
Freeing space alone never starts a catch-up.

Use the assigned host. If automatic approval is active, wait for it to
end or revoke it with **A** in Schedules before resolving the missed run.
If a run is still open, the card shows a blocking task in place of
**Catch up**. Press **B** to open it. For workflows, rmux prioritizes
a step awaiting review, a running step or a ready prerequisite over a
dependent step. Finish the open run, then refresh with **R**.

Overlapping runs stay skipped. For new overlap entries, **Run history** shows
the first task that blocked the run and why. **Current status** shows
that task's state as of the last refresh. Press **R** to refresh,
**Enter** to open the task, **J** for a live terminal, **G** for its
worktree or **V** for changes when available. Removing the task leaves
the historical reason in place. Older entries without a task number
keep their original explanation.

#### Test a saved schedule

Select an upcoming schedule on its assigned computer and press **T**
(**Test schedule**). For a paused schedule, the test uses the next time
eligible for resume. **T** repeats the check and **Esc** returns to
Schedules. Use **Page Up/Down** to scroll through a long workflow.

The test simulates one manual run against a copy of the current board.
It checks for overlapping work and enough room for the entire run.
Steps appear in dependency order. Each shows its folder and provider.
On macOS and Linux, rmux checks for executable copies of rmuxctl and the
provider CLI without starting them. For an isolated step, the test
resolves the base commit and checks the proposed branch and worktree
destination. New tasks on the board can change those proposed names.

The test creates no tasks, branches or worktrees and grants no permission
to launch. It does not check provider sign-in, run the prompt, or validate
auto-start policy. Existing approvals and scheduled runs remain active.
Refresh Schedules if the schedule changed during the check.

#### Assign a schedule to one computer

On macOS or Linux, select a schedule, press **O** and confirm **Assign
this computer**. Only that host can queue future runs, catch up a missed
run or start the resulting tasks. Launch still requires the usual manual
or automatic approval. Check the folder and provider settings on the host.
Keep rmux running there. A paired phone can disconnect without moving
execution.

- **P** pauses future scheduling while keeping the host and existing tasks.
- **O** on an assigned schedule offers **Release host**. This pauses
  scheduling, clears the missed run option and invalidates outstanding
  approvals. Agents that have already started can continue. Steps still
  preparing cannot start. Tasks from the released assignment remain
  visible and locked against launch and retry, even if you later delete
  the schedule.
- To change computers, release the old assignment, finish or cancel its
  remaining steps and close their terminals. On the new host, open the
  same board, check the paths, press **O** to assign it, then **P** to
  resume from the next future occurrence. Review automatic launches again.

rmux records a fingerprint specific to that assignment, derived from the
system ID. A different or unavailable ID prevents launch. The assignment
relies on a trusted board and a unique system ID. It does not transfer
files or coordinate independent copies. Keep one authoritative board.
A cloned machine ID, a restored snapshot or conflicting cloud sync copies
can defeat this protection.

The board must support shared file locks and atomic replacement across
all participating hosts. In particular, do not share it between macOS and
a Linux VM via an OrbStack Mac folder. Both systems can acquire the same
lock independently. On Linux, rmux blocks assignment and changes to boards
with assigned or released schedules on a detected Mac virtiofs share.
Use the original Mac for those boards. Other shared filesystems still
require verification before relying on host assignment.

#### Find a scheduled run

In **Schedules**, press **H** for the selected schedule's history. Use
**← →** for newer and older occurrences and **↑ ↓** to select a workflow
step. **R** reloads the board while keeping the selected occurrence and
step if they are still available. **Enter** opens that step in Tasks.
If a run was skipped, history explains why.

When you open a workflow run, rmux selects the first failed step if one
exists. The progress line counts completed, failed and blocked steps.
After checking the failed or cancelled step and closing its old terminal,
press **Q** to **Requeue** just that step. The original host assignment
must still allow retries. This keeps completed steps intact and starts
nothing. Press **Enter** to open the task, then review the new launch
and branch in Tasks. Dependent steps wait for approval of the new result.

**Attempt locked** means rmux could not acquire the previous attempt's
lock. Run history hides **Q** and Tasks hides retry and delete while the
lock is held. Check other rmux windows for the task. If you see **Terminal
still open**, press **J** to inspect it. Close the terminal when ready,
then press **R** to refresh. rmux checks the lock again before making a
change.

For failed attempts, check the reason in run history, Tasks or the
Scheduled Inbox. **Time limit** includes the configured runtime.
**No result** means a scheduled terminal closed without a final result.
**Launch failed** indicates a setup problem, and **Agent error** means
the provider reported an error. These notices store a category and,
where applicable, the limit in minutes. They omit terminal output and
provider error text. The previous reason stays with a requeued task
until the new attempt starts.

If rmux quits during automatic worktree setup, open or refresh Tasks.
rmux can mark the interrupted attempt failed once its process lease is
free and setup is known to have stopped before launch. Inspect any
partial worktree before requeuing.

If the agent could already have started and rmux no longer holds the
run lock on this host, Tasks, run history and the Scheduled Inbox show
**Check result**. Press **R** to check again. The agent may still be
working. The task stays open and blocks overlapping runs until you
resolve it or a result arrives. rmux never retries that attempt automatically.

If you see **Host assignment ended**, check the original computer for
partial worktrees or a still-running agent. Open Tasks and press **R**.
Once the run lock is free, interrupted setup appears as **Setup failed**.
If the agent might have started, **Check result** stays open for your
decision. You can resolve the old task but cannot requeue it. A computer
that simply cannot read its system ID cannot take over another host's
active assignment.

From either run history or a task, **J** jumps to the live terminal for
that attempt. After the terminal closes, **G** opens its recorded Git
worktree and **V** opens Changes. These links are available for launches
that recorded a checkout. They check the folder and branch again before
opening it. **Esc** returns from Changes to Worktrees, then to the
originating run or task. A retry gets its own terminal and checkout links.

For work that needs a decision, open **Agents → Inbox** and press **5**.
The Scheduled tab lists failures first, followed by tasks awaiting review
and tasks ready to launch. It covers the local profile across windows.
Use **↑ ↓** and **Enter** to open a task. Launch, retry and approval
remain separate decisions. From the task board, **Esc** returns to
Scheduled and restores your selection. If the task left the queue,
changed status or started a new attempt, check the new selection.
Press **Enter** once to confirm it and again to open it. Privacy mode
hides the tab. Disabling previews replaces workspace names with task
numbers.

#### Scheduled task alerts

In **Settings → Agents**, turn on **Agent notifications** and **Scheduled
task alerts**, then save. Alerts are off by default. While rmux is running,
**Open Inbox** takes you to the Scheduled tab. Opening or dismissing an
alert leaves tasks unchanged.

Alerts show counts only. Existing tasks stay quiet when you enable alerts.
A ready task must remain ready for a second check (about 15 seconds) so
an automatic start has time to claim it. Privacy mode suppresses alerts.
For alerts while rmux is in the background, also enable desktop
notifications in **Settings → Notifications** and allow them in your OS.

#### Review a whole scheduled workflow

On macOS or Linux, select a multi-step schedule and press **W**. Review
the steps in launch order, including each prompt, provider, Git commit
and destination. **Tab** moves through the model fields. Leave a field
blank for that provider’s default. Choose **1**, **2** or **3** for a
15, 30 or 60 minute limit per terminal. Press **Enter** outside the fields
and confirm **Approve workflow**. Use **A** on an unapproved schedule
to review just the first ready step instead.

Approval covers one occurrence. Steps run one at a time, even when two
are ready. Review each result in Tasks, approve it and close the terminal
to let rmux launch the next step. Each worktree starts from the commit
shown during review. Dependencies control launch order. They do not
transfer files, commits or conversation history.

While a workflow is running, Schedules shows whether rmux is waiting for a
result, your review, terminal closure or the scheduled terminal slot.
**View active step** (**Enter**) opens the task holding up the workflow,
even if another task appears later on the board. If the schedule changed
since you opened it, press **R** to refresh first.

When rmux can match the selected task to a pending automatic launch, the
task board shows **Auto-start is waiting** above **Approve**. If the
terminal is already closed, approving the result can allow the next
step to start immediately. To finish review without automatic continuation,
choose **Back** in the confirmation, then open **Schedules** with **L**
and revoke auto-start on the relevant schedule before approving the task.

The first step must start during the scheduled minute. **Later steps
before** shows when permission to start further steps expires. That
cutoff is the next scheduled time or 24 hours after the start, whichever
comes first. Both dates include the local equivalent when the computer's
UTC offset differs from the schedule's. Press **A** on an approved schedule
to revoke it. A failed, cancelled, retried or edited step ends automatic
progression. Reversing a dependency edit still requires a new review.
Open **H** to find the remaining work and continue manually.
Completed steps and their worktrees stay available.

#### Approve scheduled launches

On macOS and Linux, select a future schedule and press **A**. Review the
first ready step, its prompt, provider, source commit and new worktree.
Auto-start always uses a separate Git worktree, even for a task that would
normally use an existing checkout. Uncommitted changes stay behind.
The scheduled terminal opens in a background workspace without a shell split.

Use **Tab** to enter a model ID or leave it blank for the provider default.
Use up to 128 ASCII letters, digits, dots, underscores, dashes or slashes.
The ID cannot start with a dash. Approval takes you to the first invalid
field and waits for you to correct it and approve again. The provider
determines whether a model is available to your account.
Choose **1**, **2** or **3** for a 15, 30 or 60 minute limit. Press **Enter**
outside the field and confirm **Approve once**. The limit includes time
waiting for input and time asleep. If it expires during sleep, rmux requests
a stop on its next check after wake. It checks every five seconds while the
terminal is running. If the system cannot provide a sleep-aware clock at
launch, the regular timer still runs but may miss time asleep.

While waiting for the approved time, rmux checks the board for changes
every 15 seconds or sooner if the run is due. If another instance pauses,
removes or reassigns the schedule, or rmux can no longer verify the board,
the pending approval ends. Unrelated task edits leave it active. If you
see **Refresh needed**, press **R** to reload the schedule and host before
reviewing another launch. Refreshing does not restore permission.
rmux still checks the saved schedule under the board lock at launch.

A missed start ends automatic approval for the remaining dates. For a
missed occurrence, use **C** in Schedules to queue one copy for manual
review. If rmux already created a task and its terminal, the launcher
checks the approved time again before starting the provider. If the
window has closed, the terminal explains why the agent didn't start.
Check the existing task and worktree before retrying. CLI permissions,
hooks and charges apply. rmux cannot enforce a spending limit. Only approve
trusted repositories and provider installations.

For a recurring single task, press **R** outside the model field to switch
between one launch and the next three. The option appears when rmux can
plan three separate worktrees at the same commit. Check the dates, time
zone, branch names and folders, then confirm **Approve 3 runs**. Each run
uses the same reviewed prompt, model and time limit. The approval ends
after those dates. It never renews itself.

Before the next time, approve the previous result in Tasks and close the
terminal. Keep the approved task on the board until the following launch
starts. rmux checks it again after setting up the worktree. A missed launch,
overlap, failed or retried attempt, or changed target stops the remaining
automatic launches. The schedule can still
queue tasks for manual launch. Check **H** for what happened.

**A** revokes pending approval. Keep the approving window open and settings
unchanged. Closing that window, restarting rmux or changing preferences
discards approval. Revocation leaves running terminals alone. Each profile
has one automatic terminal slot. Other steps, catch-up runs and dates outside
the approved set still require manual launch or fresh approval.

#### Claude Code and folder trust

For unattended starts, first open Claude Code in the original repository
and review its folder trust prompt. Only trust a checkout you have
inspected. Then review the schedule in rmux. Changing trust after approving
can stop the automatic start and leave the task queued for manual launch.

Claude can still request confirmation in a new worktree. Select the running
task or its history entry and press **J** to open the terminal. Check the
folder and selected option before pressing **Enter**. **No, exit** can be
selected by default. Exiting without a result records a failed attempt.
Inspect the checkout before retrying. rmux never answers a trust prompt
or retries automatically.

#### Inspect files before approving

**Provider** shows the exact executable path rmux will use. If it points
through a symbolic link, **Resolves to** shows the target. The launcher
checks the file identity again just before starting. If the file has
changed or disappeared, review the launch again. rmux won't search
`PATH` for a replacement. If the target is a version manager such as
mise, its choice of downstream executable can still vary by directory.

In either launch review, press **I** outside a model field for **Checked
files**. Use **←** and **→** to page through paths. **Esc** returns to
review. **Enter** cannot approve anything while the file list is open.

- **Host files** include the launcher, provider executable and selected
  system, user and ancestor settings, rules, hooks and skills. rmux checks
  their contents and file permissions again at launch. For Claude’s
  `.claude.json` profile, rmux ignores known startup counters, tip history,
  cache timestamps and session statistics. Changes to trust, tools, MCP
  servers, other settings or unknown fields still require review.
- **Git configuration** lists the files Git reads settings from, including
  active includes. The review shows paths only. If an included file changes,
  review again. A new branch can also activate different settings. If the
  worktree loads different files, changes their order or uses different
  contents or permissions, rmux stops before starting the provider and
  leaves the worktree for inspection. Check its settings before launching
  manually.
- **Project files** come from the reviewed commit. In the new worktree,
  rmux compares the selected provider folders, root instructions and
  `.mcp.json` with Git, including changes ignored by Git status. Changes
  to checked files stop automatic startup. Linked or special files in the
  policy scan, or a scan exceeding 1,024 files or 32 MiB, may require
  manual launch.

Press **R** in Schedules to refresh after a missed or failed start. Inspect
any worktree created before the failure. Review changes before retrying.
File checks cannot guarantee the behavior of external shims, plugin code,
remotely managed policies or changes after verification. Provider
permissions and interactive approval prompts still apply.

### Launch a team in parallel

In **Agents → Tasks**, select a ready task and press **T** to add it to
the team. Move with **↑↓**, then press **T** again on another ready task.
Press **P** to review the team. Check every prompt, provider, repository,
starting commit, destination and branch. **Esc** returns to the task list.
**Enter** opens the final confirmation. Nothing starts until you choose
**Launch team**.

Each agent gets its own workspace and Git worktree, even for tasks originally
saved without isolation. New worktrees start from committed files. Local
uncommitted edits stay in the original checkout. A task with a requested
worktree uses its chosen base and branch on the first attempt. Otherwise
rmux uses HEAD and generates a branch such as `rmux/task-3-1`. Team retries
get fresh branch names and retain the saved base. Worktrees share Git
metadata and the user's access to the machine. Review provider permissions
in each terminal.

rmux checks all assignments before starting, prepares worktrees in sequence
and lets the agents run concurrently. The board stays open. If one launch
fails, the board selects the first failed assignment from this launch.
Successful agents continue running. Check the retained worktree with
**G** or inspect its changes with **V**. Once the failed terminal has
closed, press **Enter** to requeue that task, then **Enter** again to
review the proposed branch, base and prompt. Requeue alone starts nothing.
The previous attempt’s links remain available until the new attempt starts.
A fresh worktree starts from the selected base and excludes uncommitted
changes in the old worktree.

After an interruption, reopen Tasks or press **R**. rmux marks an abandoned
team assignment **Setup failed** only if its saved state shows the provider
could not have started and its process lock is free. A worktree may exist
even when setup stopped before rmux saved the folder link. Check the
branch in Worktrees. Recovery never starts a process or deletes files.
For **Dispatched** tasks, including older records without setup information,
check the terminal and Git state before marking a task failed or trying again.

### Share updates through a team channel

Messaging starts off for each team. On macOS and Linux, press **C** in
team review to enable it. Press **I** to inspect the instructions rmux will append
to each launch prompt. Confirming the launch gives the selected agents
and child processes that inherit their environment access to a shared
local channel. Shell splits receive no grant. Use this with trusted teams
and keep credentials out of messages.

For Codex, enabling the channel adds four local tools for that launch
through the `rmux_team` MCP server. Review any tool requests in the
Codex terminal. The tools read, post, reply and wait in this team's room.
rmux leaves shell sandbox settings and saved Codex configuration alone.
Claude Code uses the channel commands through its shell. Both providers
can receive shared messages as model context. Only include information
you are comfortable sharing with every provider in the team.

Press **C** in Tasks to inspect a channel. Press **C** again to cycle
through active channels. Posts show the task number of the launch whose
grant was used. Use **↑↓** to select a member and **X** to revoke that
grant, or **Delete** to close the whole channel. Both actions require
confirmation and leave running agents alone.

**No contact yet** lists tasks whose channel grant has seen no valid read,
post, reply or wait. Check the terminal for a permission prompt or a
blocked socket before relying on a response. A task may simply be busy.
Contact can come from a child process and does not prove the agent read
a particular message or is still listening. rmux leaves provider permissions
unchanged. If the provider blocks the channel, coordinate manually.

Agents can [read, post and wait for messages](guide/automation.md#team-channels).
For example, Task 2 can ask Task 3 to check a timeout and wait up to a minute
for an explicit reply to that question. Task 3 can post other updates
without ending the wait. Replies stay visible to everyone in the channel.
A matching reply returns control to the waiting agent without sending
keystrokes. An idle agent must start another turn to read updates.

**Latest wait per member** shows who is waiting for whom and how each
member’s last wait ended. **Matched** identifies the post and sender.
Select a member with **↑↓** and press **Enter** or click **View match**.
For a specific reply request, **Enter** or **View post** opens the
original question while the member is waiting, after a timeout or if
the requested teammate is unavailable. Teammates can see outstanding
requests they can answer in the `reply_requests` list from `channel read`.

**Circular wait avoided** means the newest request would have made
teammates wait on each other. rmux returns control to the task that made
that request. Earlier waits continue. Select the flagged task and press
**Enter** to inspect the question a teammate wanted it to answer, if one
is still available. Each wait in the chain must name a specific teammate
for rmux to detect the cycle.

The reader shows the exact post, which members matched it in their latest
waits and the neighboring posts. **Direct replies** groups answers to that
post, newest first. Press **R** while inspecting a post to open its newest
direct reply, or click **Inspect** on any answer. Replies preview the
original post. Press **O** to read it in full while it is still available.
If the original expires while open, you can still inspect retained replies.
Check the answer before acting.
**M** opens the latest post. Use **←→** for older
and newer posts, **Page Up/Down** to scroll, **Home/End** to jump to the
top or bottom and **Esc** to return to the channel.

Other results flag a timeout, an unavailable teammate, missing context
or a disconnected client. **Cancelled** means the client stopped waiting.
In the Codex terminal, **Esc** interrupts the current turn, including
an active team wait. The task keeps its channel access and other teammates
can still answer. Ask Codex to read any replies before waiting again.
Use **X** on the selected member to revoke access.
Each new wait replaces the previous result. Leaving the channel removes
that member’s result. An expired match keeps its post number and sender
without retaining the message text.

rmux keeps the latest 64 posts in memory. The channel closes when all
members exit, when you switch profiles, when you disable Agents or when
you enable privacy mode. Closing it clears the retained posts. An agent
may already have copied a message into its conversation or terminal output.
Resume and retry require a new team launch to share updates again.

### Check usage for a launch

On macOS and Linux, choose **Show usage** in the agent launch form or
team review. It starts off for each launch. Press **U** with the launch form or team review focused to toggle usage.
Each participating terminal gets its own local channel. The card shows the latest reading for a single
matching agent. With previews enabled, press **Space** for the source,
units and time since the last status report. A dash means unavailable.
Context usage at 90% or above and readings at least two minutes old
appear in the warning color. On macOS and Linux, the ages of the last
status report and usage reading include time the computer spent asleep.
If rmux cannot determine the age, it shows **Age unknown**. Elapsed
session time and quiet alerts use a separate clock that counts awake
time. An old reading alone doesn't mean a task has stalled.

Press **V** on an agent and open **Summary** to compare the age of its
last status report with the latest usage reading. A status line redraw
can refresh usage numbers while the agent remains quiet. The context
bar shows only the percentage reported by Claude Code. A missing
percentage leaves the bar hidden.

- **Codex** shows input and output tokens for the most recent completed
  model request reported by the [PostModelRequest hook](https://learn.chatgpt.com/docs/hooks).
  **Request reports** counts completed callbacks received since the last
  session start. This can include subagent work. A report without token
  counts still counts as activity and shows **Tokens unavailable**.
  Only the latest request contributes token values. The hook provides
  no price or context limit. For the optional extra hook,
  preview `rmuxctl codex-hooks --usage` and review the additional
  `codex-usage` command. Put `--usage` before `--check`, `--merge` or
  `--remove` in the hook setup instructions to include that group.
  If Summary shows **No request data yet**, check `/hooks` in Codex.
  A separate app server can show terminal status without sending the
  launcher's usage or session reports. On a CLI that lists `--no-daemon`
  in `codex --help`, try `rmuxctl codex --no-daemon` in an rmux terminal
  to check local status hooks. Token counts require a launch with
  **Usage on**. To use a dedicated server for integrated launches,
  including teams, schedules and resume, start rmux with
  `RMUX_CODEX_NO_DAEMON=1` in its environment. This requires a Codex
  version supporting `--no-daemon` and leaves explicit `--remote`
  connections alone. Review the hooks for the matching rmuxctl binary.
  After resume, Codex may report its session ID only when you send
  your next prompt.
- **Claude Code** replaces the [status line](https://code.claude.com/docs/en/statusline)
  for this launch. It can report context utilization, window capacity,
  token counts and the provider's estimated session cost in USD.
  Before the first measurement, Claude may report only the window size
  and placeholder zeros. rmux leaves counts and cost unavailable then.
  Small estimates can show up to six decimal places. Context percentages
  show a second decimal when needed to preserve the reported value.
  Actual charges may differ. No global settings are edited.

The usage channel accepts numeric values only. Processes inheriting the
launch environment can report readings, so use them for orientation only.
rmux keeps the latest reading in memory and discards it on exit, disabling
Agents or enabling privacy mode. The running provider keeps its own
launch settings, including Claude's status line. Start a new launch to
enable collection again.

### Summarize work in Agents

With **All agents** selected, the **Summary** (**S**) and **Activity** (**F**) tabs share a pane in Agents.
When the pane fits beside the cards, Activity is visible by default. Press
**S** or **F** to focus a tab and **Esc** to return to the cards while
keeping the pane visible. Switching tabs preserves your snapshot and handoff.
In narrow windows the pane fills the area below the tabs. Press **Esc**
or click the selected tab again to close it and discard the snapshot.

Press **R** in Summary to refresh the snapshot or **W** to switch between this window and all windows. The
snapshot includes all live reports in that scope, even when a status filter
hides some cards. Privacy mode hides Summary.

- **Agent reports** shows counts and up to four completed task labels.
- **Changes since HEAD** checks up to 16 local directories and counts shared
  Git worktrees once. File counts include untracked files. Line totals exclude
  binary and untracked files. These changes can include edits by anyone.
- **Task board** covers all projects in the profile. Ready tasks have met
  their dependencies. Host locked tasks require a different host or a
  change in schedule ownership. Preparing means setup is still underway.
  Dispatched means rmux sent the task to an agent and does not guarantee
  the agent is still working.
- **Schedules** shows the next scheduled time on this computer, including
  the UTC offset. A scheduled time can queue work for approval. It does
  not guarantee an automatic launch. Press **L** from Summary to open
  schedules and **Esc** there to return to the task board.

**AI handoff** drafts a briefing for you to review. It does not transfer a
session or dispatch work to another agent. For collaboration, use
[team channels](#share-updates-through-a-team-channel) or queue a follow-up
task with a prerequisite.

For an optional **AI handoff**, press **A** and enter a model name for a
trusted local server supporting POST `/v1/chat/completions`. Use **Tab** to
switch fields and **Enter** to finish editing. The default address is
`127.0.0.1:11434`. Press **P** to include the displayed relative filenames
for this request. Review the destination and choose **Generate** to send.

By default the request shares only the snapshot counts, including profile-wide
task and schedule counts. Changes to the board during confirmation do not
change the snapshot. rmux excludes task labels, schedule names and times,
prompts, terminal output and diffs. The local server may retain or forward requests.
Check the draft against the snapshot. Closing the pane stops waiting for
a reply but cannot recall data already sent.

### Follow agent activity

Click **Activity** on the dashboard, in Inbox, History, Worktrees or Review.
Press **F** when the dashboard has keyboard focus. In a narrow window the
feed temporarily fills the content area. **Esc** closes a full-width feed and returns
to the previous view. The shortcut leaves text fields and launch dialogs
alone.

Use **↑↓** to select a report, **Home** or **End** to jump to the newest
or oldest, and **Enter** to open the original session if available.
When new reports arrive, Activity keeps your keyboard selection visible.
If you scroll away from the selection, Activity keeps the first report
you were reading at the top while it remains in the feed. A partially
visible report may move into full view.
Click the new report count or press **Home** with Activity focused to
return to the latest report. If the selection leaves the feed, select
another report before pressing **Enter**.

**W** switches the window scope. This window includes sessions still
reporting there. All windows can also show unavailable sessions. Opening
an earlier event takes you to the live terminal in its current state.

The feed keeps the last 128 observed status changes in memory while Agents
is enabled. It skips progress-only updates. Disabling Agents or quitting rmux clears the feed.
Saving history is optional and separate.

Privacy mode replaces program labels in the feed with Codex, Claude or
Program. Turning privacy off won't restore discarded labels on older events.
Agents cards, the agent picker and the macOS menu use numbered locations.
While the Agents dashboard is open, its sidebar also uses numbered workspaces
and hides project details and notification previews. Opening a terminal
still displays its contents. The regular workspace sidebar shows names again
when you leave Agents.

### Search agent history

History starts off. To keep local session summaries after closing a
terminal, turn on **Settings → Agents → Save agent history locally** and
save. Press **H** from the Agents cards. Search by task, agent, status,
folder or branch. Combine terms such as `checkout done`. Choose **Refresh**
to load reports received since opening History.

Press **Enter** in search to focus the results. Use **↑** and **↓** to
move across results. **Page Up/Down** jumps by 12 matches and **Home/End**
selects the first or last match. Press **Space** or click **Details** to
read the full saved summary, folder, branch and local update time with
UTC offset. Press **Space** again to collapse it.

**Enter** opens the confirmation for Hibernate or Resume when available.
**Delete** shows the session details before you confirm deletion.
**R** refreshes the list and **Tab** returns to search.

The default profile keeps up to 200 summaries in
`config.agent-history.json` beside the settings file. Each includes the
last reported status, update time, elapsed time, provider label, local
folder, branch when available, and up to 256 characters from the launch
task or reported title. These fields may contain sensitive text and are
stored in plain text. History excludes terminal output, provider transcripts
and report message bodies. A saved status describes the last report and
does not imply that an agent is still running.

**Delete** removes one summary. **Clear all** removes the entire archive,
including sessions outside your search. The button shows the total when
you filter. Both actions require confirmation. If a newer report changes
the selected summary or the archive you chose to clear, rmux keeps the
new data and asks you to review the refreshed list.

History refreshes in other windows of the same app after deletion.
Each window keeps its search and the selected session if it still matches.
If that session is removed, the next match or the last remaining one is
selected with its details collapsed.
In a separate rmux process, use **R** to refresh. Active sessions can
report again. Privacy mode immediately
hides history and pauses recording. Disabling history leaves existing data
on disk. Clear it before disabling if you want to remove it.

### Resume a saved conversation

On macOS and Linux, enable **Save agent history locally** and **Remember
provider session IDs** under **Settings → Agents** and save. Both start
off. Launch Codex or Claude Code from Agents. Recovery requires a supported
session ID and local session file reported by the provider's SessionStart
hook. Older history entries and arbitrary shell sessions cannot be recovered
this way.

Open **Agents → History**, select **Resume** and verify the folder, branch
and session ID before confirming. Close any copies running outside rmux,
including manually started CLIs, or on another machine. When another
rmux window or process on this account holds the session, Resume stops
before launching. Close the original session and wait for its terminal
to finish before retrying. Use Hibernate in the rmux process that
owns the terminal.

With recovery enabled, rmux coordinates tracked sessions through an empty
file at `~/.local/state/rmux/provider-sessions.lock`. Leave it in place
while rmux is running. The file contains no session IDs or messages.

A new workspace opens the saved conversation using
[Codex resume](https://developers.openai.com/codex/cli/reference/) or
[Claude Code resume](https://code.claude.com/docs/en/cli-reference).
The original task is never submitted again. Terminal scrollback, unsent
input and running processes are outside the saved conversation.

Recovery adds the provider session ID, local paths, checkout details and
filesystem identifiers to the same plain-text history file. rmux checks
file metadata without reading the conversation. A missing or replaced
session file, project folder, Git directory or shared worktree repository
blocks recovery. A plain folder must still be a plain folder. In Git,
commits can advance on the recorded branch. A detached checkout must
still point to the full saved commit. Changing branches after closing
the session requires restoring the recorded branch before resuming.

While confirming Resume or Hibernate in History, changing profiles,
turning on privacy mode or disabling history or recovery cancels the
pending action. If you restore the setting, start again from History. Resume checks the
record and checkout again after preparing the launch command.

Older records without checkout identity remain searchable. Open those
conversations directly in the provider. **Delete** removes the rmux
record only. Disabling recovery hides the action and leaves existing
records on disk.

### Hibernate a completed agent

With conversation recovery enabled, open **Agents → History** and choose
**Refresh** after the provider reports **Done**. The latest completed turn
of a recoverable local launch offers **Hibernate**. Review the folder,
branch and session ID. **Cancel** keeps the process running.

Confirming stops the agent and its terminal jobs. Check for background
jobs first. The exited pane stays open for scrollback. The **Hibernated**
entry offers **Resume** once shutdown finishes. Recovery depends on the
provider keeping the conversation available. It cannot recover a draft or
restart a background job.

After confirmation, rmux checks the saved record, local session file and
live terminal again. It also checks whether your account can run both
rmuxctl and the provider. If the turn has changed, there is
new input, or output arrives during confirmation, inspect the terminal
and refresh History. An agent that is working, idle, awaiting approval or
reporting an error cannot be hibernated.

### Spot quiet agents

In **Settings → Agents → Quiet agent alert**, choose a timeout and save.
The default is **Off**. Use the arrow keys to change the interval or
Backspace to reset it. You can set any whole number of minutes from 1
to 1440 in `agents_stall_minutes` in Settings JSON.

A terminal with one **Working** report moves to **Needs attention** with
a **Quiet** badge after the interval passes without a status report,
terminal progress change or new usage activity. Checks run every ten
seconds. Only usage from the matching provider counts. A completed
Codex request counts even when it omits token totals. Claude status line
redraws, missing fields, changes to capacity alone and ordinary terminal
output don't reset the timer. A long-running task can still be
healthy. rmux leaves the process and the provider's state unchanged.

Open the terminal from the Inbox or use the next-attention shortcut.
Press **S** in the Inbox to snooze just that request for 15 minutes.
Check **Snoozed** or the selected agent’s **Summary** for the time left.
On macOS and Linux the 15 minutes include sleep when the system clock
that tracks suspend is available. Quiet alerts count awake time only.
New progress clears the quiet flag and snooze. The sidebar, Mission Control
and macOS menu bar keep showing live attention status during snooze.

Each quiet period generates at most one notice. Turn off **Agent
notifications** to keep only the live indicators. OS banners also require
native notifications. Privacy mode and disabling Agents turn off monitoring.
If you snooze the request or progress resumes before rmux dispatches a
quiet alert, rmux skips the banner. Clicking a stale quiet alert no longer
opens the terminal. Existing notices remain in notification history.

### Triage requests

Press **I** in Agents. Choose **1** Needs attention, **2** Completed,
**3** Snoozed or **4** Review. **5** opens Scheduled when a saved task
board is available. **Tab** cycles filters. Use **↑↓** to select a report.
**Enter** opens its terminal. If the selection changed while you were
reading, press **Enter** to confirm the new selection first.

- In Needs attention, **S** snoozes a request for 15 minutes. In
  Snoozed, **S** restores the request immediately.
- In Completed, **R** queues the selected report for review. In Review,
  **R** marks it reviewed and returns it to Completed. This only organizes
  the Inbox. Task board approval is separate.

These choices clear when the report changes or the terminal closes.
**Esc** returns to the cards.

## Notifications and diagnostics

Unread markers help identify background terminals that need attention. Open the
notification panel to read, copy, acknowledge, or dismiss messages. Desktop
notification banners can be enabled in Settings.

**Show Listening Ports** lists local ports and can open a selected service in your
external browser. **Terminal Memory** shows diagnostic snapshots. Error banners
can be dismissed; they do not imply that a failed action succeeded.

[Notifications →](guide/notifications.md) · [Ports and diagnostics →](guide/diagnostics.md)

## Help and feedback

Use **Help → rmux User Guide** to open this guide, or **Help → Keyboard
Shortcuts…** to search the commands and keys available in your current context.
The command palette also includes **Open User Guide**, **Report an Issue…**,
and **Open rmux Website**, including in the browser demo. If your browser blocks
a new tab, the demo shows a link you can open directly; Escape or Close returns
to the demo.

**Report an Issue…** opens a new GitHub issue for you to fill in. Include your
rmux version, operating system, and the steps that reproduce the problem.
Screenshots help with layout issues. The command does not upload logs or terminal
contents; review anything you choose to attach for private information.

## More detailed guides

| Topic | What you’ll find |
| --- | --- |
| [VS Code workflow](guide/vscode.md) | Open project workspaces with Cmd+Shift+C and switch back to your editor |
| [Workspaces and panes](guide/workspaces.md) | Groups, transfers, tab pickers, resizing, and close behavior |
| [Terminal and clipboard](guide/terminal.md) | Search, copy mode, buffers, selection, and input limits |
| [Files and Markdown](guide/files.md) | Directory browsing, previews, and external editors |
| [Settings](guide/settings.md) | Themes, configuration keys, custom commands, and shortcuts |
| [Shell integration](guide/shells.md) | Shell selection, startup behavior, and prompt navigation |
| [SSH](guide/remote.md) | Hosts, authentication, and saved destinations |
| [Sessions and recovery](guide/sessions.md) | Layout files, presets, and crash checkpoints |
| [Notifications](guide/notifications.md) | Unread activity, messages, and shell notifications |
| [Diagnostics](guide/diagnostics.md) | Ports, memory, and error messages |
| [CLI and automation](guide/automation.md) | `rmuxctl`, socket setup, commands, and RPC examples |
| [Experimental browser](guide/browser.md) | Source-build-only Find, Inspector, and navigation controls |

For development status, see the [roadmap](roadmap.md) and [progress log](progress.md).
Report problems in [GitHub Issues](https://github.com/rmuxapp/rmux/issues).

## Codex status and notifications

On macOS and Linux, use `rmuxctl codex` to launch the interactive Codex CLI
with status reporting. This integration is opt-in. It requires an installed
`codex` on PATH, an rmux terminal, and a Codex version that supports
[command hooks and hook review](https://learn.chatgpt.com/docs/hooks).
No rmux automation socket is needed.

1. Run `rmuxctl codex-hooks` from the installation you plan to keep. Review
   the printed JSON. Each command should point to that copy of `rmuxctl`
   with the single argument `codex-hook`. The command writes no files.
2. Add the reviewed entries to `$CODEX_HOME/hooks.json` (normally
   `~/.codex/hooks.json`). For a new file, use the complete JSON. For an
   existing file, use the merge preview below. Review the result and save
   it with your editor, keeping a backup of the original.
3. Start `rmuxctl codex` and open `/hooks` in Codex. Review the source and
   commands before trusting them. Relaunch to pick up session-start status.
   If your organization disables local hooks, the launcher cannot enable them.

To inspect an **existing** file, use these commands. The first checks for
the eight generated groups. It prints event names under `present`, `missing`
and `conflicts` and exits 1 if there are missing or conflicting entries. This
only checks that file, not whether Codex has trusted or enabled the hooks.

```sh
hooks="${CODEX_HOME:-$HOME/.codex}/hooks.json"
rmuxctl codex-hooks --check "$hooks"
rmuxctl codex-hooks --merge "$hooks"
```

The merge preview prints the **full file**, including your existing commands.
Keep the output private and never redirect it over the input file. Repeated
merges preserve matching groups. If you have duplicates or customized
registrations, review them before merging. Use `--remove` in place of `--merge`
to preview removal of exact matches for this copy of rmuxctl. The previews
reformat JSON and can reorder object keys. They preserve array order and
reject duplicate keys, non-integer numbers and files over 1 MiB. All three
options also accept `-` for standard input. None writes to your settings.

Look for **Codex · Working** when you submit a prompt, **Approval** when a
permission request arrives, **Done** when a turn stops and **Idle** after an
interrupt. Use **Next Agent Needing Attention** to visit the pane. Check the
actual Codex prompt before acting. Reports follow the latest delivered hook
and can lag or miss transitions, including when another hook resolves a
request. Once a prompt establishes a Codex turn ID, rmux ignores reports
tagged with a different turn until the next prompt. An interrupt also
suppresses later reports tagged with that interrupted turn. Reports without
a turn ID are tracked by session alone. rmux sends no approval decision or
prompt text back to Codex.

Arguments such as `rmuxctl codex resume` pass through to Codex. The launcher
uses a temporary directory to receive fixed event labels and clears its status
on exit. A standalone `codex` outside the launcher has no reporting directory,
so the registered commands exit silently. Set `RMUX_CODEX_INTEGRATION=0` to
disable reporting for a launch. To remove the integration, remove only the
`rmuxctl codex-hook` groups you added and restart Codex. If you move rmuxctl,
replace those groups with freshly generated entries and review them again.

## Claude Code status and notifications

In a new local rmux shell, change into your project and run `claude`.
With Agents enabled, the session appears on the dashboard when it reports
status, even if you skipped **New agent**. rmux's shell integration adds
session-local Claude hooks that show **Claude · Working**, **Approval**, **Done**,
or **Error** in the tab and workspace sidebar. Completion and approval requests
also appear in rmux's notification history. Idle sessions remain labeled Claude.
When Claude reports an MCP form or URL request, rmux shows **Question**.
Use **Next Agent Needing Attention** in the command palette to find pending
requests. With socket automation enabled, you can also [watch blocked and
failed panes](guide/automation.md#find-agents-that-need-attention) from a shell.

Existing aliases and functions are preserved; use `rmuxctl claude` explicitly if
one of those overrides the automatic integration.

Claude must already be installed and available on PATH. rmux does not modify
Claude's settings files, prompts, or permissions, and does not need the automation
socket for these hooks. The hooks use Claude's documented [lifecycle events](https://code.claude.com/docs/en/hooks).
Hooks read up to 16 MiB of JSON per event and skip unrelated fields such
as prompts and tool output. Malformed or oversized events are ignored, so
a report may lag until the next update. Hooks publish empty markers in a
temporary directory for this launch, accessible only to your user on Unix. The
launcher uses fixed labels and a session identifier hash to discard updates
from other sessions after a replacement. Markers contain no prompt, tool
arguments or notification body. If the directory disappears, the agent keeps
running without status updates. Session-local settings merge with existing hooks. If you pass `--settings`
yourself, rmux leaves the invocation unchanged. Print mode (`-p` / `--print`) and
redirected output also pass through without terminal status escapes.

Set `RMUX_CLAUDE_INTEGRATION=0` to disable this integration. Shell integration
must be enabled for the automatic `claude` function; `command claude` bypasses it.
Automatic setup applies to local sessions. Shell wrappers are not installed on
SSH hosts.

Workspace status badges also include generic program status and terminal progress
reports, even when an application supplies no name. They summarize all live tabs
and panes, remain visible in compact-sidebar mode, and prioritize blocked or
error states before ongoing work. A `+N` suffix indicates additional reports.
Exited terminals and cleared reports do not leave stale workspace badges.
