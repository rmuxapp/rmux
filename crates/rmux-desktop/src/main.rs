use gpui::{prelude::*, *};
use rmux_terminal::{Color, CursorShape, Frame, Scroll, session::Session};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
mod app_menu;
mod agent_history;
mod agent_resume;
mod agent_tasks;
mod agent_usage;
mod agent_stall;
mod agent_channel;
mod agent_remote;
mod continuous_clock;
#[cfg(unix)]
mod agent_check_guard;
mod native_quit;
mod updater;
mod attention;
mod cell_metrics;
mod icons;
#[cfg(unix)]
mod file_drop;
mod file_browser;
mod markdown_preview;
mod external_editor;
mod terminal_link;
mod open_project;
mod shell_history;
mod background_command;
mod terminal_search;
#[cfg(unix)]
mod image_paste;
mod git_context;
mod pull_request;
mod git_watch;
mod clipboard;
#[cfg(target_os = "macos")]
mod file_clipboard;
mod notifications;
mod native_notifications;
mod automation;
mod events;
#[cfg(unix)]
mod socket_transport;
mod close_policy;
use cell_metrics::CellMetrics;
use close_policy::{ClosePolicy, PromptGate, ReportedWork};
mod command_palette;
mod palette_view;
mod composition;
mod preedit_view;
mod control_hint;
mod scrollbar_view;
mod diagnostics;
mod memory_view;
mod settings_view;
mod settings_search;
mod settings_editor;
mod dialog;
mod shortcuts;
mod keycap;
mod shortcut_label;
use rmux_core::focus_trail;
mod process_metrics;
mod ports;
mod process_tree;
mod ports_view;
mod copy_mode;
mod copy_buffers;
mod drag_item;
mod edit_history;
mod find_bar;
mod find_presentation;
use rmux_core::layout;
use rmux_core::palette_match;
mod pane_view;
mod pane_presentation;
mod preferences;
mod theme_file;
use preferences::Preferences;
mod restore;
mod recovery;
mod row_cache;
mod row_host;
mod cursor_view;
mod pane_shortcuts;
mod pane_actions;
mod workspace_actions;
mod tab_actions;
mod terminal_actions;
mod workspace_shortcuts;
mod tab_presentation;
mod chrome_style;
mod sidebar_presentation;
mod metadata_presets;
mod workspace_menu_view;
mod sidebar_interaction;
mod workspace_presentation;
mod list_navigation;
mod menu_navigation;
mod snapshot;
mod startup;
mod ssh;
mod status_view;
mod workspace_status;
#[cfg(all(target_os = "macos", feature = "browser"))]
mod browser_window;
mod text_field;
mod text_layout;
mod terminal_menu;
use pane_view::{TabEmpty, TabView};
mod split_view;
mod split_interaction;
mod split_presentation;
mod window_view;

mod window_geometry;
mod workspace_groups;
use layout::{Axis as SplitAxis, PaneTree};

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetTerminalFont { family: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct ConnectSsh { destination: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetTerminalMemorySort { sort: memory_view::Sort }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetDefaultFont { family: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct PasteNamedBuffer { name: String, revision: u64, surface_id: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct DeleteNamedBuffer { name: String, revision: u64 }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct RenameNamedBuffer { name: String, revision: u64 }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CopyNamedBuffer { name: String, revision: u64 }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct BrowseDirectory { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct EnterDirectory { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct NewWorkspaceInDirectory { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CopyLocalPath { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct RevealLocalPath { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct PreviewLocalFile { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct EditLocalFile { path: std::path::PathBuf, line: Option<u32>, column: Option<u32> }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct PreviewHexFile { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct PreviewMarkdownFile { path: std::path::PathBuf }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct PreviewLinkedMarkdown { path: std::path::PathBuf, fragment: String }



#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CopyPreviewLine { text: String, source_line: Option<u32>, markdown: Option<markdown_preview::Kind>, spans: Vec<markdown_preview::Span>, links: Arc<[SharedString]> }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CopyPreviewText { text: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SearchTerminalOutput { query: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CheckForUpdates;

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct AdjustSetting { key: String, delta: i32 }
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct ResetSetting { key: String }
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct ApplySettingEditor;

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct CancelSettingEditor;

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct BrowseSettingPath;

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetSettingDraft { value: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectSetting { key: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetTerminalTheme { theme: preferences::TerminalTheme }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct RunCustomCommand { name: String }

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct OpenLayoutPreset { name: String }


#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SendShortcutText { text: String }


#[derive(Default)]
struct Shutdowns {
    handles: Vec<rmux_terminal::session::ShutdownHandle>,
    quitting: bool,
    quit_prompt: bool,
}

fn register_shutdown(handle: rmux_terminal::session::ShutdownHandle, cx: &mut App) {
    cx.global_mut::<Shutdowns>().handles.push(handle.clone());
    // Completion closes the reaper channel. Waiting retains no terminal/PTY and
    // schedules no timer; prune even when no further tabs are ever created.
    cx.spawn(async move |cx| {
        handle.wait().await;
        if handle.has_history_sink() { handle.wait_output_drained().await; }
        let _ = cx.update(|cx| {
            let handles = &mut cx.global_mut::<Shutdowns>().handles;
            handles.retain(|handle| !handle.is_finished() || (handle.has_history_sink() && !handle.is_output_drained()));
            if handles.is_empty() {
                *handles = Vec::new();
            }
        });
    }).detach();
}

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct MoveWorkspaceToGroup {
    group: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectWorkspaceNumber {
    number: usize,
}
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectPaneNumber {
    number: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SelectTabNumber {
    number: usize,
}
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetWorkspaceColor {
    color: Option<u32>,
}
#[derive(Clone, Debug, Default, PartialEq, Action)]
#[action(namespace = rmux, no_json)]
struct SetWorkspaceIcon {
    icon: Option<String>,
}
use metadata_presets::{WORKSPACE_ICONS, WORKSPACE_COLORS};
impl Global for Shutdowns {}
fn checkpoint_before_quit(cx: &mut App) -> Option<Task<anyhow::Result<()>>> {
    if cx.global::<Shutdowns>().quitting { return None; }
    recovery::checkpoint(cx)
}
fn capture_session(cx: &mut App) -> anyhow::Result<snapshot::SessionSnapshot> {
    let target = cx.active_window().and_then(|handle| handle.downcast::<window_view::WorkspaceWindow>())
        .or_else(|| cx.windows().into_iter().find_map(|handle| handle.downcast::<window_view::WorkspaceWindow>()));
    match target {
        Some(handle) => handle.update(cx, |view, window, cx| view.session_snapshot(window, cx)).and_then(|result| result),
        None => Ok(snapshot::SessionSnapshot { version: snapshot::VERSION, active_window: None, windows: Vec::new() }),
    }
}
struct InitialDirectory(Option<std::path::PathBuf>);
impl Global for InitialDirectory {}
struct InitialCommand(Option<(Session, Option<String>)>);
impl Global for InitialCommand {}

fn request_quit(cx: &mut App) {
    if cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt {
        return;
    }
    let windows: Vec<_> = cx
        .windows()
        .into_iter()
        .filter_map(|window| window.downcast::<window_view::WorkspaceWindow>())
        .collect();
    let active_work = windows.iter().any(|window| {
        window
            .read(cx)
            .is_ok_and(|root| root.should_confirm_close(cx))
    });
    if !active_work {
        quit_after_cleanup(cx);
        return;
    }
    let target = cx
        .active_window()
        .and_then(|window| window.downcast::<window_view::WorkspaceWindow>())
        .or_else(|| windows.first().copied());
    let Some(target) = target else { return };
    let Some(permit) = cx.global::<PromptGate>().acquire() else {
        return;
    };
    let detail = format!("Quit across {} {}? This stops all owned terminal processes and discards their output history.", windows.len(), if windows.len() == 1 { "window" } else { "windows" });
    let mut reports = ReportedWork::default();
    for window in &windows {
        if let Ok(root) = window.read(cx) { root.include_close_reports(&mut reports, cx); }
    }
    let detail = reports.detail(detail);
    let answer = target.update(cx, |_, window, cx| {
        window.activate_window();
        window.prompt(PromptLevel::Warning, "Quit rmux?", Some(&detail), &["Cancel", "Quit rmux"], cx)
    });
    let Ok(answer) = answer else { return };
    cx.global_mut::<Shutdowns>().quit_prompt = true;
    cx.spawn(async move |cx| {
        let confirmed = matches!(answer.await, Ok(1));
        drop(permit);
        let _ = cx.update(|cx| {
            cx.global_mut::<Shutdowns>().quit_prompt = false;
            if confirmed {
                quit_after_cleanup(cx);
            } else {
                native_quit::cancel();
            }
        });
    })
    .detach();
}

fn begin_shutdown(cx: &mut App) -> Option<Vec<rmux_terminal::session::ShutdownHandle>> {
    let registry = cx.global_mut::<Shutdowns>();
    if registry.quitting {
        return None;
    }
    registry.quitting = true;
    let handles = std::mem::take(&mut registry.handles);
    for handle in &handles {
        if let Err(error) = handle.request() {
            eprintln!("shell shutdown: {error}");
        }
    }
    Some(handles)
}

fn quit_after_cleanup(cx: &mut App) {
    let history_worker = shell_history::worker();
    let executor = cx.background_executor().clone();
    let checkpoint = checkpoint_before_quit(cx);
    let Some(handles) = begin_shutdown(cx) else { return; };
    let timeout = cx
        .background_executor()
        .timer(std::time::Duration::from_secs(3));
    cx.spawn(async move |cx| {
        let finished = futures_lite::future::race(
            async move {
                if let Some(checkpoint) = checkpoint {
                    if let Err(error) = checkpoint.await { eprintln!("rmux: save session: {error:#}"); }
                }
                for handle in handles {
                    handle.wait().await;
                    if handle.has_history_sink() { handle.wait_output_drained().await; }
                }
                agent_history::flush().await;
                if let Some(worker) = history_worker {
                    if let Err(error) = executor.spawn(async move { worker.flush() }).await {
                        eprintln!("rmux: final history save failed: {error:#}");
                    }
                }
                true
            },
            async move {
                timeout.await;
                false
            },
        )
        .await;
        if !finished {
            eprintln!("session checkpoint or shell shutdown exceeded three-second deadline");
        }
        let _ = cx.update(|cx| { native_quit::approve(); cx.quit(); });
    })
    .detach();
}

const FONT_FAMILY: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

actions!(
    rmux,
    [
        Quit,
        IncreaseFontSize,
        DecreaseFontSize,
        ResetFontSize,
        UseConfiguredFont,
        ShowFontPicker,
        ShowDefaultFontPicker,
        ShowCommandPalette,
        ShowKeyboardShortcuts,
        OpenUserGuide,
        ReportIssue,
        OpenWebsite,
        NewWindow,
        MinimizeWindow,
        ToggleFullScreen,
        CloseWindow,
        CloseWorkspace,
        Split,
        SplitBelow,
        SplitLeft,
        SplitAbove,
        TogglePaneZoom,
        EqualizePanes,
        ResizePaneLeft,
        ResizePaneRight,
        ResizePaneUp,
        ResizePaneDown,
        SwapPaneNext,
        SwapPaneLeft,
        SwapPaneRight,
        SwapPaneUp,
        SwapPaneDown,
        BreakTabRight,
        BreakTabBelow,
        BreakTabLeft,
        BreakTabAbove,
        MovePaneToNewTab,
        MoveTabNextWorkspace,
        DetachTab,
        DetachWorkspace,
        MoveWorkspaceToNextWindow,
        ShowWorkspaceWindowPicker,
        ShowWorkspaceMergePicker,
        NewWorkspace,
        CancelNewWorkspace,
        RefreshTerminalMemory,
        CloseTerminalMemory,
        CopyTerminalMemory,
        CycleTerminalMemorySort,
        ShowTerminalMemorySort,
        NewWorkspaceGroup,
        UseCurrentDirectoryForGroup,
        ResetGroupDirectory,
        GroupCurrentWorkspace,
        GroupSelectedWorkspaces,
        RenameWorkspaceGroup,
        EditGroupColor,
        EditGroupIcon,
        UngroupWorkspaces,
        CloseWorkspaceGroup,
        ToggleGroupPin,
        RemoveWorkspaceFromGroup,
        SetGroupAnchor,
        RenameWorkspace,
        EditWorkspaceDescription,
        EditWorkspaceIcon,
        EditWorkspaceColor,
        SaveLayout,
        SaveSession,
        OpenSession,
        ShowLayoutPresetPicker,
        ShowCustomCommandPicker,
        CancelRestore,
        OpenLayout,
        ReloadSettings,
        RevertAppearanceSettings,
        UndoSettingsSave,
        ToggleSettings,
        SaveAppearanceSettings,
        OpenSettingsFile,
        ImportTerminalTheme,
        NextWorkspace,
        LastWorkspace,
        LastTerminal,
        FocusBack,
        FocusForward,
        RenameTab,
        RenameTerminal,
        ToggleWorkspacePin,
        NextUnreadTerminal,
        ToggleMissionControl,
        ToggleAgentDashboard,
        ShowAgents,
        NextAgentAttention,
        MarkAllRead,
        ToggleNotifications,
        DismissAllNotifications,
        RefreshGitContext,
        RefreshPullRequest,
        CancelPullRequest,
        OpenPullRequest,
        ToggleProgramStatus,
        ShowListeningPorts,
        CloseListeningPorts,
        PreviousWorkspace,
        MoveWorkspaceUp,
        MoveWorkspaceDown,
        ToggleSidebar,
        NewTab,
        NewLocalTab,
        CancelNewTab,
        CancelSplit,
        NextTab,
        ShowTabPicker,
        ShowTabMenu,
        ShowWorkspaceMenu,
        PreviousTab,
        MoveTabLeft,
        MoveTabRight,
        Paste,
        CancelQueuedPaste,
        CopySelection,
        EnterCopyMode,
        ShowBufferPicker,
        ShowDeleteBufferPicker,
        ShowRenameBufferPicker,
        ShowCopyBufferPicker,
        BrowseTerminalFiles,
        OpenTextPreview,
        CancelFileLoading,
        ShowTerminalSearch,
        ShowSshConnection,
        ShowSshHosts,
        CopySearchExcerpt,
        TogglePreviewWrap,
        ScrollPreviewLeft,
        ScrollPreviewRight,
        ScrollPreviewUp,
        ScrollPreviewDown,
        OpenPreviewLink,
        NextPreviewLink,
        PreviousPreviewLink,
        RefreshFilePreview,
        RefreshFileBrowser,
        FileBrowserParent,
        FileBrowserLocation,
        PreviewDirectory,
        SwitchPreviewMode,
        ToggleMarkdownPreview,
        EditSelectedFile,
        OpenFolder,
        NewBrowserWindow,
        FileBrowserBack,
        PreviewBack,
        PreviewForward,
        FileBrowserForward,
        ShowTerminalMenu,
        CopySelectionWithLineBreaks,
        CopyWorkingDirectory,
        RevealWorkingDirectory,
        ClearScrollback,
        ClearToStart,
        PreviousPrompt,
        NextPrompt,
        LastPrompt,
        MoveToLineStart,
        MoveToLineEnd,
        DeleteToLineStart,
        ScrollToTop,
        ScrollToBottom,
        Find,
        FindOlder,
        FindNewer,
        EditorSelectAll,
        EditorCut,
        EditorUndo,
        EditorRedo,
        ClosePane,
        CloseOtherTabs,
        CloseTabsToRight,
        CloseFinishedTabs,
        NextPane,
        FocusLeft,
        FocusRight,
        FocusUp,
        FocusDown,
        PreviousPane,
        DumpRenderMetrics
    ]
);

struct TerminalView {
    event_lifetime: events::SurfaceLifetime,
    font_family: SharedString,
    default_font_family: SharedString,
    default_font_size: f32,
    measured_font_size: Option<f32>,
    cells: CellMetrics,
    find: Option<Entity<find_bar::FindBar>>,
    find_navigation_pending: bool,
    last_find_query: String,
    find_history: find_bar::QueryHistory,
    selecting: bool,
    selection_pointer: Option<(Point<Pixels>, bool)>,
    selection_scroll: Option<Task<()>>,
    clipboard_task: Option<Task<()>>,
    #[cfg(unix)]
    image_paste_task: Option<Task<()>>,
    #[cfg(unix)]
    pasted_images: Vec<image_paste::Prepared>,
    directory_task: Option<Task<()>>,
    directory_generation: Arc<AtomicU64>,
    rendered_paste_pending: bool,
    terminal_menu: Option<terminal_menu::Menu>,
    terminal_menu_blur: Option<Subscription>,
    title: String,
    custom_title: Option<String>,
    tab_color: Option<u32>,
    saved_ssh_destination: Option<String>,
    title_revision: u64,
    directory_revision: u64,
    directory_label: Option<String>,
    remote_directory_label: Option<String>,
    snapshot_directory: Option<std::path::PathBuf>,
    git_branch: Option<String>,
    pull_request: Option<pull_request::PullRequest>,
    pull_request_status: Option<String>,
    pull_request_task: Option<Task<()>>,
    git_loading: bool,
    git_watch_path: Option<std::path::PathBuf>,
    git_watch_task: Option<Task<()>>,
    git_refresh_pending: bool,
    bell_revision: u64,
    notifications: notifications::History,
    engine_notification_revision: u64,
    progress: Option<rmux_terminal::Progress>,
    agent_capture: Option<agent_resume::Capture>,
    agent_usage: Option<agent_usage::Monitor>,
    stall: agent_stall::Watch,
    agent_last_report: Option<agent_usage::ReportTime>,
    agent_history: agent_history::Session,
    agent_task: Option<String>,
    task_run: Option<Arc<agent_tasks::Run>>,
    team_membership: Option<agent_channel::Membership>,
    agent_review: bool,
    // A new turn resets its timer and history, but the same running agent
    // can stay mounted in Agent View across many turns.
    agent_generation: u64,
    agent_started: std::time::Instant,
    agent_elapsed: Option<std::time::Duration>,
    agent_directory: Option<std::path::PathBuf>,
    agent_snooze: Option<agent_stall::Snooze>,
    program_status: Option<rmux_terminal::program_status::Summary>,
    program_status_revision: u64,
    status_details: Option<Vec<rmux_terminal::program_status::Record>>,
    status_load: Option<Task<()>>,
    status_ui: Option<status_view::State>,
    ports: ports_view::State,
    copy_mode: Option<Entity<copy_mode::CopyMode>>,
    hidden_line_input: bool,
    link_hover: Option<(u64, rmux_terminal::HoverLink)>,
    link_hover_cell: Option<(u64, u16, u32)>,
    attention: attention::Attention,
    session: Session,
    applied_colors: Option<[Option<Color>; 3]>,
    applied_palette: Option<[Color; 256]>,
    focus: FocusHandle,
    frame: Frame,
    composition: composition::Composition,
    last_bounds: Bounds<Pixels>,
    error: Option<String>,
    process_exit: Option<String>,
    _updates: Task<()>,
    cursor_blink_timer: Option<Task<()>>,
    cursor_blink_hidden: bool,
    render_hold_timer: Option<Task<()>>,
    compression_task: Option<Task<()>>,
    compression_activity: std::time::Instant,
    row_cache: row_cache::RowCache,
    render_snapshot_released: bool,
    cursor_cache: row_cache::CursorCache,
    scroll_remainder: f32,
    scrollbar_drag: Option<scrollbar_view::Drag>,
    mouse_button: Option<MouseButton>,
    metrics: Option<diagnostics::Metrics>,
    pressed_keys: rmux_core::keyboard::PressedKeys,
    input_focused: bool,
    _focus_subscriptions: Vec<Subscription>,
}
struct PreparedTerminal {
    session: Session,
    frame: Frame,
    colors: [Option<Color>; 3],
    palette: Option<[Color; 256]>,
    applied_colors: Option<[Option<Color>; 3]>,
    applied_palette: Option<[Color; 256]>,
    color_error: Option<String>,
}
struct TabMetadataChanged;
impl EventEmitter<TabMetadataChanged> for TerminalView {}
fn agent_focus_continues(
    previous: &rmux_terminal::program_status::Record,
    next: &rmux_terminal::program_status::Record,
) -> bool {
    if previous.id == next.id && previous.app == next.app {
        return true;
    }
    // Codex reports the same turn natively and via launch-scoped hooks.
    let codex = |r: &rmux_terminal::program_status::Record| {
        matches!((r.id.as_str(), r.app.as_str()), ("", "codex") | ("rmux-codex", "Codex"))
    };
    codex(previous) && codex(next)
}

impl TerminalView {
    fn send_shortcut_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.focus.is_focused(window) || !self.composition.text.is_empty() || self.copy_mode.is_some() || self.find.is_some() || self.ports.visible
            || cx.global::<PromptGate>().is_active() || cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt { return; }
        self.input(text.as_bytes(), cx);
    }

    /// Closing ownership must stop the process even if GPUI retains a rendered
    /// entity or event callback until a later frame. Transfers never call this.
    fn request_process_close(&self) {
        self.event_lifetime.close();
        if let Err(error) = self.session.shutdown_handle().request() {
            eprintln!("terminal close: {error}");
        }
    }
    fn refresh_input_mode(&mut self, cx: &mut Context<Self>) {
        let hidden = self.input_focused && self.session.local_input_mode()
            .is_some_and(|mode| mode.canonical && !mode.echo);
        if self.hidden_line_input != hidden { self.hidden_line_input = hidden; cx.notify(); }
    }

    fn clear_pull_request(&mut self) {
        self.pull_request_task = None;
        self.pull_request = None;
        self.pull_request_status = None;
    }
    fn clear_pull_request_error(&mut self) {
        if self.error.as_deref().is_some_and(|error| error.starts_with("Pull request:")) { self.error = None; }
    }
    fn cancel_pull_request(&mut self, cx: &mut Context<Self>) {
        if self.pull_request_task.take().is_none() { return; }
        self.clear_pull_request_error();
        self.pull_request_status = Some("PR lookup canceled".into());
        cx.emit(TabMetadataChanged); cx.notify();
    }
    fn refresh_pull_request(&mut self, cx: &mut Context<Self>) {
        if self.pull_request_task.is_some() { return; }
        self.clear_pull_request_error();
        if self.session.remote_destination().is_some() {
            self.error = Some("Pull request: lookup is available for local terminals only".into()); cx.notify(); return;
        }
        let Some((directory, branch)) = self.snapshot_directory.clone().zip(self.git_branch.clone())
            .filter(|(_, branch)| !branch.starts_with("detached ")) else {
                self.error = Some("Pull request: no local Git branch is available; refresh the Git branch first".into()); cx.notify(); return;
            };
        self.pull_request = None;
        self.pull_request_status = Some("Looking up PR…".into());
        cx.emit(TabMetadataChanged); cx.notify();
        let executor = cx.background_executor().clone();
        self.pull_request_task = Some(cx.spawn(async move |entity, cx| {
            let lookup_directory = directory.clone(); let lookup_branch = branch.clone();
            let result = executor.spawn(async move { pull_request::lookup(&lookup_directory, &lookup_branch).await }).await;
            let _ = entity.update(cx, |this, cx| {
                this.pull_request_task = None;
                if this.snapshot_directory.as_ref() != Some(&directory) || this.git_branch.as_ref() != Some(&branch) { return; }
                match result {
                    Ok(Some(pr)) => { this.pull_request = Some(pr); this.pull_request_status = None; },
                    Ok(None) => { this.pull_request_status = Some("No PR found".into()); },
                    Err(error) => { this.pull_request_status = Some(if error.is::<pull_request::Ambiguous>() { "Multiple matching PRs" } else { "PR unavailable" }.into()); this.error = Some(format!("Pull request: {error:#}")); },
                }
                cx.emit(TabMetadataChanged); cx.notify();
            });
        }));
    }
    fn refresh_git_context(&mut self, cx: &mut Context<Self>) {
        if self.git_loading { self.git_refresh_pending = true; return; }
        let directory = self.snapshot_directory.clone();
        self.git_loading = true;
        let watched = self.git_watch_path.clone();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |entity, cx| {
            let path = directory.clone();
            let (branch, watch_path, subscription) = executor.spawn(async move {
                let git_dir = path.as_deref().and_then(git_context::git_directory);
                let subscription = if git_dir != watched { git_dir.as_deref().and_then(git_watch::subscribe) } else { None };
                // Subscribe before reading, so a checkout during discovery cannot be missed.
                let branch = git_dir.as_deref().and_then(git_context::branch_at);
                (branch, git_dir, subscription)
            }).await;
            let _ = entity.update(cx, |this, cx| {
                this.git_loading = false;
                if this.snapshot_directory == directory && this.git_watch_path != watch_path {
                    this.git_watch_task = None;
                    this.git_watch_path = subscription.as_ref().and(watch_path);
                    if let Some(subscription) = subscription {
                        this.git_watch_task = Some(cx.spawn(async move |entity, cx| {
                            while subscription.changed().await.is_ok() {
                                if entity.update(cx, |this, cx| this.refresh_git_context(cx)).is_err() { break; }
                            }
                        }));
                    }
                }
                if this.snapshot_directory == directory && this.git_branch != branch {
                    this.clear_pull_request();
                    this.git_branch = branch;
                    this.fill_history_branch(cx);
                    cx.emit(TabMetadataChanged); cx.notify();
                }
                if std::mem::take(&mut this.git_refresh_pending) { this.refresh_git_context(cx); }
            });
        }).detach();
    }
    fn has_active_work(&self) -> bool {
        self.session.has_active_work()
    }
    fn set_agent_status(
        &mut self,
        revision: u64,
        status: Option<rmux_terminal::program_status::Summary>,
    ) {
        use rmux_terminal::program_status::State;
        if let Some(next) = &status {
            let previous = self.program_status.as_ref().map(|s| &s.record);
            let same_agent = previous.is_some_and(|p| agent_focus_continues(p, &next.record));
            if !same_agent {
                self.agent_generation = revision;
            }
            // Idle is the launch placeholder. Update its History row
            // in place, but start measuring work at the first prompt.
            let new_turn = next.record.state == State::Working
                && previous.is_some_and(|p| matches!(p.state, State::Done | State::Error));
            if !same_agent || new_turn {
                self.agent_history = agent_history::Session::default();
            }
            if !same_agent || new_turn || (next.record.state == State::Working
                && previous.is_some_and(|p| p.state == State::Idle))
            {
                self.agent_started = std::time::Instant::now();
                self.agent_elapsed = None;
            }
            if matches!(next.record.state, State::Done | State::Error) {
                self.agent_elapsed.get_or_insert(self.agent_started.elapsed());
            } else {
                self.agent_elapsed = None;
            }
        }
        self.agent_review = false;
        self.agent_snooze = None;
        self.agent_last_report = status.as_ref().map(|_| agent_usage::ReportTime::now());
        self.program_status = status;
        self.program_status_revision = revision;
    }

    fn store_notification(&mut self, title: String, body: String, cx: &mut Context<Self>) -> u64 {
        self.store_notice(title, body, None, cx)
    }
    fn store_notice(&mut self, title: String, body: String, quiet_since: Option<std::time::Instant>, cx: &mut Context<Self>) -> u64 {
        let revision = self.notifications.push(title, body, !self.input_focused);
        events::publish("notification.received", cx.entity_id(), Some(revision), cx);
        if !self.input_focused {
            self.attention.notify();
            native_notifications::enqueue(revision, quiet_since, cx);
        }
        revision
    }
    fn dismiss_notification(&mut self, revision: u64, cx: &mut Context<Self>) {
        if self.notifications.dismiss(revision) {
            events::publish("notification.dismissed", cx.entity_id(), Some(revision), cx);
            if !self.notifications.unread() { self.attention.dismiss_notification(); }
            cx.emit(TabMetadataChanged);
            cx.notify();
        }
    }
    fn mark_notification_read(&mut self, revision: u64, cx: &mut Context<Self>) {
        if self.notifications.mark_one_read(revision) {
            events::publish("notification.read", cx.entity_id(), Some(revision), cx);
            if !self.notifications.unread() { self.attention.dismiss_notification(); }
            cx.emit(TabMetadataChanged);
            cx.notify();
        }
    }
    fn set_font_size(&mut self, value: f32, cx: &mut Context<Self>) {
        self.set_font(value, self.font_family.clone(), cx);
    }
    fn set_font(&mut self, value: f32, family: SharedString, cx: &mut Context<Self>) {
        let next = CellMetrics::new(value);
        if next.font_size != self.cells.font_size || family != self.font_family {
            self.cells = next;
            self.font_family = family;
            self.measured_font_size = None;
            self.scroll_remainder = 0.;
            self.selection_scroll = None;
            self.selection_pointer = None;
            self.selecting = false;
            // Persistent font metadata must reach pane/workspace observers.
            // Observing every terminal repaint would checkpoint output frames.
            cx.emit(TabMetadataChanged);
            cx.notify();
        }
    }
    fn window_focus(
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> (FocusHandle, Vec<Subscription>) {
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |view, window, cx| {
            view.set_input_focus(false, window, cx);
        });
        let focus_in = cx.on_focus(&focus, window, |view, window, cx| {
            view.set_input_focus(window.is_window_active(), window, cx);
        });
        let activation = cx.observe_window_activation(window, |view, window, cx| {
            view.set_input_focus(
                window.is_window_active() && view.focus.is_focused(window),
                window, cx,
            );
            cx.emit(TabMetadataChanged);
        });
        let pane_focus_in = cx.on_focus_in(&focus, window, |_, _, cx| cx.emit(TabMetadataChanged));
        let pane_focus_out =
            cx.on_focus_out(&focus, window, |_, _, _, cx| cx.emit(TabMetadataChanged));
        let saved_agents = cx.observe_global::<preferences::AppearanceBaseline>(|view, cx| view.refresh_stall(cx));
        let preferences = cx.observe_global::<Preferences>(|view, cx| {
            if !agent_usage::allowed(cx) {view.agent_usage=None;}
            view.refresh_stall(cx);
            let settings = cx.global::<Preferences>();
            if settings.font_size != view.default_font_size || settings.font_family.as_str() != view.default_font_family.as_ref() {
                let (size, family) = preferences::updated_font(view.cells.font_size, &view.font_family,
                    view.default_font_size, &view.default_font_family, settings);
                view.default_font_size = settings.font_size;
                view.default_font_family = settings.font_family.clone().into();
                view.set_font(size, family.into(), cx);
            }
            let colors = cx.global::<Preferences>().terminal_colors();
            if view.applied_colors != Some(colors) {
                match view.session.set_default_colors(colors) {
                    Ok(()) => view.applied_colors = Some(colors),
                    Err(error) => view.error = Some(error.to_string()),
                }
            }
            let palette = cx.global::<Preferences>().effective_palette();
            if view.applied_palette != palette {
                match view.session.set_palette(palette) {
                    Ok(()) => view.applied_palette = palette,
                    Err(error) => view.error = Some(error.to_string()),
                }
            }
            cx.notify();
        });
        (
            focus,
            vec![blur, focus_in, activation, pane_focus_in, pane_focus_out, preferences, saved_agents],
        )
    }
    fn rebind_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        events::publish("surface.location_invalidated", cx.entity_id(), None, cx);
        self.clear_link_hover(cx);
        self.set_input_focus(false, window, cx);
        self.terminal_menu = None;
        self.terminal_menu_blur = None;
        self.ports = Default::default();
        self.copy_mode = None;
        // Pointer coordinates and wheel accumulation belong to the old window,
        // even when its terminal was already unfocused.
        self.mouse_button = None;
        self.selecting = false;
        self.selection_scroll = None;
        self.selection_pointer = None;
        self.scroll_remainder = 0.;
        self._focus_subscriptions.clear();
        let (focus, subscriptions) = Self::window_focus(window, cx);
        self.focus = focus;
        self._focus_subscriptions = subscriptions;
        self.dismiss_find(cx);
        self.composition = composition::Composition::default();
        self.last_bounds = Bounds::default();
        self.row_cache = row_cache::RowCache::default();
        self.cursor_cache = row_cache::CursorCache::default();
        cx.notify();
    }
    fn prepare(session: Session, colors: [Option<Color>; 3], palette: Option<[Color; 256]>) -> Result<PreparedTerminal> {
        let color_error = session.set_default_colors(colors).err().map(|error| error.to_string());
        let applied_colors = color_error.is_none().then_some(colors);
        let palette_error = session.set_palette(palette).err();
        let applied_palette = if palette_error.is_none() { palette } else { None };
        let color_error = color_error.or_else(|| palette_error.map(|error| error.to_string()));
        let frame = session.frame()?;
        Ok(PreparedTerminal { session, frame, colors, palette, applied_colors, applied_palette, color_error })
    }
    fn new(session: Session, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = cx.global::<Preferences>();
        let prepared = Self::prepare(session, settings.terminal_colors(), settings.effective_palette())
            .expect("initial terminal frame");
        Self::from_prepared(prepared, window, cx)
    }
    fn from_prepared(prepared: PreparedTerminal, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let PreparedTerminal { session, frame, applied_colors, applied_palette, color_error, .. } = prepared;
        let event_lifetime = cx.global::<events::Journal>().surface(cx.entity_id());
        let snapshot_directory = session.initial_directory().map(std::path::Path::to_path_buf);
        register_shutdown(session.shutdown_handle(), cx);
        let (focus, subscriptions) = Self::window_focus(window, cx);
        let updates = session.updates.clone();
        let task = cx.spawn(async move |entity, cx| {
            let mut retry = false;
            loop {
                if retry { cx.background_executor().timer(std::time::Duration::from_millis(8)).await; }
                else if updates.recv().await.is_err() { break; }
                match entity
                    .update(cx, |view, cx| {
                        if !retry && let Some(metrics) = &mut view.metrics { metrics.notifications += 1; }
                        if view.process_exit.is_none() {
                            if let Some(status) = view.session.exit_status() {
                                view.process_exit = Some(status);
                                view.refresh_stall(cx);
                                view.team_membership = None;
                                view.agent_usage = None;
                                if view.agent_capture.is_some() {
                                    let shutdown = view.session.shutdown_handle();
                                    cx.spawn(async move |terminal, cx| {
                                        shutdown.wait_output_drained().await;
                                        let _ = terminal.update(cx, |view, _| {
                                            if let Some(capture) = &mut view.agent_capture {
                                                capture.release();
                                            }
                                        });
                                    }).detach();
                                }
                                if view.session.should_close_on_exit() {
                                    let terminal = cx.entity_id();
                                    let shutdown = view.session.shutdown_handle();
                                    cx.spawn(async move |_, cx| {
                                        shutdown.wait_output_drained().await;
                                        let _ = cx.update(|cx| window_view::close_exited_terminal(terminal, cx));
                                    }).detach();
                                }
                                events::publish("surface.exited", cx.entity_id(), None, cx);
                                cx.emit(TabMetadataChanged);
                                cx.notify();
                            }
                        }
                        if !retry { view.refresh_input_mode(cx); }
                        if view.rendered_paste_pending != view.session.paste_pending() { cx.notify(); }
                        if let Some(error) = view.session.take_input_error() {
                            view.error = Some(error);
                            cx.notify();
                        }
                        let Some(metadata) = view.session.try_metadata_since(
                            view.title_revision,
                            view.directory_revision,
                            view.engine_notification_revision,
                            view.program_status_revision,
                            view.status_details.is_some(),
                        ) else {
                            if let Some(metrics) = &mut view.metrics { metrics.metadata_busy += 1; }
                            return false;
                        };
                        let mut metadata_changed = false;
                        let mut directory_changed = false;
                        let status_changed = metadata.program_status.is_some();
                        if let Some((revision, status)) = metadata.program_status {
                            use rmux_terminal::program_status::State;
                            if !view.input_focused
                                && status.as_ref().is_some_and(|status| {
                                    matches!(
                                        status.record.state,
                                        State::Blocked | State::Error | State::Done
                                    )
                                })
                            {
                                view.attention.status();
                            }
                            view.set_agent_status(revision, status);
                            view.refresh_stall(cx);
                            events::publish("surface.status_changed", cx.entity_id(), None, cx);
                            if let Some(records) = metadata.program_status_records { view.status_details = Some(records); view.status_load = None; }
                            metadata_changed = true;
                        }
                        if view.progress != metadata.progress {
                            view.progress = metadata.progress;
                            if view.program_status.is_some() { view.agent_progress(cx); }
                            events::publish("surface.progress_changed", cx.entity_id(), None, cx);
                            metadata_changed = true;
                        }
                        for notification in metadata.notifications {
                            view.engine_notification_revision = notification.revision;
                            let visible = notification.visibility == rmux_terminal::NotificationVisibility::Invisible
                                && window_view::terminal_is_visible(cx.entity_id(), cx);
                            let settings = cx.global::<Preferences>();
                            if settings.agents_enabled && !settings.agents_notifications
                                && matches!(notification.title.as_str(), "Claude" | "Codex")
                                && matches!(notification.body.as_str(), "Approval needed" | "Input needed" | "Waiting for input" | "Response ready" | "Agent encountered an error")
                                && view.program_status.as_ref().is_some_and(|summary| matches!(summary.record.id.as_str(), "rmux-claude" | "rmux-codex")) { continue; }
                            if notification.visibility.allows(view.input_focused, visible) {
                                view.store_notification(notification.title.clone(), notification.body.clone(), cx);
                                metadata_changed = true;
                            }
                        }
                        if metadata.bell_revision != view.bell_revision {
                            view.bell_revision = metadata.bell_revision;
                            events::publish("surface.bell", cx.entity_id(), None, cx);
                            if !view.input_focused {
                                view.attention.bell();
                                metadata_changed = true;
                            }
                        }
                        if let Ok(Some((revision, title))) = metadata.title {
                            view.title_revision = revision;
                            if title != view.title {
                                view.title = title;
                                events::publish("surface.title_changed", cx.entity_id(), None, cx);
                                metadata_changed = true;
                            }
                        }
                        if let Ok(Some((revision, directory))) = metadata.directory {
                            view.directory_revision = revision;
                            // Revision zero means no OSC directory report yet.
                            // Preserve the explicit launch directory until then;
                            // later remote/cleared reports must clear that fallback.
                            if (revision != 0 || directory.is_some()) && view.snapshot_directory != directory {
                                view.snapshot_directory = directory.clone();
                                directory_changed = true;
                                view.clear_pull_request();
                                view.git_branch = None;
                                metadata_changed = true;
                            }
                            let label = directory.map(|path| {
                                path.to_string_lossy()
                                    .chars()
                                    .filter(|c| !c.is_control())
                                    .collect::<String>()
                            });
                            if view.directory_label != label {
                                view.directory_label = label;
                                directory_changed = true;
                                metadata_changed = true;
                            }
                            view.refresh_git_context(cx);
                        }
                        if let Ok(Some((revision, directory))) = metadata.remote_directory {
                            view.directory_revision = revision;
                            if view.remote_directory_label != directory {
                                view.remote_directory_label = directory;
                                directory_changed = true;
                                metadata_changed = true;
                            }
                        }
                        if status_changed {
                            window_view::record_agent_activity(view,cx);
                            view.record_agent_history(cx);
                            view.record_task_result(cx);
                        }
                        if directory_changed {
                            events::publish("surface.directory_changed", cx.entity_id(), None, cx);
                        }
                        if metadata_changed {
                            cx.emit(TabMetadataChanged);
                        }
                        view.request_output_render_with_delay(metadata.render_delay, cx);
                        if let Some(find) = &view.find {
                            find.read(cx).worker.refresh();
                        }
                        true
                    }) {
                    Ok(handled) => retry = !handled,
                    Err(_) => break,
                }
            }
        });
        Self {
            event_lifetime,
            cells: CellMetrics::new(cx.global::<Preferences>().font_size),
            font_family: cx.global::<Preferences>().font_family.clone().into(),
            default_font_family: cx.global::<Preferences>().font_family.clone().into(),
            default_font_size: cx.global::<Preferences>().font_size,
            measured_font_size: None,
            find: None,
            find_navigation_pending: false,
            last_find_query: String::new(),
            find_history: Default::default(),
            selecting: false,
            selection_pointer: None,
            selection_scroll: None,
            clipboard_task: None,
            #[cfg(unix)]
            image_paste_task: None,
            #[cfg(unix)]
            pasted_images: Vec::new(),
            directory_task: None,
            directory_generation: Default::default(),
            rendered_paste_pending: false,
            terminal_menu: None,
            terminal_menu_blur: None,
            title: String::new(),
            custom_title: None,
            tab_color: None,
            saved_ssh_destination: None,
            title_revision: u64::MAX,
            directory_revision: u64::MAX,
            directory_label: None,
            remote_directory_label: None,
            snapshot_directory,
            git_branch: None,
            pull_request: None,
            pull_request_status: None,
            pull_request_task: None,
            git_loading: false,
            git_watch_path: None,
            git_watch_task: None,
            git_refresh_pending: false,
            bell_revision: 0,
            notifications: Default::default(),
            engine_notification_revision: 0,
            progress: None,
            agent_capture: None,
            agent_usage: None,
            stall: Default::default(),
            agent_last_report: None,
            agent_history: agent_history::Session::default(),
            agent_task: None,
            task_run: None,
            team_membership: None,
            agent_review: false,
            agent_generation: 0,
            agent_started: std::time::Instant::now(),
            agent_elapsed: None,
            agent_directory: None,
            agent_snooze: None,
            program_status: None,
            program_status_revision: 0,
            status_details: None,
            status_load: None,
            status_ui: None,
            ports: Default::default(),
            copy_mode: None,
            hidden_line_input: false,
            link_hover: None,
            link_hover_cell: None,
            attention: attention::Attention::default(),
            input_focused: false,
            _focus_subscriptions: subscriptions,
            pressed_keys: Default::default(),
            metrics: diagnostics::Metrics::enabled(),
            mouse_button: None,
            scroll_remainder: 0.,
            scrollbar_drag: None,
            row_cache: row_cache::RowCache::default(),
            render_snapshot_released: false,
            cursor_cache: row_cache::CursorCache::default(),
            session,
            applied_colors,
            applied_palette,
            focus,
            frame,
            composition: composition::Composition::default(),
            last_bounds: Bounds::default(),
            error: color_error,
            process_exit: None,
            _updates: task,
            cursor_blink_timer: None,
            cursor_blink_hidden: false,
            render_hold_timer: None,
            compression_task: None,
            compression_activity: std::time::Instant::now(),
        }
    }
    fn schedule_compression(&mut self, cx: &mut Context<Self>) {
        self.compression_activity = std::time::Instant::now();
        if self.input_focused || self.find.is_some() || self.compression_task.is_some() {
            return;
        }
        let compressor = self.session.compressor();
        let cancellation = compressor.cancel_on_drop();
        let executor = cx.background_executor().clone();
        self.compression_task = Some(cx.spawn(async move |entity, cx| {
            let _cancellation = cancellation;
            use rmux_terminal::compression::Step;
            let idle = std::time::Duration::from_secs(2);
            let mut delay = idle;
            let mut token = None;
            loop {
                executor.timer(delay).await;
                let ready = entity.update(cx, |view, _| {
                    if view.input_focused || view.find.is_some() {
                        None
                    } else {
                        Some(idle.saturating_sub(view.compression_activity.elapsed()))
                    }
                });
                let Ok(Some(remaining)) = ready else {
                    break;
                };
                if !remaining.is_zero() {
                    delay = remaining;
                    continue;
                }
                let worker = compressor.clone();
                match executor.spawn(async move { worker.step(token) }).await {
                    Ok(Step::Activity(next)) => {
                        token = Some(next);
                        delay = idle;
                    }
                    Ok(Step::Busy) => delay = std::time::Duration::from_millis(50),
                    Ok(Step::Pending) => delay = std::time::Duration::from_millis(16),
                    Ok(Step::Gone | Step::Complete) | Err(_) => break,
                }
            }
            let _ = entity.update(cx, |view, cx| {
                view.compression_task = None;
                // Output can arrive between the last background step and this
                // callback. Preserve that wakeup without polling after completion.
                if view.compression_activity.elapsed() < idle {
                    view.schedule_compression(cx);
                }
            });
        }));
    }
    fn has_render_cache(&self) -> bool {
        !self.render_snapshot_released || !self.row_cache.is_empty()
    }
    fn release_render_cache(&mut self) {
        if let Some(metrics) = &mut self.metrics { metrics.snapshot_recovery.hide(); }
        if !self.render_snapshot_released {
            if let Some(metrics) = &mut self.metrics { metrics.snapshot_releases.record(&self.frame); }
            row_cache::release_frame_cells(&mut self.frame);
            self.render_snapshot_released = true;
        }
        self.cursor_cache = row_cache::CursorCache::default();
        let released = self.row_cache.release();
        if released > 0
            && let Some(metrics) = &mut self.metrics
        {
            metrics.cache_releases += 1;
            metrics.rows_released += released as u64;
        }
    }
    fn request_output_render(&mut self, cx: &mut Context<Self>) {
        let delay = self.session.try_render_delay().unwrap_or(Some(std::time::Duration::from_millis(8)));
        self.request_output_render_with_delay(delay, cx);
    }
    fn request_output_render_with_delay(&mut self, delay: Option<std::time::Duration>, cx: &mut Context<Self>) {
        self.schedule_compression(cx);
        // Inactive tabs/workspaces and zoom-hidden panes release their snapshot.
        // Their parents redraw on selection, and prepaint then takes a fresh
        // frame (requesting another frame if the parser is busy). Pure output
        // need not invalidate a view that cannot currently display it. Metadata,
        // notifications, errors and process exits retain their independent updates.
        if self.render_snapshot_released {
            self.render_hold_timer = None;
            if let Some(metrics) = &mut self.metrics { metrics.hidden_output_invalidations_skipped += 1; }
            return;
        }
        if let Some(delay) = delay {
            if self.render_hold_timer.is_none() {
                let timer = cx.background_executor().timer(delay);
                self.render_hold_timer = Some(cx.spawn(async move |entity, cx| {
                    timer.await;
                    let _ = entity.update(cx, |view, cx| {
                        view.render_hold_timer = None;
                        view.request_output_render(cx);
                    });
                }));
            }
        } else {
            self.render_hold_timer = None;
            cx.notify();
        }
    }
    fn acknowledge_attention(&mut self, cx: &mut Context<Self>) {
        if self.attention.any() {
            self.attention.acknowledge();
            if self.notifications.unread() { events::publish("notification.all_read", cx.entity_id(), None, cx); }
            self.notifications.mark_read();
            cx.emit(TabMetadataChanged);
            cx.notify();
        }
    }
    fn set_input_focus(&mut self, focused: bool, window: &Window, cx: &mut Context<Self>) {
        if focused {
            self.compression_task = None;
        }
        if focused { self.acknowledge_attention(cx); }
        if self.input_focused == focused {
            return;
        }
        self.cursor_blink_timer = None;
        self.cursor_blink_hidden = false;
        self.input_focused = focused;
        events::publish("surface.focus_changed", cx.entity_id(), None, cx);
        self.refresh_input_mode(cx);
        if !focused {
            self.schedule_compression(cx);
        }
        cx.emit(TabMetadataChanged);
        if !focused {
            self.mouse_button = None;
            self.selecting = false;
            self.selection_scroll = None;
            self.selection_pointer = None;
        }
        // Retain held keys on queue rejection. Focus gain also retries cleanup
        // left over from a rejected focus loss, before reporting focus gained.
        let session = &self.session;
        let inspecting = focused && window.root::<window_view::WorkspaceWindow>().flatten()
            .is_some_and(|root| root.read(cx).inspecting_terminal(cx.entity_id()));
        if let Err(error) = self.pressed_keys.try_release_all(|releases| {
            if inspecting { session.queue_inspector_focus(releases) }
            else { session.queue_focus_with_releases(focused, releases) }
        }) {
            self.error = Some(error.to_string());
        }
        // The writer wakes the existing nonblocking metadata observer after
        // acknowledging status; avoid a synchronous parser read during focus.
        cx.notify();
    }
    fn toggle_status_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.status_details.is_some() {
            self.close_status_details(window, cx);
            return;
        }
        let focus = cx.focus_handle();
        focus.focus(window);
        self.status_ui = Some(status_view::State { focus, selected: None, scroll: ScrollHandle::new() });
        if let Some(records) = self.session.try_program_status_records() {
            self.status_details = Some(records);
        } else {
            self.status_details = Some(Vec::new());
            self.status_load = Some(cx.spawn(async move |entity, cx| {
                loop {
                    cx.background_executor().timer(std::time::Duration::from_millis(8)).await;
                    let done = entity.update(cx, |view, cx| {
                        if view.status_details.is_none() { return true; }
                        let Some(records) = view.session.try_program_status_records() else { return false; };
                        view.status_details = Some(records);
                        view.status_load = None;
                        cx.notify();
                        true
                    });
                    if !matches!(done, Ok(false)) { break; }
                }
            }));
        }
        cx.notify();
    }
    fn image_paste_pending(&self) -> bool {
        #[cfg(unix)]
        { self.image_paste_task.is_some() }
        #[cfg(not(unix))]
        { false }
    }
    fn cancel_image_preparation(&mut self, cx: &mut Context<Self>) {
        #[cfg(unix)]
        if self.image_paste_task.take().is_some() { cx.notify(); }
        #[cfg(not(unix))]
        let _ = cx;
    }
    fn cancel_paste(&mut self, cx: &mut Context<Self>) {
        self.cancel_image_preparation(cx);
        self.session.cancel_queued_paste();
        cx.notify();
    }
    fn input(&mut self, bytes: &[u8], cx: &mut Context<Self>) {
        self.cursor_blink_timer = None;
        self.cursor_blink_hidden = false;
        cx.notify();
        self.cancel_image_preparation(cx);
        self.refresh_input_mode(cx);
        if let Err(error) = self.session.input(bytes) {
            self.error = Some(error.to_string());
            cx.notify();
        } else if self.frame.scrollback_offset > 0 {
            cx.notify();
        }
    }
    fn scroll(&mut self, scroll: Scroll, cx: &mut Context<Self>) {
        if let Err(error) = self.session.scroll(scroll) {
            self.error = Some(error.to_string());
        }
        cx.notify();
    }
    fn mouse_event(
        &mut self,
        action: rmux_terminal::mouse::Action,
        button: Option<rmux_terminal::mouse::Button>,
        position: Point<Pixels>,
        modifiers: Modifiers,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let scale = window.scale_factor();
        let position = position - self.last_bounds.origin;
        let event = rmux_terminal::mouse::Event {
            action,
            button,
            x: (f32::from(position.x) * scale).max(0.),
            y: (f32::from(position.y) * scale).max(0.),
            width: (f32::from(self.last_bounds.size.width) * scale)
                .round()
                .max(1.) as u32,
            height: (f32::from(self.last_bounds.size.height) * scale)
                .round()
                .max(1.) as u32,
            cell_width: self.cells.width * scale,
            cell_height: self.cells.height * scale,
            pressed: self.mouse_button.is_some(),
            modifiers: rmux_terminal::keyboard::Modifiers {
                shift: modifiers.shift,
                control: modifiers.control,
                alt: modifiers.alt,
            },
        };
        match self.session.queue_mouse(event) {
            Ok(reported) => reported,
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                true
            }
        }
    }
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_link_hover(cx);
        self.focus.focus(window);
        if event.button == MouseButton::Left {
            if let Some(drag) = scrollbar_view::begin_drag(self.last_bounds,&self.frame,event.position) {
                self.selecting = false;
                self.selection_scroll = None;
                self.selection_pointer = None;
                self.scrollbar_drag = Some(drag);
                if let Some(scroll) = drag.target(self.last_bounds,&self.frame,event.position) { self.scroll(scroll,cx); }
                cx.stop_propagation();
                return;
            }
        }
        if !self.last_bounds.contains(&event.position) {
            cx.stop_propagation();
            return;
        }
        let open_link = if cfg!(target_os = "macos") {
            event.modifiers.platform
        } else {
            event.modifiers.control
        };
        if event.button == MouseButton::Left
            && open_link
            && self.last_bounds.contains(&event.position)
        {
            let position = event.position - self.last_bounds.origin;
            let column = (f32::from(position.x) / self.cells.width) as u16;
            let row = (f32::from(position.y) / self.cells.height) as u32;
            match self.session.hyperlink_at(column, row, self.frame.revision) {
                Ok(Some(uri)) => {
                    self.open_terminal_link(&uri, window, cx);
                    self.mouse_button = None;
                    cx.stop_propagation();
                    return;
                }
                Ok(None) => {}
                Err(error) => {
                    self.error = Some(error.to_string());
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
            }
        }
        self.mouse_button = Some(event.button);
        if !event.modifiers.shift
            && self.mouse_event(
                rmux_terminal::mouse::Action::Press,
                terminal_button(event.button),
                event.position,
                event.modifiers,
                window,
                cx,
            )
        {
            cx.stop_propagation();
        } else {
            self.mouse_button = None;
            if event.button == MouseButton::Right {
                self.show_terminal_menu(event.position, window, cx);
                cx.stop_propagation();
            } else if event.button == MouseButton::Left {
                self.selecting = true;
                self.select(
                    rmux_terminal::selection::Action::Press,
                    event.position,
                    event.modifiers.alt,
                    event.click_count as usize,
                    cx,
                );
                cx.stop_propagation();
            }
        }
    }
    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left {
            if let Some(drag) = self.scrollbar_drag.take() {
                if let Some(scroll) = drag.target(self.last_bounds,&self.frame,event.position) { self.scroll(scroll,cx); }
                cx.stop_propagation();
                return;
            }
        }
        if self.selecting && event.button == MouseButton::Left {
            self.selecting = false;
            self.selection_scroll = None;
            self.selection_pointer = None;
            self.select(
                rmux_terminal::selection::Action::Release,
                event.position,
                event.modifiers.alt,
                1,
                cx,
            );
            if cx.global::<Preferences>().copy_on_select {
                self.copy(&CopySelection, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if self.mouse_button != Some(event.button) {
            return;
        }
        self.mouse_button = None;
        self.mouse_event(
            rmux_terminal::mouse::Action::Release,
            terminal_button(event.button),
            event.position,
            event.modifiers,
            window,
            cx,
        );
        cx.stop_propagation();
    }
    fn clear_link_hover(&mut self, cx: &mut Context<Self>) {
        self.link_hover_cell = None;
        if self.link_hover.take().is_some() { cx.notify(); }
    }
    fn local_link_file(&self, uri: &str) -> Result<terminal_link::Location, terminal_link::LinkError> {
        terminal_link::resolve_local_target(uri, self.snapshot_directory.as_deref(), self.session.remote_destination().is_some() || self.remote_directory_label.is_some())
    }
    fn open_terminal_link(&mut self, uri: &str, window: &mut Window, cx: &mut Context<Self>) {
        if openable_uri(uri) { cx.open_url(uri); }
        else { match self.local_link_file(uri) {
            Ok(location) => window.dispatch_action(Box::new(EditLocalFile { path: location.path, line: location.line, column: location.column }), cx),
            Err(error) => { self.error = Some(error.message().into()); cx.notify(); }
        } }
    }
    fn update_link_hover(&mut self, position: Point<Pixels>, modifiers: Modifiers, cx: &mut Context<Self>) {
        let modifier = if cfg!(target_os = "macos") { modifiers.platform } else { modifiers.control };
        if !modifier || self.selecting || self.mouse_button.is_some() || self.copy_mode.is_some()
            || self.find.is_some() || self.ports.visible || self.terminal_menu.is_some()
            || cx.global::<PromptGate>().is_active() || !self.last_bounds.contains(&position) {
            self.clear_link_hover(cx);
            return;
        }
        let point = position - self.last_bounds.origin;
        let cell = (self.frame.revision, (f32::from(point.x) / self.cells.width) as u16, (f32::from(point.y) / self.cells.height) as u32);
        if self.link_hover_cell == Some(cell) { return; }
        // A busy parser leaves the cell uncached so the next motion can retry.
        let uri = match self.session.hover_link_at(cell.1, cell.2, cell.0) {
            Ok(uri) => { self.link_hover_cell = Some(cell); uri },
            Err(_) => { self.clear_link_hover(cx); return; },
        };
        let next = uri.map(|uri| (cell.0, uri));
        if next != self.link_hover { self.link_hover = next; cx.notify(); }
    }
    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(drag) = self.scrollbar_drag {
            if event.dragging() {
                if let Some(scroll) = drag.target(self.last_bounds,&self.frame,event.position) { self.scroll(scroll,cx); }
                cx.stop_propagation();
            } else { self.scrollbar_drag = None; }
            return;
        }
        self.update_link_hover(event.position, event.modifiers, cx);
        if self.selecting {
            if event.dragging() {
                self.select(
                    rmux_terminal::selection::Action::Drag,
                    event.position,
                    event.modifiers.alt,
                    1,
                    cx,
                );
                cx.stop_propagation();
            } else {
                self.selecting = false;
                self.selection_scroll = None;
                self.selection_pointer = None;
            }
            return;
        }
        if event.modifiers.shift {
            return;
        }
        if self.mouse_button.is_none() && !self.last_bounds.contains(&event.position) {
            return;
        }
        self.mouse_event(
            rmux_terminal::mouse::Action::Motion,
            self.mouse_button.and_then(terminal_button),
            event.position,
            event.modifiers,
            window,
            cx,
        );
    }
    fn wheel(&mut self, event: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let lines = rmux_core::scroll::wheel_lines(&mut self.scroll_remainder,
            f32::from(event.delta.pixel_delta(px(self.cells.height)).y), self.cells.height);
        if lines != 0 {
            let button = if lines < 0 {
                rmux_terminal::mouse::Button::WheelUp
            } else {
                rmux_terminal::mouse::Button::WheelDown
            };
            if !event.modifiers.shift
                && self.mouse_event(
                    rmux_terminal::mouse::Action::Press,
                    Some(button),
                    event.position,
                    event.modifiers,
                    window,
                    cx,
                )
            {
                for _ in 1..lines.unsigned_abs() {
                    self.mouse_event(
                        rmux_terminal::mouse::Action::Press,
                        Some(button),
                        event.position,
                        event.modifiers,
                        window,
                        cx,
                    );
                }
            } else {
                self.scroll(Scroll::Lines(lines), cx);
            }
        }
        cx.stop_propagation();
    }
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if !self.focus.is_focused(window) {
            return;
        }
        if !self.composition.text.is_empty() {
            return;
        }
        self.refresh_input_mode(cx);
        let key = &event.keystroke;
        if key.modifiers.platform {
            return;
        }
        // Let AppKit compose Option text/dead keys when requested. These presses
        // never enter pressed_keys, so their releases stay on the native path too.
        if cfg!(target_os = "macos")
            && !cx.global::<Preferences>().macos_option_as_alt
            && key.modifiers.alt
            && !key.modifiers.control
            && (key.key.chars().count() == 1 || key.key == "space")
        {
            return;
        }
        // Native dead keys can have a key identity but no committed character.
        // Keep them on the composition path even when a TUI requests all keys.
        if key.key.chars().count() == 1
            && key.key_char.is_none()
            && !key.modifiers.control
            && !key.modifiers.alt
        {
            return;
        }
        if key.modifiers.shift && !key.modifiers.control && !key.modifiers.alt {
            let scroll = rmux_core::scroll::navigation(&key.key, self.frame.rows.len());
            if let Some(scroll) = scroll {
                self.scroll_remainder = 0.;
                self.scroll(scroll, cx);
                cx.stop_propagation();
                return;
            }
        }
        let mods = rmux_terminal::keyboard::Modifiers {
            shift: key.modifiers.shift,
            control: key.modifiers.control,
            alt: key.modifiers.alt,
        };
        self.cancel_image_preparation(cx);
        match self
            .session
            .key_with_text(&key.key, mods, event.is_held, key.key_char.as_deref())
        {
            Ok(true) => {
                self.pressed_keys.press(&key.key);
                if self.frame.scrollback_offset > 0 {
                    cx.notify();
                }
                cx.stop_propagation();
            }
            Ok(false) => {}
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                cx.stop_propagation();
            }
        }
    }
    fn key_up(&mut self, event: &KeyUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        // Local shortcuts and native text/IME presses must not produce orphan
        // release reports. Only pair releases with presses sent to this pane.
        let Some(pressed) = self.pressed_keys.release(&key.key)
        else {
            return;
        };
        let mods = rmux_terminal::keyboard::Modifiers {
            shift: key.modifiers.shift,
            control: key.modifiers.control,
            alt: key.modifiers.alt,
        };
        if let Err(error) = self.session.queue_key_release(&pressed, mods) {
            // Keep a rejected release available for focus-loss cleanup.
            self.pressed_keys.press(&pressed);
            self.error = Some(error.to_string());
            cx.notify();
        }
        cx.stop_propagation();
    }
    fn drop_files(&mut self, paths: &ExternalPaths, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.focus.is_focused(window) || self.copy_mode.is_some() || self.find.is_some()
            || self.ports.visible || cx.global::<PromptGate>().is_active()
            || cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt {
            self.error = Some("Focus the terminal and close its overlays before dropping files".into());
            cx.notify();
            return;
        }
        #[cfg(unix)]
        let result = {
            self.image_paste_task = None;
            file_drop::quoted_paths(paths.paths()).and_then(|text| self.session.paste_owned(text))
        };
        #[cfg(not(unix))]
        let result: anyhow::Result<()> = { let _ = paths; Err(anyhow::anyhow!("File drops need Windows shell quoting support")) };
        self.error = result.err().map(|error| error.to_string());
        self.refresh_input_mode(cx);
        cx.notify();
    }
    #[cfg(unix)]
    fn paste_image(&mut self, image: Image, window: &mut Window, cx: &mut Context<Self>) {
        if self.image_paste_task.is_some() { self.error = Some("An image paste is already being prepared".into()); cx.notify(); return; }
        if !self.focus.is_focused(window) || self.copy_mode.is_some() || self.find.is_some() || self.ports.visible
            || cx.global::<PromptGate>().is_active() || cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt { return; }
        let reservation = match image_paste::Reservation::acquire(image.bytes.len()) {
            Ok(reservation) => reservation,
            Err(error) => { self.error = Some(error.to_string()); cx.notify(); return; }
        };
        let focus = self.focus.clone();
        let executor = cx.background_executor().clone();
        self.image_paste_task = Some(cx.spawn_in(window, async move |entity, cx| {
            let prepared = executor.spawn(async move { image_paste::Prepared::write(image, reservation) }).await;
            let _ = cx.update(|window, cx| entity.update(cx, |this, cx| {
                this.image_paste_task = None;
                cx.notify();
                if !focus.is_focused(window) || this.copy_mode.is_some() || this.find.is_some() || this.ports.visible
                    || cx.global::<PromptGate>().is_active() || cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt { return; }
                let result = prepared.and_then(|file| {
                    let text = file_drop::quoted_paths(&[file.path().to_owned()])?;
                    this.session.paste_owned(text)?;
                    this.pasted_images.push(file);
                    Ok(())
                });
                this.error = result.err().map(|error: anyhow::Error| error.to_string());
                cx.notify();
            }));
        }));
        cx.notify();
    }
    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_input_mode(cx);
        #[cfg(target_os = "macos")]
        match file_clipboard::read_paths() {
            Ok(Some(paths)) => {
                if !self.focus.is_focused(window) || self.copy_mode.is_some() || self.find.is_some() || self.ports.visible
                    || cx.global::<PromptGate>().is_active() || cx.global::<Shutdowns>().quitting || cx.global::<Shutdowns>().quit_prompt { return; }
                self.cancel_image_preparation(cx);
                self.error = file_drop::quoted_paths(&paths).and_then(|text| self.session.paste_owned(text)).err().map(|error| error.to_string());
                cx.notify();
                return;
            }
            Err(error) => { self.error = Some(error.to_string()); cx.notify(); return; }
            Ok(None) => {},
        }
        let Some(item) = cx.read_from_clipboard() else { return; };
        if let Some(text) = item.text() {
            #[cfg(unix)]
            { self.image_paste_task = None; }
            self.error = self.session.paste_owned(text).err().map(|error| error.to_string());
            cx.notify();
        } else {
            #[cfg(unix)]
            if let Some(ClipboardEntry::Image(image)) = item.into_entries().next() { self.paste_image(image, window, cx); }
            #[cfg(not(unix))]
            { let _ = window; self.error = Some("Image paste needs Windows shell quoting support".into()); cx.notify(); }
        }
    }
    fn select(
        &mut self,
        action: rmux_terminal::selection::Action,
        position: Point<Pixels>,
        rectangle: bool,
        clicks: usize,
        cx: &mut Context<Self>,
    ) {
        self.clipboard_task = None;
        if self.selecting {
            self.selection_pointer = Some((position, rectangle));
        }
        let position = position - self.last_bounds.origin;
        let result = self
            .session
            .queue_selection_event(rmux_terminal::selection::Event {
                action,
                x: f32::from(position.x),
                y: f32::from(position.y),
                cell_width: self.cells.width,
                cell_height: self.cells.height,
                rectangle,
                clicks,
            });
        match result {
            Ok(None | Some(true)) if self.selecting => {
                if self.selection_scroll.is_none() {
                    let timer = cx
                        .background_executor()
                        .timer(rmux_core::scroll::SELECTION_INTERVAL);
                    self.selection_scroll = Some(cx.spawn(async move |entity, cx| {
                        timer.await;
                        let _ = entity.update(cx, |view, cx| {
                            view.selection_scroll = None;
                            if view.selecting
                                && let Some((position, rectangle)) = view.selection_pointer
                            {
                                view.select(
                                    rmux_terminal::selection::Action::Autoscroll,
                                    position,
                                    rectangle,
                                    1,
                                    cx,
                                );
                            }
                        });
                    }));
                }
            }
            Ok(_) => self.selection_scroll = None,
            Err(error) => {
                self.error = Some(error.to_string());
                self.selection_scroll = None;
            }
        }
        cx.notify();
    }
    fn copy(&mut self, _: &CopySelection, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_selection(true, cx);
    }
    fn copy_selection(&mut self, unwrap: bool, cx: &mut Context<Self>) {
        // Latest user intent wins, including changing copy modes while an older
        // export waits on output. Invalidate it before canceling its UI task.
        let request = clipboard::PendingCopy::new();
        self.clipboard_task = None;
        let export = self.session.clipboard_export(unwrap, request.checker());
        let executor = cx.background_executor().clone();
        self.clipboard_task = Some(cx.spawn(async move |entity, cx| {
            let result = executor.spawn(async move { export() }).await;
            let _ = entity.update(cx, |this, cx| {
                this.clipboard_task = None;
                if !request.current() { return; }
                match result {
                    Ok(Some(text)) => clipboard::write(ClipboardItem::new_string(text), cx),
                    Ok(None) => {},
                    Err(error) => { this.error = Some(error.to_string()); cx.notify(); }
                }
            });
        }));
    }

    fn copy_working_directory(
        &mut self,
        _: &CopyWorkingDirectory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lookup_working_directory(true, cx);
    }
    fn reveal_working_directory(
        &mut self,
        _: &RevealWorkingDirectory,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.lookup_working_directory(false, cx);
    }
    fn lookup_working_directory(&mut self, copy: bool, cx: &mut Context<Self>) {
        let generation = self.directory_generation.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        self.directory_task = None;
        if self.session.remote_destination().is_some() {
            if copy {
                if let Some(path) = &self.remote_directory_label {
                    clipboard::write(ClipboardItem::new_string(path.clone()), cx);
                    self.error = None;
                } else {
                    self.error = Some("No remote working directory reported by this terminal.".into());
                }
            } else {
                self.error = Some("Remote directories cannot be revealed in the local file manager.".into());
            }
            cx.notify();
            return;
        }
        let ticket = copy.then(clipboard::begin);
        let current = Arc::downgrade(&self.directory_generation);
        let lookup = self.session.directory_lookup(move || {
            current.upgrade().is_some_and(|current| current.load(Ordering::Relaxed) == generation)
                && ticket.is_none_or(clipboard::current)
        });
        let executor = cx.background_executor().clone();
        self.directory_task = Some(cx.spawn(async move |entity, cx| {
            let result = executor.spawn(async move { lookup() }).await;
            let _ = entity.update(cx, |this, cx| {
                this.directory_task = None;
                if ticket.is_some_and(|ticket| !clipboard::current(ticket)) { return; }
                match result {
                    Ok(Some(path)) if copy => {
                        if let Some(text) = path.to_str() {
                            clipboard::write(ClipboardItem::new_string(text.to_owned()), cx);
                        } else {
                            this.error = Some("Working directory cannot be represented as clipboard text.".into());
                        }
                    }
                    Ok(Some(path)) => cx.reveal_path(&path),
                    Ok(None) => this.error = Some("No local working directory reported by this terminal.".into()),
                    Err(error) => this.error = Some(error.to_string()),
                }
                cx.notify();
            });
        }));
    }
    fn select_all(&mut self, _: &EditorSelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.clipboard_task = None;
        self.selecting = false;
        self.selection_scroll = None;
        self.selection_pointer = None;
        if let Err(error) = self.session.queue_select_all() {
            self.error = Some(error.to_string());
        }
        cx.notify();
    }
    fn clear_to_start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.prepare_terminal_clear(window, cx);
        if let Err(error) = self.session.queue_clear_to_start() {
            self.error = Some(error.to_string());
        }
    }
    fn clear_scrollback(
        &mut self,
        _: &ClearScrollback,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prepare_terminal_clear(window, cx);
        if let Err(error) = self.session.queue_clear_scrollback() {
            self.error = Some(error.to_string());
        }
        cx.notify();
    }
    fn prepare_terminal_clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clipboard_task = None;
        self.selecting = false;
        self.selection_scroll = None;
        self.selection_pointer = None;
        self.scroll_remainder = 0.;
        if self.dismiss_find(cx) {
            self.focus.focus(window);
        }
        cx.notify();
    }
    fn dismiss_find(&mut self, cx: &App) -> bool {
        self.find_navigation_pending = false;
        let Some(find) = self.find.take() else {
            return false;
        };
        self.last_find_query = find.read(cx).query(cx).to_owned();
        self.find_history = find.read(cx).saved_history(cx);
        true
    }
    fn open_find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find_with_query(None, window, cx);
    }
    fn open_find_with_query(
        &mut self,
        initial_query: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.compression_task = None;
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.focus_query(window, cx));
            return;
        }
        match self.session.search_worker() {
            Ok(worker) => {
                let initial_query = initial_query.unwrap_or_else(|| {
                    self.session
                        .selected_search_query()
                        .unwrap_or_else(|| self.last_find_query.clone())
                });
                self.install_find(worker, initial_query, window, cx);
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
            }
        }
    }
    fn install_find(&mut self, worker: rmux_terminal::search_worker::SearchWorker, initial_query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.compression_task = None;
        let parent = cx.weak_entity();
        let find = cx.new(|cx| find_bar::FindBar::new(worker, parent, &initial_query, std::mem::take(&mut self.find_history), cx));
        cx.subscribe_in(
            &find,
            window,
            |this, _, _: &find_bar::Closed, window, cx| {
                this.dismiss_find(cx);
                this.focus.focus(window);
                this.schedule_compression(cx);
                cx.notify();
            },
        )
        .detach();
        find.read(cx).focus.focus(window);
        self.find = Some(find);
        cx.notify();
    }
    fn navigate_find(
        &mut self,
        direction: rmux_terminal::search::Direction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.find.is_none() {
            let remembered = (!self.last_find_query.is_empty())
                .then(|| self.last_find_query.clone());
            self.open_find_with_query(remembered, window, cx);
        }
        if let Some(find) = &self.find {
            find.update(cx, |find, cx| find.navigate(direction, cx));
        }
    }
}
impl terminal_actions::TerminalCommandHost for TerminalView {
    fn send_terminal_control(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.send_shortcut_text(text, window, cx);
    }
    fn resize_terminal_font(&mut self, delta: Option<f32>, cx: &mut Context<Self>) {
        self.set_font_size(delta.map_or(cx.global::<Preferences>().font_size, |delta| self.cells.font_size + delta), cx);
    }
    fn copy_terminal_with_line_breaks(&mut self, _: &mut Window, cx: &mut Context<Self>) { self.copy_selection(false, cx); }
    fn copy_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.copy(&CopySelection, window, cx); }
    fn select_terminal(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.select_all(&EditorSelectAll, window, cx); }
    fn clear_terminal_history(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.clear_scrollback(&ClearScrollback, window, cx); }
}
impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let blinking = cx.global::<Preferences>().cursor_blink
            && window.is_window_active() && self.focus.is_focused(window)
            && self.composition.text.is_empty();
        if !blinking {
            self.cursor_blink_timer = None;
            self.cursor_blink_hidden = false;
        } else if self.cursor_blink_timer.is_none() {
            let timer = cx.background_executor().timer(std::time::Duration::from_millis(500));
            self.cursor_blink_timer = Some(cx.spawn(async move |entity, cx| {
                timer.await;
                let _ = entity.update(cx, |view, cx| {
                    view.cursor_blink_timer = None;
                    view.cursor_blink_hidden = !view.cursor_blink_hidden;
                    cx.notify();
                });
            }));
        }
        let ended_ssh = self.session.remote_destination().is_some();
        let entity = cx.weak_entity();
        self.rendered_paste_pending = self.session.paste_pending();
        terminal_actions::bind(div(), cx).id("terminal-interaction")
            .on_action(cx.listener(|this, _: &ClearToStart, window, cx| this.clear_to_start(window, cx)))
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .track_focus(&self.focus)
            .key_context("Terminal")
            .on_key_down(cx.listener(Self::key))
            .on_key_up(cx.listener(Self::key_up))
            .on_scroll_wheel(cx.listener(Self::wheel))
            .on_drop(cx.listener(Self::drop_files))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(|this, action: &SendShortcutText, window, cx| {
                this.send_shortcut_text(&action.text, window, cx);
            }))
            .on_action(cx.listener(|this, _: &EnterCopyMode, window, cx| {
                if let Some(mode) = &this.copy_mode { mode.read(cx).focus.focus(window); return; }
                this.selecting = false;
                this.selection_scroll = None;
                this.selection_pointer = None;
                let mode = cx.new(|cx| copy_mode::CopyMode::new(&this.session, window, cx));
                cx.subscribe_in(&mode, window, |this, _, _: &copy_mode::Close, window, cx| {
                    this.copy_mode = None;
                    this.focus.focus(window);
                    cx.notify();
                }).detach();
                this.copy_mode = Some(mode);
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ShowListeningPorts, window, cx| this.refresh_ports(window, cx)))
            .on_action(cx.listener(|this, _: &CloseListeningPorts, window, cx| this.close_ports(window, cx)))
            .on_action(cx.listener(|this, _: &ShowTerminalMenu, window, cx| {
                this.show_terminal_menu(this.last_bounds.origin + point(px(8.), px(8.)), window, cx);
            }))
            .on_action(cx.listener(|this, _: &CancelQueuedPaste, _, cx| this.cancel_paste(cx)))
            .on_action(cx.listener(Self::copy_working_directory))
            .on_action(cx.listener(Self::reveal_working_directory))
            .on_action(cx.listener(|this, _: &RefreshGitContext, _, cx| this.refresh_git_context(cx)))
            .on_action(cx.listener(|this, _: &RefreshPullRequest, _, cx| this.refresh_pull_request(cx)))
            .on_action(cx.listener(|this, _: &CancelPullRequest, _, cx| this.cancel_pull_request(cx)))
            .on_action(cx.listener(|this, _: &OpenPullRequest, _, cx| {
                if let Some(pr) = &this.pull_request { cx.open_url(&pr.url); }
                else { this.error = Some("Pull request: refresh first to look up this branch".into()); cx.notify(); }
            }))
            .on_action(
                cx.listener(|this, _: &PreviousPrompt, _, cx| this.scroll(Scroll::Prompts(-1), cx)),
            )
            .on_action(
                cx.listener(|this, _: &NextPrompt, _, cx| this.scroll(Scroll::Prompts(1), cx)),
            )
            .on_action(cx.listener(|this, _: &ScrollToTop, _, cx| this.scroll(Scroll::Top, cx)))
            .on_action(
                cx.listener(|this, _: &LastPrompt, _, cx| this.scroll(Scroll::LastPrompt, cx)),
            )
            .on_action(
                cx.listener(|this, _: &ScrollToBottom, _, cx| this.scroll(Scroll::Bottom, cx)),
            )
            .on_action(cx.listener(Self::open_find))
            .on_action(cx.listener(|this, _: &FindOlder, window, cx| {
                this.navigate_find(rmux_terminal::search::Direction::Older, window, cx)
            }))
            .on_action(cx.listener(|this, _: &FindNewer, window, cx| {
                this.navigate_find(rmux_terminal::search::Direction::Newer, window, cx)
            }))
            .on_action(cx.listener(|view, _: &ToggleProgramStatus, window, cx| {
                view.toggle_status_details(window, cx);
            }))
            .on_action(cx.listener(|view, action: &SetTerminalFont, _, cx| {
                if !action.family.trim().is_empty() && action.family.len() <= 128 && !action.family.chars().any(char::is_control) {
                    view.set_font(view.cells.font_size, action.family.clone().into(), cx);
                }
            }))
            .on_action(cx.listener(|view, _: &UseConfiguredFont, _, cx| {
                let settings = cx.global::<Preferences>();
                let (size, family) = (settings.font_size, settings.font_family.clone().into());
                view.set_font(size, family, cx);
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .on_modifiers_changed(cx.listener(|this, _, window, cx| this.update_link_hover(window.mouse_position(), window.modifiers(), cx)))
            .on_hover(cx.listener(|this, hovered, window, cx| {
                if *hovered { this.update_link_hover(window.mouse_position(), window.modifiers(), cx); }
                else { this.clear_link_hover(cx); }
            }))
            .when_some(self.link_hover.as_ref().filter(|(revision, _)| *revision == self.frame.revision).map(|(_, link)| link.uri.clone()), |root, uri| {
                let file = self.local_link_file(&uri);
                let allowed = openable_uri(&uri) || file.is_ok();
                let caption: SharedString = if file.is_ok() {
                    if cx.global::<Preferences>().file_editor.is_none() { "Configure an external editor in Settings".into() }
                    else if cfg!(target_os = "macos") { "Cmd-click to open in editor".into() }
                    else { "Ctrl-click to open in editor".into() }
                } else if !allowed { file.as_ref().unwrap_err().message().into() }
                else if cfg!(target_os = "macos") { "Cmd-click to open link".into() }
                else { "Ctrl-click to open link".into() };
                let target: SharedString = file.map(|file| file.label()).unwrap_or(uri).into();
                root.when(allowed, |root| root.cursor_pointer())
                    .child(div().absolute().bottom_0().left_0().max_w_full().px_2().py_1()
                        .bg(crate::chrome_style::border()).text_color(crate::chrome_style::foreground()).text_xs()
                        .child(div().truncate().child(target))
                        .child(div().truncate().text_color(crate::chrome_style::muted()).child(caption)))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |_, _, window, _| {
                        let moving = entity.clone();
                        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && moving
                                    .read_with(cx, |view, _| view.selecting)
                                    .unwrap_or(false)
                            {
                                let _ = moving
                                    .update(cx, |view, cx| view.mouse_move(event, window, cx));
                            }
                        });
                        let released = entity.clone();
                        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                            if phase == DispatchPhase::Capture
                                && released
                                    .read_with(cx, |view, _| view.selecting)
                                    .unwrap_or(false)
                            {
                                let _ = released
                                    .update(cx, |view, cx| view.mouse_up(event, window, cx));
                            }
                        });
                    },
                )
                .absolute()
                .size_full(),
            )
            .when_some(self.find.clone(), |root, find| root.child(find))
            .when_some(self.status_details.as_ref().zip(self.status_ui.as_ref()), |root, (records, state)| {
                root.child(status_view::panel(records, self.status_load.is_some(), self.process_exit.is_some(), state, window, cx))
            })
            .when(self.ports.visible, |root| root.child(ports_view::panel(&self.ports, window, cx)))
            .child(TerminalElement { view: cx.entity() })
            .when(self.hidden_line_input, |root| root.child(
                div().id("hidden-line-input").absolute().bottom(px(8.)).left(px(8.)).px_2().py_1()
                    .rounded_sm().bg(crate::chrome_style::elevated()).text_xs().text_color(crate::chrome_style::muted())
                    .tooltip(|_, cx| cx.new(|_| pane_view::ControlHint("The local terminal has disabled echo for line input. Remote and raw-mode password prompts may not be detected.".into())).into())
                    .child("Input hidden")
            ))
            .when(self.rendered_paste_pending || self.image_paste_pending(), |root| root.child(
                div().id("paste-status").absolute().bottom(px(8.)).right(px(8.))
                    .max_w_full().px_2().h(px(28.)).flex().items_center().gap_2()
                    .occlude().rounded_md().border_1().border_color(crate::chrome_style::border())
                    .text_xs().text_color(crate::chrome_style::foreground()).bg(crate::chrome_style::elevated())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                    .child(div().min_w_0().truncate().child(if self.image_paste_pending() { "Preparing image paste…" } else { "Paste pending…" }))
                    .child(pane_view::pane_control("cancel-paste", "Cancel Queued Paste")
                        .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                            if event.standard_click() { this.cancel_paste(cx); }
                            cx.stop_propagation();
                        })).child(icons::icon("close")))
            ))
            .when_some(self.saved_ssh_destination.clone().filter(|_| !ended_ssh), |root, destination| root.child(
                div().id("saved-ssh-notice").flex().flex_wrap().items_center().gap_2()
                    .px_2().py_1().flex_shrink_0().min_w_0().bg(crate::chrome_style::elevated())
                    .border_t_1().border_color(crate::chrome_style::border()).text_xs().text_color(crate::chrome_style::muted())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                    .child(div().id("saved-ssh-message").flex_1().min_w_0().truncate()
                        .tooltip({ let destination = destination.clone(); move |_, cx| {
                            cx.new(|_| pane_view::ControlHint(format!("Local shell. Saved SSH destination: {destination}. Not connected.").into())).into()
                        }})
                        .child(format!("Local shell · SSH not connected: {destination}")))
                    .child(div().id("connect-saved-ssh").px_2().py_1().rounded_sm().bg(crate::chrome_style::border())
                        .cursor_pointer().hover(|style| style.bg(crate::chrome_style::hover_strong()))
                        .tooltip(|_, cx| cx.new(|_| pane_view::ControlHint("Connect to the saved SSH host in a new workspace; keep this local shell".into())).into())
                        .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                this.focus.focus(window);
                                window.dispatch_action(Box::new(ConnectSsh { destination: destination.clone() }), cx);
                            }
                            cx.stop_propagation();
                        })).child("Connect SSH"))
            ))
            .when_some(self.process_exit.clone(), |root, status| root.child(
                div().id("process-exit-status").flex().flex_wrap().items_center().gap_2()
                    .px_2().py_1().flex_shrink_0().min_w_0().bg(crate::chrome_style::elevated())
                    .border_t_1().border_color(crate::chrome_style::border()).text_xs().text_color(crate::chrome_style::muted())
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                    .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                    .child(div().id("process-exit-message").flex_1().min_w_0().truncate()
                        .tooltip({ let hint: SharedString = status.clone().into(); move |_, cx| cx.new(|_| pane_view::ControlHint(hint.clone())).into() })
                        .child(status))
                    .child(div().id("new-shell-after-exit").px_2().py_1().rounded_sm().bg(crate::chrome_style::border())
                        .cursor_pointer().hover(|style| style.bg(crate::chrome_style::hover_strong()))
                        .tooltip(move |_, cx| cx.new(|_| pane_view::ControlHint(if ended_ssh {
                            "Reconnect to the same SSH destination in a new tab, keeping this terminal's output"
                        } else {
                            "Open a fresh shell in a new tab, keeping this terminal's output"
                        }.into())).into())
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                this.focus.focus(window);
                                window.dispatch_action(Box::new(NewTab), cx);
                            }
                            cx.stop_propagation();
                        })).child(if ended_ssh { "Reconnect SSH" } else { "New shell" }))
                    .when(ended_ssh, |row| row.child(
                        div().id("local-shell-after-ssh-exit").px_2().py_1().rounded_sm()
                            .cursor_pointer().hover(|style| style.bg(crate::chrome_style::border()))
                            .tooltip(|_, cx| cx.new(|_| pane_view::ControlHint("Open a local shell in a new tab without reconnecting SSH".into())).into())
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if event.standard_click() {
                                    this.focus.focus(window);
                                    window.dispatch_action(Box::new(NewLocalTab), cx);
                                }
                                cx.stop_propagation();
                            })).child("Local shell")
                    ))
                    .child(pane_view::pane_control("close-exited-terminal", "Close finished terminal")
                        .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                            if event.standard_click() {
                                this.focus.focus(window);
                                window.dispatch_action(Box::new(ClosePane), cx);
                            }
                            cx.stop_propagation();
                        })).child(icons::icon("close")))
            ))
            .when_some(self.error.clone(), |div, error| div.child(div_error(error,
                cx.listener(|this, event: &ClickEvent, _, cx| {
                    if event.standard_click() { this.error = None; cx.stop_propagation(); cx.notify(); }
                }))))
            .when_some(self.copy_mode.clone(), |root, mode| root.child(mode))
            .when_some(self.terminal_menu.clone(), |root, menu| root.child(self.terminal_menu_element(menu, window, cx)))
    }
}
fn div_error(error: String, dismiss: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> impl IntoElement {
    let copy = error.clone();
    div().flex().items_start().gap_2().px_2().py_1().flex_shrink_0().min_w_0()
        .bg(crate::chrome_style::elevated()).border_t_1().border_color(crate::chrome_style::border())
        .text_sm().text_color(crate::chrome_style::danger())
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
        .child(div().id("error-message").flex_1().min_w_0().max_h(px(96.)).overflow_y_scroll().py_1().child(error))
        .child(pane_view::pane_control("copy-error", "Copy error message")
            .on_click(move |event, _, cx| {
                if event.standard_click() { clipboard::write(ClipboardItem::new_string(copy.clone()), cx); cx.stop_propagation(); }
            }).child(icons::icon("copy")))
        .child(pane_view::pane_control("dismiss-error", "Dismiss error message")
            .on_click(dismiss).child(icons::icon("close")))
}
fn terminal_button(button: MouseButton) -> Option<rmux_terminal::mouse::Button> {
    Some(match button {
        MouseButton::Left => rmux_terminal::mouse::Button::Left,
        MouseButton::Middle => rmux_terminal::mouse::Button::Middle,
        MouseButton::Right => rmux_terminal::mouse::Button::Right,
        _ => return None,
    })
}

// IME preedit stays local until committed. Native text input handles printable
// characters; the key listener handles only terminal control keys.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, adjusted) = self.composition.substring(range);
        *actual = Some(adjusted);
        Some(text)
    }
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.composition.selected.clone(),
            reversed: false,
        })
    }
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.composition.marked.clone()
    }
    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let text = self.composition.take();
        if !text.is_empty() {
            self.input(text.as_bytes(), cx);
        }
        cx.notify();
    }
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.composition.commit(range, text);
        self.input(text.as_bytes(), cx);
        cx.notify();
    }
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.composition.update(range, text, selection);
        cx.notify();
    }
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let (x, y) = self.frame.cursor.unwrap_or_default();
        let origin = self.last_bounds.origin + point(px(x as f32 * self.cells.width), px(y as f32 * self.cells.height));
        Some(preedit_view::bounds_for_range(&self.composition, range, origin, self.cells, &self.font_family, window))
    }
    fn character_index_for_point(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        if self.composition.text.is_empty() { return Some(0); }
        let (x, y) = self.frame.cursor?;
        let origin = self.last_bounds.origin + point(px(x as f32 * self.cells.width), px(y as f32 * self.cells.height));
        preedit_view::character_index_for_point(&self.composition, position, origin, self.cells, &self.font_family, window)
    }
}

struct TerminalElement {
    view: Entity<TerminalView>,
}
struct PaintedText {
    line: ShapedLine,
    origin: Point<Pixels>,
}
struct TerminalPaint {
    content_bounds: Bounds<Pixels>,
    text_hitboxes: Vec<Hitbox>,
    selections: Arc<Vec<Option<(u16, u16)>>>,
    scrollbar: Option<PaintQuad>,
    rows: Arc<Vec<Arc<row_cache::ShapedRow>>>,
    backgrounds: Vec<PaintQuad>,
    preedit: Option<preedit_view::Preedit>,
    cursor: Vec<PaintQuad>,
    cursor_text: Option<PaintedText>,
}
impl IntoElement for TerminalElement {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}
impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = TerminalPaint;
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size = size(relative(1.).into(), relative(1.).into());
        style.flex_grow = 1.;
        style.flex_shrink = 1.;
        (window.request_layout(style, [], cx), ())
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> TerminalPaint {
        let outer_bounds = bounds;
        let bounds = cell_metrics::content_bounds(bounds, cx.global::<Preferences>().terminal_padding);
        let (cells, family) = self.view.update(cx, |view, _| {
            if view.measured_font_size != Some(view.cells.font_size) {
                view.cells =
                    CellMetrics::measured(view.cells.font_size, view.font_family.clone(), window);
                view.measured_font_size = Some(view.cells.font_size);
            }
            (view.cells, view.font_family.clone())
        });
        let started = self
            .view
            .read(cx)
            .metrics
            .as_ref()
            .map(|_| std::time::Instant::now());
        let (columns, rows) = cells.grid_size(bounds.size);
        let (frame, marked, focused) = self.view.update(cx, |view, cx| {
            let ready = match view.session.try_resize(columns, rows) {
                Ok(Some(changed)) => {
                    if changed && let Some(find) = &view.find { find.read(cx).worker.refresh(); }
                    true
                }
                Ok(None) => {
                    if let Some(metrics) = &mut view.metrics { metrics.resize_busy += 1; }
                    window.request_animation_frame();
                    false
                }
                Err(error) => { view.error = Some(error.to_string()); false }
            };
            if ready {
                match view.session.try_frame() {
                    Ok(Some(frame)) => {
                        if frame.revision != view.frame.revision { view.clear_link_hover(cx); }
                        view.frame = frame;
                        view.render_snapshot_released = false;
                        // A search-result jump can reveal a hidden terminal with
                        // different dimensions. Queue navigation only after its
                        // first resize/refresh, which invalidates old matches.
                        if std::mem::take(&mut view.find_navigation_pending) {
                            if let Some(find) = &view.find {
                                find.update(cx, |find, cx| find.navigate(rmux_terminal::search::Direction::Older, cx));
                            }
                        }
                    },
                    Ok(None) => {
                        // Keep the last coherent frame instead of waiting behind output
                        // parsing/history work on the UI thread. Retry only while busy.
                        if let Some(metrics) = &mut view.metrics { metrics.snapshot_busy += 1; }
                        window.request_animation_frame();
                    }
                    Err(error) => view.error = Some(error.to_string()),
                }
            }
            if let Some(metrics) = &mut view.metrics {
                metrics.snapshot_recovery.observe(view.render_snapshot_released, std::time::Instant::now());
            }
            view.last_bounds = bounds;
            (
                view.frame.clone(),
                view.composition.text.clone(),
                window.is_window_active() && view.focus.is_focused(window),
            )
        });
        let mut background = color(frame.background);
        background.a = f32::from(cx.global::<Preferences>().background_opacity) / 100.;
        let backgrounds = vec![fill(outer_bounds, background)];
        let mut preedit = None;
        let selection_foreground = cx.global::<Preferences>().selection_foreground();
        let shaped_rows = self.view.update(cx, |view, _| {
            let rows = view.row_cache.update(&frame, cells, &family, window, view.metrics.as_mut());
            view.row_cache.prepare_selection(&frame, selection_foreground.map(Into::into), cells, &family, window);
            rows
        });
        let mut cursor_text = None;
        let cursor_shape = cx.global::<Preferences>().cursor_shape(
            focused,
            !marked.is_empty(),
            frame.cursor_shape,
        );
        let cursor = frame
            .cursor
            .zip(cursor_shape)
            .filter(|_| !focused || !marked.is_empty() || !cx.global::<Preferences>().cursor_blink || !self.view.read(cx).cursor_blink_hidden)
            .filter(|_| cx.global::<Preferences>().cursor_opacity != 0)
            .map(|((x, y), shape)| {
                let mut origin =
                    bounds.origin + point(px(x as f32 * cells.width), px(y as f32 * cells.height));
                if focused && !marked.is_empty() {
                    let overlay = preedit_view::Preedit::new(&self.view.read(cx).composition,
                        origin, cells, &family, color(frame.background), window);
                    origin = overlay.cursor;
                    preedit = Some(overlay);
                }
                let cell = frame
                    .rows
                    .get(y as usize)
                    .and_then(|row| row.get(x as usize));
                let width = cell.map_or(1, |cell| cell.width.max(1)) as f32 * cells.width;
                if shape == CursorShape::Block
                    && let Some(cell) = cell
                    && !cell.text.is_empty()
                    && !cell.hidden
                {
                    let foreground = cx.global::<Preferences>().cursor_text(cell.foreground, cell.background);
                    cursor_text = Some(PaintedText {
                        line: self.view.update(cx, |view, _| view.cursor_cache.shape(cell, foreground, cells, &family, window, view.metrics.as_mut())),
                        origin,
                    });
                }
                let cursor_fill = cell.map(|cell| cx.global::<Preferences>().cursor_fill(cell.foreground, cell.background, frame.cursor_color, frame.cursor_color_explicit)).unwrap_or(frame.cursor_color);
                cursor_view::quads(shape, origin, width, cells.height, cx.global::<Preferences>().cursor_paint(cursor_fill))
            })
            .unwrap_or_default();
        // Register text runs, rather than the entire pane, so blank cells and
        // padding retain the arrow. Wide glyphs include their continuation cell.
        let mut text_hitboxes = Vec::new();
        for (y, row) in frame.rows.iter().enumerate() {
            let mut runs: Vec<(u16, u16)> = Vec::new();
            for cell in row.iter().filter(|cell| !cell.hidden && cell.width > 0 && cell.text.chars().any(|ch| !ch.is_whitespace())) {
                let end = cell.column.saturating_add(u16::from(cell.width));
                if let Some(run) = runs.last_mut().filter(|run| run.1 >= cell.column) {
                    run.1 = run.1.max(end);
                } else {
                    runs.push((cell.column, end));
                }
            }
            for (start, end) in runs {
                let text_bounds = Bounds::new(
                    bounds.origin + point(px(f32::from(start) * cells.width), px(y as f32 * cells.height)),
                    size(px(f32::from(end - start) * cells.width), px(cells.height)),
                ).intersect(&bounds);
                text_hitboxes.push(window.insert_hitbox(text_bounds, HitboxBehavior::Normal));
            }
        }
        let state = TerminalPaint {
            content_bounds: bounds,
            text_hitboxes,
            selections: frame.selections.clone(),
            scrollbar: scrollbar_view::indicator(bounds, &frame),
            rows: shaped_rows,
            backgrounds,
            preedit,
            cursor,
            cursor_text,
        };
        if let Some(started) = started {
            self.view.update(cx, |view, _| {
                if let Some(metrics) = &mut view.metrics {
                    metrics.prepaint.record(started.elapsed());
                }
            });
        }
        state
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        state: &mut TerminalPaint,
        window: &mut Window,
        cx: &mut App,
    ) {
        let cells = self.view.read(cx).cells;
        let view = self.view.read(cx);
        let actionable_link = view.link_hover.as_ref().is_some_and(|(revision, link)|
            *revision == view.frame.revision && (openable_uri(&link.uri) || view.local_link_file(&link.uri).is_ok()));
        for hitbox in &state.text_hitboxes {
            window.set_cursor_style(if actionable_link { CursorStyle::PointingHand } else { CursorStyle::IBeam }, hitbox);
        }
        let started = self
            .view
            .read(cx)
            .metrics
            .as_ref()
            .map(|_| std::time::Instant::now());
        let focus = self.view.read(cx).focus.clone();
        window.handle_input(
            &focus,
            ElementInputHandler::new(state.content_bounds, self.view.clone()),
            cx,
        );
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for quad in state.backgrounds.drain(..) {
                window.paint_quad(quad);
            }
        });
        let selection_background = cx.global::<Preferences>().selection_background();
        window.with_content_mask(Some(ContentMask { bounds: state.content_bounds }), |window| {
            for (y, row) in state.rows.iter().enumerate() {
                row_cache::paint_row(
                    row,
                    state.content_bounds.origin + point(px(0.), px(y as f32 * cells.height)),
                    state.selections.get(y).copied().flatten(),
                    selection_background.map(Into::into),
                    cells,
                    window,
                    cx,
                );
            }
            let view = self.view.read(cx);
            if let Some((revision, link)) = &view.link_hover
                && *revision == view.frame.revision
                && (openable_uri(&link.uri) || view.local_link_file(&link.uri).is_ok())
            {
                for &(x, y) in &link.cells {
                    let origin = state.content_bounds.origin + point(px(x as f32 * cells.width), px((y + 1) as f32 * cells.height - 2.));
                    window.paint_quad(fill(Bounds::new(origin, size(px(cells.width), px(1.))), crate::chrome_style::foreground()));
                }
            }
            if let Some(preedit) = &mut state.preedit { preedit.paint(window, cx); }
            for cursor in state.cursor.drain(..) {
                window.paint_quad(cursor);
            }
            if let Some(text) = &state.cursor_text {
                let _ = text.line.paint(text.origin, px(cells.height), window, cx);
            }
            if let Some(scrollbar) = state.scrollbar.take() {
                window.paint_quad(scrollbar);
            }
        });
        if let Some(started) = started {
            self.view.update(cx, |view, _| {
                if let Some(metrics) = &mut view.metrics {
                    metrics.paint.record(started.elapsed());
                }
            });
        }
    }
}

fn openable_uri(uri: &str) -> bool {
    uri.split_once("://").is_some_and(|(scheme, rest)| {
        (scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
            && !rest.is_empty() && !rest.starts_with('/')
    }) && !uri.chars().any(|c| c.is_control() || c.is_whitespace())
}
fn color(c: Color) -> Hsla {
    rgb((u32::from(c.0) << 16) | (u32::from(c.1) << 8) | u32::from(c.2)).into()
}

enum TerminalSeed {
    Session(Session),
    Ready(PreparedTerminal, CellMetrics, SharedString),
}

#[derive(Clone)]
struct WorkspaceTabMenu {
    target: EntityId,
    position: Point<Pixels>,
    focus: FocusHandle,
    selected: usize,
    scroll: ScrollHandle,
    typeahead: menu_navigation::Typeahead,
}

const TAB_MENU_LABELS: &[&str] = &[
    "New Tab",
    "Split Right",
    "Split Below",
    "Rename Tab",
    "Copy Working Directory",
    "Reveal Working Directory",
    "Move Tab Left",
    "Move Tab Right",
    "Close Tab",
    "Close Other Tabs…",
    "Close Tabs to the Right…",
    "Close Finished Tabs…",
    "Set Tab Color…",
];

struct Workspace {
    event_lifetime: events::WorkspaceLifetime,
    tabs: rmux_core::tabs::Tabs<Entity<TabView>>,
    tab_subscriptions: std::collections::HashMap<EntityId, Vec<Subscription>>,
    tab_scroll: ScrollHandle,
    tab_picker: Option<(Entity<text_field::TextField>, Option<EntityId>, ListState)>,
    tab_picker_selected_row: usize,
    tab_picker_blur: Option<Subscription>,
    tab_picker_origin: Option<FocusHandle>,
    tab_menu: Option<WorkspaceTabMenu>,
    tab_menu_blur: Option<Subscription>,
    spawning_tab: Option<Task<()>>,
    tab_launch_canceled: Option<Arc<AtomicBool>>,
    next_number: usize,
    rename: Option<(EntityId, Entity<text_field::TextField>)>,
    editing_tab_color: bool,
    close_prompt: Option<EntityId>,
    error: Option<String>,
    benchmark: bool,
}
struct WorkspaceEmpty;
impl Drop for Workspace {
    fn drop(&mut self) {
        if let Some(canceled) = &self.tab_launch_canceled {
            canceled.store(true, Ordering::Relaxed);
        }
    }
}
impl EventEmitter<WorkspaceEmpty> for Workspace {}
struct WorkspaceMetadataChanged;
impl EventEmitter<WorkspaceMetadataChanged> for Workspace {}
impl Workspace {
    fn new_empty(event_lifetime: events::WorkspaceLifetime, benchmark: bool) -> Self {
        Self {
            event_lifetime,
            tabs: rmux_core::tabs::Tabs::new(Vec::new(), 0),
            tab_subscriptions: std::collections::HashMap::new(),
            tab_scroll: ScrollHandle::new(),
            tab_picker: None,
            tab_picker_selected_row: 0,
            tab_picker_blur: None,
            tab_picker_origin: None,
            tab_menu: None,
            tab_menu_blur: None,
            spawning_tab: None,
            tab_launch_canceled: None,
            next_number: 1,
            rename: None,
            editing_tab_color: false,
            close_prompt: None,
            error: None,
            benchmark,
        }
    }

    fn active_tab(&self) -> Option<&Entity<TabView>> {
        self.tabs.active()
    }

    fn has_terminals(&self, cx: &App) -> bool {
        self.tabs
            .iter()
            .any(|tab| !tab.read(cx).terminals.is_empty())
    }

    fn has_active_work(&self, cx: &App) -> bool {
        self.tabs.iter().any(|tab| tab.read(cx).has_active_work(cx))
    }

    fn terminal_count(&self, cx: &App) -> usize {
        self.tabs
            .iter()
            .map(|tab| tab.read(cx).terminals.len())
            .sum()
    }

    fn automation_busy(&self, cx: &App) -> bool {
        self.rename.is_some()
            || self.close_prompt.is_some()
            || self.tab_picker.is_some()
            || self.tab_menu.is_some()
            || self.spawning_tab.is_some()
            || self
                .tabs
                .iter()
                .any(|tab| tab.read(cx).automation_busy(cx))
    }

    fn pending_palette_operations(&self, cx: &App) -> (bool, bool, bool, bool) {
        let (paste, pr_loading, pr_available) = self
            .active_tab()
            .map(|tab| tab.read(cx).pending_palette_operations(cx))
            .unwrap_or_default();
        let splitting = self
            .active_tab()
            .is_some_and(|tab| tab.read(cx).spawning_split.is_some());
        (
            self.spawning_tab.is_some() || splitting,
            paste,
            pr_loading,
            pr_available,
        )
    }

    fn focus(&self, window: &mut Window, cx: &mut App) {
        if let Some(tab) = self.tabs.active().cloned() {
            tab.update(cx, |tab, cx| tab.focus(window, cx));
        }
    }

    fn is_focused(&self, window: &Window, cx: &App) -> bool {
        self.tabs
            .active()
            .is_some_and(|tab| tab.read(cx).is_focused(window, cx))
    }

    fn reset_window_editors(&mut self) {
        if let Some(cancel) = self.tab_launch_canceled.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.spawning_tab = None;
        self.close_prompt = None;
        self.rename = None;
        self.tab_picker = None;
        self.tab_picker_origin = None;
        self.tab_picker_blur = None;
        self.tab_menu = None;
        self.tab_menu_blur = None;
    }

    fn request_process_close(&self, cx: &App) {
        self.event_lifetime.close();
        if let Some(cancel) = &self.tab_launch_canceled {
            cancel.store(true, Ordering::Relaxed);
        }
        for tab in self.tabs.iter() {
            tab.read(cx).request_process_close(cx);
        }
    }

    fn absorb_workspace(
        &mut self,
        source: &Entity<Self>,
        rebind: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<()> {
        let other = source.read(cx);
        anyhow::ensure!(
            source.entity_id() != cx.entity_id(),
            "Cannot merge a workspace into itself"
        );
        anyhow::ensure!(
            !self.benchmark
                && !other.benchmark
                && !self.automation_busy(cx)
                && !other.automation_busy(cx),
            "A workspace is busy"
        );
        let destination_tab = self
            .active_tab()
            .cloned()
            .ok_or_else(|| anyhow::anyhow!("Destination has no layout"))?;
        let source_active_index = other.tabs.active_index();
        let source_first_tab = other
            .tabs
            .get(source_active_index)
            .or_else(|| other.tabs.first())
            .ok_or_else(|| anyhow::anyhow!("Source has no layout"))?;
        let destination_tree = destination_tab
            .read(cx)
            .pane_state
            .layout
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Destination has no layout"))?;
        let source_tree = source_first_tab
            .read(cx)
            .pane_state
            .layout
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("Source has no layout"))?;
        anyhow::ensure!(
            destination_tree.can_merge(source_tree),
            "Merged layout would exceed the split nesting limit"
        );

        let (mut source_tabs, active_idx) = source.update(cx, |source, cx| {
            source.reset_window_editors();
            source.tab_subscriptions.clear();
            let active = source.tabs.active_index();
            let tabs = source.tabs.take_all();
            source.event_lifetime.close();
            cx.notify();
            (tabs, active)
        });
        let merge_idx = active_idx.min(source_tabs.len().saturating_sub(1));
        let primary_tab = source_tabs.remove(merge_idx);
        let (incoming_tree, incoming_labels, _) = primary_tab
            .update(cx, |tab, cx| {
                tab.reset_window_editors();
                tab.take_subtree(cx)
            })
            .expect("validated source layout");
        if rebind {
            for terminal in incoming_tree.panes() {
                terminal.update(cx, |terminal, cx| terminal.rebind_window(window, cx));
            }
        }
        let keep_focus = destination_tab.read(cx).active_terminal_id();
        destination_tab.update(cx, |dest, cx| {
            dest.absorb_subtree(
                None,
                incoming_tree,
                incoming_labels,
                keep_focus,
                SplitAxis::Columns,
                false,
                window,
                cx,
            )
            .expect("validated merge");
        });

        let owner = cx.entity_id();
        for extra_tab in source_tabs {
            extra_tab.update(cx, |tab, cx| {
                tab.set_workspace_owner(owner, cx);
                if rebind {
                    tab.reset_window_editors();
                }
            });
            if rebind {
                for terminal in extra_tab.read(cx).terminals.clone() {
                    terminal.update(cx, |terminal, cx| terminal.rebind_window(window, cx));
                }
            }
            self.observe_tab(&extra_tab, window, cx);
            self.tabs.push(extra_tab);
        }
        self.reconcile_tab_picker(cx);
        cx.emit(WorkspaceMetadataChanged);
        cx.notify();
        Ok(())
    }

    fn release_render_caches(&mut self, cx: &mut Context<Self>) {
        for tab in self.tabs.iter() {
            tab.update(cx, |tab, cx| tab.release_render_caches(cx));
        }
    }

    fn needs_attention(&self, cx: &App) -> bool {
        self.tabs
            .iter()
            .any(|tab| tab.read(cx).needs_attention(cx))
    }

    fn observe_tab(
        &mut self,
        view: &Entity<TabView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let metadata = cx.subscribe(view, |this, _, _: &pane_view::PaneMetadataChanged, cx| {
            this.reconcile_tab_picker(cx);
            cx.emit(WorkspaceMetadataChanged);
            cx.notify();
        });
        let empty = cx.subscribe_in(view, window, |workspace, tab, _: &TabEmpty, window, cx| {
            workspace.remove_empty_tab(&tab, window, cx);
        });
        let break_pane = cx.subscribe_in(
            view,
            window,
            |workspace, tab, event: &pane_view::BreakPaneToNewTab, window, cx| {
                workspace.break_pane_to_new_tab(&tab, event.terminal, None, window, cx);
            },
        );
        let break_tab = cx.subscribe_in(
            view,
            window,
            |workspace, tab, event: &pane_view::BreakOuterTab, window, cx| {
                workspace.break_outer_tab(&tab, event.axis, event.before, window, cx);
            },
        );
        let merge_tab = cx.subscribe_in(
            view,
            window,
            |workspace, tab, event: &pane_view::MergeTabIntoPane, window, cx| {
                workspace.merge_tab_into_pane(
                    &tab,
                    event.source_tab,
                    Some(event.target_pane),
                    event.axis,
                    event.before,
                    window,
                    cx,
                );
            },
        );
        self.tab_subscriptions.insert(
            view.entity_id(),
            vec![metadata, empty, break_pane, break_tab, merge_tab],
        );
    }

    fn rebind_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_window_editors();
        self.event_lifetime.location_invalidated();
        self.tab_subscriptions.clear();
        for tab in self.tabs.iter().cloned().collect::<Vec<_>>() {
            tab.update(cx, |tab, _| tab.reset_window_editors());
            for terminal in tab.read(cx).terminals.clone() {
                terminal.update(cx, |terminal, cx| terminal.rebind_window(window, cx));
            }
            self.observe_tab(&tab, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn select_tab(
        &mut self,
        index: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.select(index);
        self.rename = None;
        self.tab_picker = None;
        self.tab_picker_origin = None;
        self.tab_picker_blur = None;
        self.tab_menu = None;
        self.tab_menu_blur = None;
        self.tab_scroll.scroll_to_item(index);
        self.focus(window, cx);
        cx.emit(WorkspaceMetadataChanged);
        cx.notify();
    }

    fn cycle_tab(&mut self, delta: isize, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            return;
        }
        if let Some(next) = self.tabs.cycle_target(delta) {
            self.select_tab(next, window, cx);
        }
    }

    fn reorder_tab(&mut self, delta: isize, cx: &mut Context<Self>) {
        let Some((_, next)) = self.tabs.move_active(delta) else {
            return;
        };
        events::layout_reordered(cx);
        self.tab_scroll.scroll_to_item(next);
        self.reconcile_tab_picker(cx);
        cx.emit(WorkspaceMetadataChanged);
        cx.notify();
    }

    fn cancel_tab_launch(&mut self, cx: &mut Context<Self>) {
        if let Some(cancel) = &self.tab_launch_canceled {
            cancel.store(true, Ordering::Relaxed);
            cx.notify();
        }
    }

    fn add_tab(&mut self, inherit_ssh: bool, window: &mut Window, cx: &mut Context<Self>) {
        if cx.global::<Shutdowns>().quitting || self.spawning_tab.is_some() {
            return;
        }
        let active = self.active_tab();
        let directory = active
            .and_then(|tab| tab.read(cx).cached_directory(cx))
            .or_else(|| cx.global::<InitialDirectory>().0.clone());
        let destination = inherit_ssh
            .then(|| active.and_then(|tab| tab.read(cx).live_ssh_destination(cx)))
            .flatten();
        let label = destination
            .as_ref()
            .map(|destination| format!("SSH · {destination}"));
        let cells = active
            .map(|tab| tab.read(cx).active_cell_metrics(cx))
            .unwrap_or_else(|| CellMetrics::new(cx.global::<Preferences>().font_size));
        let family = active
            .map(|tab| tab.read(cx).active_font_family(cx))
            .unwrap_or_else(|| cx.global::<Preferences>().font_family.clone().into());
        let previous_default_size = cx.global::<Preferences>().font_size;
        let previous_default_family = cx.global::<Preferences>().font_family.clone();
        let scrollback = cx.global::<Preferences>().scrollback_bytes();
        let colors = cx.global::<Preferences>().terminal_colors();
        let palette = cx.global::<Preferences>().effective_palette();
        let origin = window.focused(cx);
        let executor = cx.background_executor().clone();
        self.error = None;
        let canceled = Arc::new(AtomicBool::new(false));
        self.tab_launch_canceled = Some(canceled.clone());
        let launch_canceled = canceled.clone();
        self.spawning_tab = Some(cx.spawn_in(window, async move |entity, cx| {
            let mut result = executor
                .spawn(async move {
                    pane_view::prepare_terminal_launch(
                        &launch_canceled,
                        || {
                            ssh::launch_sibling(
                                destination.as_deref(),
                                directory.as_deref(),
                                scrollback,
                            )
                        },
                        colors,
                        palette,
                    )
                })
                .await;
            loop {
                if canceled.load(Ordering::Relaxed) {
                    break;
                }
                let refresh = cx
                    .update(|_, cx| {
                        let prepared = result.as_ref().ok()?;
                        let settings = cx.global::<Preferences>();
                        let current = (settings.terminal_colors(), settings.effective_palette());
                        ((prepared.colors, prepared.palette) != current).then_some(current)
                    })
                    .ok()
                    .flatten();
                let Some((colors, palette)) = refresh else {
                    break;
                };
                let session = result.expect("successful preparation checked above").session;
                result = executor
                    .spawn(async move { TerminalView::prepare(session, colors, palette) })
                    .await;
            }
            let _ = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    this.spawning_tab = None;
                    this.tab_launch_canceled = None;
                    cx.notify();
                    if canceled.load(Ordering::Relaxed) || cx.global::<Shutdowns>().quitting {
                        return;
                    }
                    match result {
                        Ok(prepared) => {
                            let terminal = cx.new(|cx| {
                                let mut terminal =
                                    TerminalView::from_prepared(prepared, window, cx);
                                let (size, family) = preferences::updated_font(
                                    cells.font_size,
                                    &family,
                                    previous_default_size,
                                    &previous_default_family,
                                    cx.global::<Preferences>(),
                                );
                                terminal.cells = if size == cells.font_size {
                                    cells
                                } else {
                                    CellMetrics::new(size)
                                };
                                terminal.font_family = family.into();
                                terminal
                            });
                            let workspace_id = cx.entity_id();
                            let fallback =
                                label.unwrap_or_else(|| format!("Terminal {}", this.next_number));
                            this.next_number += 1;
                            let tab = cx.new(|cx| {
                                TabView::new(
                                    terminal,
                                    Some(fallback),
                                    this.benchmark,
                                    workspace_id,
                                    cx,
                                )
                            });
                            this.observe_tab(&tab, window, cx);
                            this.tabs.push(tab);
                            if origin.as_ref().is_some_and(|focus| focus.is_focused(window)) {
                                this.select_tab(this.tabs.len() - 1, window, cx);
                            }
                            this.reconcile_tab_picker(cx);
                            cx.emit(WorkspaceMetadataChanged);
                        }
                        Err(error) => this.error = Some(error.to_string()),
                    }
                    cx.notify();
                })
            });
        }));
        cx.notify();
    }

    /// Seed the initial tab of a newly created workspace (or additional benchmark splits).
    fn add_initial_seed(
        &mut self,
        directory: Option<std::path::PathBuf>,
        focus: bool,
        prepared: Option<(TerminalSeed, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<EntityId> {
        if cx.global::<Shutdowns>().quitting {
            return None;
        }
        if let Some(existing) = self.tabs.active().cloned() {
            return existing.update(cx, |tab, cx| {
                tab.add_seed_at(
                    None,
                    SplitAxis::Columns,
                    false,
                    directory,
                    focus,
                    prepared,
                    window,
                    cx,
                )
            });
        }
        let mut cells = if self.benchmark {
            CellMetrics::new(14.)
        } else {
            CellMetrics::new(cx.global::<Preferences>().font_size)
        };
        let (prepared, command_label) = match prepared.or_else(|| {
            cx.global_mut::<InitialCommand>()
                .0
                .take()
                .map(|(session, label)| (TerminalSeed::Session(session), label))
        }) {
            Some((session, label)) => (Some(session), label),
            None => (None, None),
        };
        let mut family: SharedString = if self.benchmark {
            FONT_FAMILY.into()
        } else {
            cx.global::<Preferences>().font_family.clone().into()
        };
        let prepared = match prepared {
            Some(TerminalSeed::Ready(prepared, inherited_cells, inherited_family)) => {
                cells = inherited_cells;
                family = inherited_family;
                Ok(prepared)
            }
            seed => {
                let session = if let Some(TerminalSeed::Session(session)) = seed {
                    Ok(session)
                } else if self.benchmark {
                    Session::benchmark_shell(80, 24)
                } else {
                    shell_history::shell(
                        80,
                        24,
                        directory
                            .as_deref()
                            .or(cx.global::<InitialDirectory>().0.as_deref()),
                        cx.global::<Preferences>().scrollback_bytes(),
                        None,
                    )
                };
                let settings = cx.global::<Preferences>();
                session.and_then(|session| {
                    TerminalView::prepare(
                        session,
                        settings.terminal_colors(),
                        settings.effective_palette(),
                    )
                })
            }
        };
        match prepared {
            Ok(prepared) => {
                self.error = None;
                let terminal = cx.new(|cx| {
                    let mut terminal = TerminalView::from_prepared(prepared, window, cx);
                    terminal.cells = cells;
                    terminal.font_family = family;
                    terminal
                });
                let term_id = terminal.entity_id();
                let workspace_id = cx.entity_id();
                let label = command_label.unwrap_or_else(|| format!("Terminal {}", self.next_number));
                self.next_number += 1;
                let tab = cx.new(|cx| {
                    TabView::new(terminal, Some(label), self.benchmark, workspace_id, cx)
                });
                self.observe_tab(&tab, window, cx);
                self.tabs.push(tab.clone());
                if focus {
                    tab.update(cx, |tab, cx| tab.focus(window, cx));
                }
                cx.notify();
                Some(term_id)
            }
            Err(error) => {
                self.error = Some(error.to_string());
                cx.notify();
                None
            }
        }
    }

    pub(crate) fn append_tab(
        &mut self,
        tab: Entity<TabView>,
        select: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let owner = cx.entity_id();
        tab.update(cx, |tab, cx| tab.set_workspace_owner(owner, cx));
        self.observe_tab(&tab, window, cx);
        self.tabs.push(tab);
        let last = self.tabs.len() - 1;
        if select {
            self.select_tab(last, window, cx);
        } else {
            self.reconcile_tab_picker(cx);
            cx.emit(WorkspaceMetadataChanged);
            cx.notify();
        }
    }

    pub(crate) fn remove_tab_entity(
        &mut self,
        target: EntityId,
        cx: &mut Context<Self>,
    ) -> Option<Entity<TabView>> {
        let index = self.tabs.iter().position(|tab| tab.entity_id() == target)?;
        if self
            .rename
            .as_ref()
            .is_some_and(|(editing_id, _)| *editing_id == target)
        {
            self.rename = None;
        }
        let removed = self.tabs.remove(index);
        self.tab_subscriptions.remove(&target);
        if self.tabs.is_empty() {
            self.event_lifetime.close();
            cx.emit(WorkspaceEmpty);
        } else {
            self.tab_scroll.scroll_to_item(self.tabs.active_index());
            self.reconcile_tab_picker(cx);
            cx.emit(WorkspaceMetadataChanged);
        }
        cx.notify();
        Some(removed)
    }

    fn remove_empty_tab(
        &mut self,
        tab: &Entity<TabView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other_focused = self
            .tabs
            .iter()
            .any(|candidate| candidate != tab && candidate.read(cx).is_focused(window, cx));
        if self.remove_tab_entity(tab.entity_id(), cx).is_none() {
            return;
        }
        if !other_focused && !self.tabs.is_empty() {
            self.focus(window, cx);
        }
    }

    fn break_pane_to_new_tab(
        &mut self,
        source_tab: &Entity<TabView>,
        terminal_id: EntityId,
        insert_before: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Shutdowns>().quitting || self.automation_busy(cx) {
            return;
        }
        let Some(source_index) = self.tabs.iter().position(|t| t == source_tab) else {
            return;
        };
        if source_tab.read(cx).terminals.len() < 2 {
            return;
        }
        let insertion = match insert_before {
            Some(target_tab) => {
                let Some(idx) = self.tabs.iter().position(|t| t.entity_id() == target_tab) else {
                    return;
                };
                idx
            }
            None => source_index + 1,
        };
        let Some(transfer) = source_tab.update(cx, |tab, cx| tab.take_terminal(terminal_id, cx))
        else {
            return;
        };
        let workspace_id = cx.entity_id();
        let new_tab = cx.new(|cx| TabView::from_transfer(transfer, workspace_id, cx));
        self.observe_tab(&new_tab, window, cx);
        let index = insertion.min(self.tabs.len());
        self.tabs.insert(index, new_tab);
        self.error = None;
        self.reconcile_tab_picker(cx);
        self.select_tab(index, window, cx);
    }

    fn break_outer_tab(
        &mut self,
        source_tab: &Entity<TabView>,
        axis: SplitAxis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Shutdowns>().quitting || self.tabs.len() < 2 {
            return;
        }
        if self.automation_busy(cx) {
            self.error = Some(
                "Finish pending tab or split creation and close editors before moving tabs.".into(),
            );
            cx.notify();
            return;
        }
        let Some(source_index) = self.tabs.iter().position(|t| t == source_tab) else {
            return;
        };
        let dest_index = if source_index > 0 {
            source_index - 1
        } else {
            1
        };
        let dest_tab = self.tabs[dest_index].clone();
        self.merge_tab_into_pane(&dest_tab, source_tab.entity_id(), None, axis, before, window, cx);
    }

    fn merge_tab_into_pane(
        &mut self,
        dest_tab: &Entity<TabView>,
        source_tab_id: EntityId,
        target_pane: Option<EntityId>,
        axis: SplitAxis,
        before: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if cx.global::<Shutdowns>().quitting || dest_tab.entity_id() == source_tab_id {
            return;
        }
        if self.automation_busy(cx) {
            self.error = Some(
                "Finish pending tab or split creation and close editors before moving tabs.".into(),
            );
            cx.notify();
            return;
        }
        let Some(source_tab) = self
            .tabs
            .iter()
            .find(|t| t.entity_id() == source_tab_id)
            .cloned()
        else {
            return;
        };
        if !self.tabs.iter().any(|t| t == dest_tab) {
            return;
        }
        let Some(dest_tree) = dest_tab.read(cx).pane_state.layout.as_ref() else {
            return;
        };
        let Some(source_tree) = source_tab.read(cx).pane_state.layout.as_ref() else {
            return;
        };
        let valid = match target_pane {
            Some(pane_id) => dest_tab
                .read(cx)
                .terminals
                .iter()
                .find(|t| t.entity_id() == pane_id)
                .is_some_and(|target| dest_tree.can_split_with_subtree(target, source_tree)),
            None => dest_tree.can_merge(source_tree),
        };
        if !valid {
            self.error = Some(format!(
                "Cannot split this pane: maximum nesting is {}",
                layout::MAX_SPLIT_DEPTH
            ));
            cx.notify();
            return;
        }
        let Some((incoming_tree, incoming_labels, focus_id)) =
            source_tab.update(cx, |tab, cx| tab.take_subtree(cx))
        else {
            return;
        };
        let result = dest_tab.update(cx, |dest, cx| {
            dest.absorb_subtree(
                target_pane,
                incoming_tree,
                incoming_labels,
                focus_id,
                axis,
                before,
                window,
                cx,
            )
        });
        if let Err(error) = result {
            self.error = Some(error.to_string());
            cx.notify();
            return;
        }
        self.remove_tab_entity(source_tab_id, cx);
        if let Some(dest_index) = self.tabs.iter().position(|t| t == dest_tab) {
            self.select_tab(dest_index, window, cx);
        }
    }

    fn drop_on_tab_strip(
        &mut self,
        item: &drag_item::DragItem,
        target: Option<EntityId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if item.scope != cx.entity_id() {
            return;
        }
        match item.kind {
            drag_item::DragKind::Tab => {
                let Some(from) = self.tabs.iter().position(|tab| tab.entity_id() == item.item)
                else {
                    return;
                };
                let to = match target {
                    Some(target) => {
                        let Some(index) = self.tabs.iter().position(|tab| tab.entity_id() == target)
                        else {
                            return;
                        };
                        index
                    }
                    None => self.tabs.len(),
                };
                let to = pane_view::tab_drop_index(from, to);
                if from != to {
                    let tab = self.tabs.remove(from);
                    self.tabs.insert(to, tab);
                    events::layout_reordered(cx);
                    self.reconcile_tab_picker(cx);
                    cx.emit(WorkspaceMetadataChanged);
                }
                self.select_tab(to, window, cx);
            }
            drag_item::DragKind::Pane => {
                let Some(source_tab) = self
                    .tabs
                    .iter()
                    .find(|tab| tab.entity_id() == item.container)
                    .cloned()
                else {
                    return;
                };
                if source_tab.read(cx).terminals.len() < 2 {
                    return;
                }
                if target.is_some() {
                    self.break_pane_to_new_tab(&source_tab, item.item, target, window, cx);
                } else {
                    if cx.global::<Shutdowns>().quitting || self.automation_busy(cx) {
                        return;
                    }
                    let Some(transfer) =
                        source_tab.update(cx, |tab, cx| tab.take_terminal(item.item, cx))
                    else {
                        return;
                    };
                    let workspace_id = cx.entity_id();
                    let new_tab = cx.new(|cx| TabView::from_transfer(transfer, workspace_id, cx));
                    self.append_tab(new_tab, true, window, cx);
                }
            }
            drag_item::DragKind::Workspace => {}
        }
    }

    fn dismiss_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self
            .tab_menu
            .as_ref()
            .is_some_and(|menu| menu.focus.is_focused(window));
        self.tab_menu = None;
        self.tab_menu_blur = None;
        if focused {
            self.focus(window, cx);
        }
        cx.notify();
    }

    fn show_tab_menu(
        &mut self,
        target: EntityId,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.close_prompt.is_some() || self.rename.is_some() {
            return;
        }
        let Some(index) = self.tabs.iter().position(|tab| tab.entity_id() == target) else {
            return;
        };
        self.select_tab(index, window, cx);
        let focus = cx.focus_handle();
        let token = focus.clone();
        self.tab_menu_blur = Some(cx.on_blur(&focus, window, move |this, _, cx| {
            if this
                .tab_menu
                .as_ref()
                .is_some_and(|menu| menu.focus == token)
            {
                this.tab_menu = None;
                this.tab_menu_blur = None;
                cx.notify();
            }
        }));
        focus.focus(window);
        let selected = self
            .tab_menu_enabled(target, cx)
            .iter()
            .position(|enabled| *enabled)
            .unwrap_or(0);
        self.tab_menu = Some(WorkspaceTabMenu {
            target,
            position,
            focus,
            selected,
            scroll: ScrollHandle::new(),
            typeahead: Default::default(),
        });
        cx.notify();
    }

    fn show_active_tab_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(target) = self.tabs.active().map(Entity::entity_id) else {
            return;
        };
        let bounds = self.tab_scroll.bounds();
        self.show_tab_menu(target, point(bounds.left(), bounds.bottom()), window, cx);
    }

    fn finished_tab_count(&self, keep: EntityId, cx: &App) -> usize {
        self.tabs
            .iter()
            .filter(|tab| tab.entity_id() != keep && tab.read(cx).all_finished(cx))
            .count()
    }

    fn tab_menu_enabled(&self, target: EntityId, cx: &App) -> [bool; TAB_MENU_LABELS.len()] {
        let Some(index) = self.tabs.iter().position(|tab| tab.entity_id() == target) else {
            return [false; TAB_MENU_LABELS.len()];
        };
        let quitting = cx.global::<Shutdowns>().quitting;
        let tab = self.tabs[index].read(cx);
        let batch_available = self.spawning_tab.is_none() && tab.spawning_split.is_none();
        let can_split = !quitting
            && tab.spawning_split.is_none()
            && tab
                .active_terminal()
                .is_some_and(|t| tab.pane_state.layout.as_ref().is_some_and(|tree| tree.can_split(t)));
        let (has_dir, local) = tab
            .active_terminal()
            .map(|t| {
                let t = t.read(cx);
                let local = t.session.remote_destination().is_none();
                (local || t.remote_directory_label.is_some(), local)
            })
            .unwrap_or((false, false));
        [
            batch_available && !quitting,
            can_split,
            can_split,
            true,
            has_dir,
            local,
            index > 0,
            index + 1 < self.tabs.len(),
            true,
            batch_available && self.tabs.len() > 1,
            batch_available && index + 1 < self.tabs.len(),
            batch_available && self.finished_tab_count(target, cx) > 0,
            true,
        ]
    }

    fn activate_tab_menu(&mut self, item: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.tab_menu.clone() else {
            return;
        };
        if !self
            .tab_menu_enabled(menu.target, cx)
            .get(item)
            .copied()
            .unwrap_or(false)
        {
            return;
        }
        self.dismiss_tab_menu(window, cx);
        let Some(index) = self.tabs.iter().position(|tab| tab.entity_id() == menu.target) else {
            return;
        };
        self.select_tab(index, window, cx);
        let tab = self.tabs[index].clone();
        match item {
            0 => self.add_tab(true, window, cx),
            1 => tab.update(cx, |tab, cx| tab.add_split(SplitAxis::Columns, window, cx)),
            2 => tab.update(cx, |tab, cx| tab.add_split(SplitAxis::Rows, window, cx)),
            3 => self.edit_tab(false, window, cx),
            4 => {
                if let Some(terminal) = tab.read(cx).active_terminal().cloned() {
                    terminal.update(cx, |t, cx| t.lookup_working_directory(true, cx));
                }
            }
            5 => {
                if let Some(terminal) = tab.read(cx).active_terminal().cloned() {
                    terminal.update(cx, |t, cx| t.lookup_working_directory(false, cx));
                }
            }
            6 => self.reorder_tab(-1, cx),
            7 => self.reorder_tab(1, cx),
            8 => self.close_tab(index, window, cx),
            9 => self.close_tabs(pane_view::TabCloseScope::Others, window, cx),
            10 => self.close_tabs(pane_view::TabCloseScope::Right, window, cx),
            11 => self.close_tabs(pane_view::TabCloseScope::Finished, window, cx),
            12 => self.edit_tab(true, window, cx),
            _ => {}
        }
    }

    fn tab_menu_element(
        &self,
        menu: WorkspaceTabMenu,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let enabled = self.tab_menu_enabled(menu.target, cx);
        let target_tab = self.tabs.iter().find(|tab| tab.entity_id() == menu.target);
        let title = target_tab
            .map(|tab| tab.read(cx).tab_title(cx))
            .unwrap_or_else(|| "Unavailable tab".into());
        let inherits_ssh = target_tab
            .and_then(|tab| tab.read(cx).live_ssh_destination(cx))
            .is_some();
        let focus = target_tab
            .and_then(|tab| tab.read(cx).active_terminal())
            .map(|t| t.read(cx).focus.clone());
        let actions: [Option<Box<dyn Action>>; TAB_MENU_LABELS.len()] = [
            Some(Box::new(NewTab)),
            Some(Box::new(Split)),
            Some(Box::new(SplitBelow)),
            Some(Box::new(RenameTab)),
            Some(Box::new(CopyWorkingDirectory)),
            Some(Box::new(RevealWorkingDirectory)),
            Some(Box::new(MoveTabLeft)),
            Some(Box::new(MoveTabRight)),
            None,
            Some(Box::new(CloseOtherTabs)),
            Some(Box::new(CloseTabsToRight)),
            Some(Box::new(CloseFinishedTabs)),
            None,
        ];
        let hints: Vec<_> = actions
            .iter()
            .map(|action| {
                action.as_ref().and_then(|action| {
                    focus
                        .as_ref()
                        .and_then(|focus| shortcuts::hint(action.as_ref(), focus, window))
                })
            })
            .collect();
        deferred(
            anchored()
                .position(menu.position)
                .snap_to_window()
                .child(
                    tab_presentation::menu_frame(window)
                        .track_focus(&menu.focus)
                        .key_context("TabMenu")
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                            this.dismiss_tab_menu(window, cx)
                        }))
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Middle, |_, _, cx| cx.stop_propagation())
                        .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
                        .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                        .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                            let Some(target) = this.tab_menu.as_ref().map(|menu| menu.target)
                            else {
                                return;
                            };
                            let enabled = this.tab_menu_enabled(target, cx);
                            let menu = this.tab_menu.as_mut().expect("open tab menu");
                            let modifiers = event.keystroke.modifiers;
                            let typed = if !modifiers.control
                                && !modifiers.alt
                                && !modifiers.platform
                                && !modifiers.function
                            {
                                menu.typeahead.select(
                                    &event.keystroke.key,
                                    TAB_MENU_LABELS,
                                    &enabled,
                                    menu.selected,
                                    std::time::Instant::now(),
                                )
                            } else {
                                None
                            };
                            match crate::menu_navigation::action_key(&event.keystroke).unwrap_or("")
                            {
                                "up" | "down" | "home" | "end" => {
                                    if let Some(selected) = crate::menu_navigation::navigate(
                                        &event.keystroke.key,
                                        menu.selected,
                                        &enabled,
                                    ) {
                                        menu.selected = selected;
                                    }
                                }
                                "enter" | "space" => {
                                    let selected = menu.selected;
                                    this.activate_tab_menu(selected, window, cx);
                                }
                                "escape" => this.dismiss_tab_menu(window, cx),
                                _ => {
                                    if let Some(selected) = typed {
                                        menu.selected = selected;
                                    }
                                }
                            }
                            if let Some(menu) = &this.tab_menu {
                                menu.scroll.scroll_to_item(menu.selected);
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }))
                        .child(crate::workspace_menu_view::target_header(
                            title.into(),
                            "Terminal tab",
                        ))
                        .child(
                            div()
                                .id("tab-menu-scroll")
                                .max_h((window.viewport_size().height - px(90.)).max(px(1.)))
                                .overflow_y_scroll()
                                .track_scroll(&menu.scroll)
                                .children(TAB_MENU_LABELS.iter().enumerate().map(
                                    |(index, label)| {
                                        let label = if index == 0 && inherits_ssh {
                                            "New SSH Tab".to_owned()
                                        } else if index == 11 {
                                            format!(
                                                "Close Finished Tabs ({})…",
                                                self.finished_tab_count(menu.target, cx)
                                            )
                                        } else {
                                            (*label).to_owned()
                                        };
                                        tab_presentation::menu_row(
                                            index,
                                            matches!(index, 3 | 6 | 8 | 12),
                                        )
                                        .when(enabled[index] && (8..12).contains(&index), |row| {
                                            row.text_color(crate::chrome_style::danger())
                                        })
                                        .when(enabled[index], |row| {
                                            row.cursor_pointer()
                                                .when(index == menu.selected, |row| {
                                                    row.bg(crate::chrome_style::selected())
                                                })
                                                .on_mouse_move(cx.listener(
                                                    move |this, _, _, cx| {
                                                        if let Some(menu) = &mut this.tab_menu
                                                            && menu.selected != index
                                                        {
                                                            menu.selected = index;
                                                            cx.notify();
                                                        }
                                                    },
                                                ))
                                        })
                                        .when(!enabled[index], |row| {
                                            row.text_color(crate::chrome_style::muted())
                                        })
                                        .on_click(cx.listener(
                                            move |this, event: &ClickEvent, window, cx| {
                                                if event.standard_click() {
                                                    this.activate_tab_menu(index, window, cx);
                                                }
                                                cx.stop_propagation();
                                            },
                                        ))
                                        .child(div().flex_1().min_w_0().truncate().child(label))
                                        .when_some(
                                            hints.get(index).cloned().flatten(),
                                            |row, hint| {
                                                row.child(
                                                    crate::keycap::binding(("tab-menu-shortcut", index), hint),
                                                )
                                            },
                                        )
                                    },
                                )),
                        ),
                ),
        )
        .with_priority(2)
        .into_any_element()
    }

    fn dismiss_tab_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let origin = self.tab_picker_origin.take();
        self.tab_picker = None;
        self.tab_picker_blur = None;
        if let Some(origin) = origin {
            origin.focus(window);
        } else {
            self.focus(window, cx);
        }
        cx.notify();
    }

    fn show_tab_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() || self.rename.is_some() || self.close_prompt.is_some() {
            return;
        }
        if let Some((input, _, _)) = &self.tab_picker {
            input.read(cx).focus.focus(window);
            return;
        }
        let input = cx.new(|cx| {
            let mut input = text_field::TextField::new("", cx);
            input.placeholder = Some("Search tabs by name or directory…");
            input
        });
        let focus = input.read(cx).focus.clone();
        let token = focus.clone();
        self.tab_picker_blur = Some(cx.on_blur(&focus, window, move |this, _, cx| {
            if this
                .tab_picker
                .as_ref()
                .is_some_and(|(input, _, _)| input.read(cx).focus == token)
            {
                this.tab_picker = None;
                this.tab_picker_origin = None;
                this.tab_picker_blur = None;
                cx.notify();
            }
        }));
        self.tab_picker_origin = window.focused(cx);
        let scroll = ListState::new(self.tabs.len(), ListAlignment::Top, px(96.));
        scroll.scroll_to(ListOffset {
            item_ix: self.tabs.active_index(),
            offset_in_item: px(0.),
        });
        focus.focus(window);
        cx.subscribe_in(
            &input,
            window,
            |this, _, event: &text_field::EditEvent, window, cx| {
                match event {
                    text_field::EditEvent::Changed(_) => {
                        let matches = this.matching_tabs(cx);
                        let first = matches.first().map(|index| this.tabs[*index].entity_id());
                        if let Some((_, selected, scroll)) = &mut this.tab_picker {
                            *selected = first;
                            scroll.reset(matches.len());
                        }
                        this.tab_picker_selected_row = 0;
                    }
                    text_field::EditEvent::Submitted { .. } => {
                        if let Some((_, selected, _)) = &this.tab_picker {
                            let matches = this.matching_tabs(cx);
                            if let Some(index) = matches
                                .iter()
                                .find(|index| Some(this.tabs[**index].entity_id()) == *selected)
                                .copied()
                            {
                                if index == this.tabs.active_index()
                                    && let Some((_, input)) = &this.rename
                                {
                                    input.read(cx).focus.focus(window);
                                    return;
                                }
                                this.select_tab(index, window, cx);
                            }
                        }
                    }
                    text_field::EditEvent::Cancelled => this.dismiss_tab_picker(window, cx),
                }
                cx.notify();
            },
        )
        .detach();
        self.tab_picker = Some((input, self.tabs.active().map(Entity::entity_id), scroll));
        self.tab_picker_selected_row = self.tabs.active_index();
        cx.notify();
    }

    fn matching_tabs(&self, cx: &App) -> Vec<usize> {
        let query = self
            .tab_picker
            .as_ref()
            .map(|(input, _, _)| input.read(cx).value().to_lowercase())
            .unwrap_or_default();
        let words: Vec<_> = query.split_whitespace().collect();
        if words.is_empty() {
            return (0..self.tabs.len()).collect();
        }
        let mut matches: Vec<_> = (0..self.tabs.len())
            .filter_map(|index| {
                let tab = self.tabs[index].read(cx);
                let title = tab.tab_search_title(cx).to_lowercase();
                let directory = tab
                    .cached_directory(cx)
                    .map(|path| path.to_string_lossy().to_lowercase())
                    .unwrap_or_default();
                palette_match::tab_score(index + 1, &title, &directory, &words)
                    .map(|score| (score, index))
            })
            .collect();
        matches.sort_unstable_by_key(|(score, index)| (*score, *index));
        matches.into_iter().map(|(_, index)| index).collect()
    }

    fn reconcile_tab_picker(&mut self, cx: &App) {
        let Some((_, selected, _)) = &self.tab_picker else {
            return;
        };
        let selected = *selected;
        let matches = self.matching_tabs(cx);
        if let Some((_, _, scroll)) = &self.tab_picker {
            pane_view::refresh_tab_picker_list(scroll, matches.len());
        }
        if let Some(row) = matches
            .iter()
            .position(|index| Some(self.tabs[*index].entity_id()) == selected)
        {
            if let Some((_, _, scroll)) = &self.tab_picker {
                pane_view::reveal_reordered_tab(scroll, &mut self.tab_picker_selected_row, row);
            }
            return;
        }
        let row = self
            .tab_picker_selected_row
            .min(matches.len().saturating_sub(1));
        let replacement = matches.get(row).map(|index| self.tabs[*index].entity_id());
        if selected == replacement {
            return;
        }
        if let Some((_, selected, scroll)) = &mut this_picker(&mut self.tab_picker) {
            *selected = replacement;
            if !matches.is_empty() {
                crate::list_navigation::reveal(scroll, row);
            }
        }
        self.tab_picker_selected_row = row;
    }

    fn render_tab_picker_row(
        &mut self,
        index: usize,
        selected: Option<EntityId>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(tab) = self.tabs.get(index) else {
            return div().into_any_element();
        };
        let id = tab.entity_id();
        let tab_read = tab.read(cx);
        let title: SharedString = tab_read.tab_search_title(cx).into();
        let directory: Option<SharedString> = tab_read
            .cached_directory(cx)
            .map(|path| path.to_string_lossy().into_owned().into());
        let hint: SharedString = directory
            .as_ref()
            .map(|directory| format!("{title}\n{directory}").into())
            .unwrap_or_else(|| title.clone());
        let attention = tab_read.needs_attention(cx);
        let query = self
            .tab_picker
            .as_ref()
            .map(|(input, _, _)| input.read(cx).value())
            .unwrap_or("");
        let highlighted = |text: SharedString| {
            let ranges = palette_match::fuzzy_highlights(&text, query);
            StyledText::new(text).with_highlights(ranges.into_iter().map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(crate::chrome_style::accent().into()),
                        font_weight: Some(FontWeight::BOLD),
                        ..Default::default()
                    },
                )
            }))
        };
        div()
            .id(("choose-tab", id))
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_2()
            .px_3()
            .h(px(52.))
            .text_sm()
            .line_height(px(20.))
            .cursor_pointer()
            .tooltip(move |_, cx| cx.new(|_| pane_view::ControlHint(hint.clone())).into())
            .when(Some(id) == selected, |row| {
                row.bg(crate::chrome_style::selected())
            })
            .hover(|row| row.bg(crate::chrome_style::selected_hover()))
            .child(div().w(px(16.)).flex_shrink_0().child(
                if index == self.tabs.active_index() {
                    "✓"
                } else {
                    ""
                },
            ))
            .child(
                div()
                    .w(px(24.))
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(crate::chrome_style::muted())
                    .child((index + 1).to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().truncate().child(highlighted(title)))
                    .when_some(directory, |column, directory| {
                        column.child(
                            div()
                                .text_xs()
                                .line_height(px(16.))
                                .text_color(crate::chrome_style::muted())
                                .truncate()
                                .child(highlighted(directory)),
                        )
                    }),
            )
            .when(attention, |row| {
                row.child(
                    div()
                        .w(px(6.))
                        .h(px(6.))
                        .rounded_full()
                        .bg(crate::chrome_style::warning()),
                )
            })
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if !event.standard_click() {
                    return;
                }
                cx.stop_propagation();
                if let Some(index) = this.tabs.iter().position(|tab| tab.entity_id() == id) {
                    this.select_tab(index, window, cx);
                }
            }))
            .into_any_element()
    }

    fn edit_tab(&mut self, color: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((_, input)) = &self.rename {
            input.read(cx).focus.focus(window);
            return;
        }
        let Some(tab) = self.tabs.active().cloned() else {
            return;
        };
        let id = tab.entity_id();
        let name = if color {
            tab.read(cx)
                .tab_color
                .map(|value| format!("#{value:06X}"))
                .unwrap_or_default()
        } else {
            tab.read(cx).custom_title.clone().unwrap_or_default()
        };
        self.editing_tab_color = color;
        let input = cx.new(|cx| if color {
            text_field::TextField::new(&name, cx)
        } else {
            text_field::TextField::title(&name, window, cx)
        });
        if !color {
            self.tab_scroll.scroll_to_item(self.tabs.active_index());
        }
        cx.subscribe_in(
            &input,
            window,
            move |this, source, event: &text_field::EditEvent, window, cx| {
                if !this.rename.as_ref().is_some_and(|(_, input)| input == source) {
                    return;
                }
                match event {
                    text_field::EditEvent::Submitted { text, .. } => {
                        let tab_color = if color {
                            match rmux_core::workspace_lifecycle::parse_workspace_color(text) {
                                Ok(value) => value,
                                Err(_) => {
                                    this.error = Some(
                                        "Use #RRGGBB, a preset, or leave empty to reset the tab color"
                                            .into(),
                                    );
                                    cx.notify();
                                    return;
                                }
                            }
                        } else {
                            None
                        };
                        if !color
                            && rmux_core::tabs::custom_title_length(text)
                                > rmux_core::tabs::CUSTOM_TITLE_LIMIT
                        {
                            return;
                        }
                        if let Some(target_tab) =
                            this.tabs.iter().find(|t| t.entity_id() == id).cloned()
                        {
                            let title = rmux_core::tabs::custom_title(text);
                            target_tab.update(cx, |tab, cx| {
                                if color {
                                    if tab.tab_color == tab_color {
                                        return;
                                    }
                                    tab.tab_color = tab_color;
                                } else {
                                    if tab.custom_title == title {
                                        return;
                                    }
                                    tab.custom_title = title;
                                    if let Some(active) = tab.active_terminal_id() {
                                        events::publish("surface.title_changed", active, None, cx);
                                    }
                                }
                                cx.emit(pane_view::PaneMetadataChanged);
                                cx.notify();
                            });
                        }
                    }
                    text_field::EditEvent::Cancelled => {}
                    text_field::EditEvent::Changed(_) => {
                        cx.notify();
                        return;
                    }
                }
                this.rename = None;
                this.error = None;
                if color || source.read(cx).focus.is_focused(window) {
                    this.focus(window, cx);
                }
                cx.notify();
            },
        )
        .detach();
        input.read(cx).focus.focus(window);
        self.rename = Some((id, input));
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index).cloned() else {
            return;
        };
        let tab_read = tab.read(cx);
        if tab_read.terminals.len() == 1 {
            tab.update(cx, |tab, cx| tab.close_active_pane(window, cx));
            return;
        }
        if !cx
            .global::<ClosePolicy>()
            .confirms(true, || tab.read(cx).has_active_work(cx))
        {
            self.close_tab_confirmed(index, window, cx);
            return;
        }
        if self.close_prompt.is_some() {
            return;
        }
        let id = tab.entity_id();
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        self.close_prompt = Some(id);
        let title = format!(
            "Close “{}”?",
            crate::close_policy::display_name(&tab.read(cx).tab_title(cx))
        );
        let count = tab.read(cx).terminals.len();
        let mut reports = ReportedWork::default();
        reports.include_tab(tab.read(cx), cx);
        let detail = reports.detail(format!(
            "Closing this tab stops its {count} split terminals and discards their output history."
        ));
        let answer = window.prompt(
            PromptLevel::Warning,
            &title,
            Some(&detail),
            &["Cancel", "Close Tab"],
            cx,
        );
        cx.spawn_in(window, async move |entity, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            let _ = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    if this.close_prompt != Some(id) {
                        return;
                    }
                    this.close_prompt = None;
                    if confirmed
                        && let Some(index) = this.tabs.iter().position(|t| t.entity_id() == id)
                    {
                        this.close_tab_confirmed(index, window, cx);
                    }
                })
            });
        })
        .detach();
    }

    fn close_tab_confirmed(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let target_id = self.tabs[index].entity_id();
        if self
            .tab_menu
            .as_ref()
            .is_some_and(|menu| menu.target == target_id)
        {
            self.dismiss_tab_menu(window, cx);
        }
        let closing_editor = self
            .rename
            .as_ref()
            .is_some_and(|(editing, _)| *editing == target_id);
        let editor_focused = closing_editor
            && self
                .rename
                .as_ref()
                .is_some_and(|(_, input)| input.read(cx).focus.contains_focused(window, cx));
        if closing_editor {
            self.rename = None;
        }
        let replace_focus = editor_focused || self.tabs[index].read(cx).is_focused(window, cx);
        self.tabs[index].read(cx).request_process_close(cx);
        let removed = self.tabs.remove(index);
        self.tab_subscriptions.remove(&removed.entity_id());
        self.reconcile_tab_picker(cx);
        cx.emit(WorkspaceMetadataChanged);
        if self.tabs.is_empty() {
            self.event_lifetime.close();
            cx.emit(WorkspaceEmpty);
        } else {
            self.tab_scroll.scroll_to_item(self.tabs.active_index());
            if replace_focus {
                self.focus(window, cx);
            }
        }
        cx.notify();
    }

    fn close_tabs(
        &mut self,
        scope: pane_view::TabCloseScope,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.automation_busy(cx) || cx.global::<Shutdowns>().quitting {
            return;
        }
        let Some((keep, targets)) = self.tabs.close_targets(scope, Entity::entity_id, |tab| {
            tab.read(cx).all_finished(cx)
        }) else {
            return;
        };
        if targets.is_empty() {
            return;
        }
        let confirms = cx.global::<ClosePolicy>().confirms(true, || {
            self.tabs
                .iter()
                .filter(|tab| targets.contains(&tab.entity_id()))
                .any(|tab| tab.read(cx).has_active_work(cx))
        });
        if !confirms {
            self.close_tab_targets(keep, &targets, window, cx);
            return;
        }
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        self.close_prompt = Some(keep);
        let (title, button, description) = match scope {
            pane_view::TabCloseScope::Others => (
                "Close other terminal tabs?",
                "Close Other Tabs",
                "other terminal tabs in this workspace",
            ),
            pane_view::TabCloseScope::Right => (
                "Close tabs to the right?",
                "Close Tabs to the Right",
                "terminal tabs to the right of the current tab",
            ),
            pane_view::TabCloseScope::Finished => (
                "Close finished terminal tabs?",
                "Close Finished Tabs",
                "finished terminal tabs in this workspace",
            ),
        };
        let consequence = match scope {
            pane_view::TabCloseScope::Finished => "Their output history will be discarded.",
            _ => "Their processes will stop and output history will be discarded.",
        };
        let keeper = self
            .tabs
            .iter()
            .find(|tab| tab.entity_id() == keep)
            .map(|tab| crate::close_policy::display_name(&tab.read(cx).tab_title(cx)))
            .unwrap_or_else(|| "Current tab".into());
        let mut reports = ReportedWork::default();
        for tab in self.tabs.iter().filter(|tab| targets.contains(&tab.entity_id())) {
            reports.include_tab(tab.read(cx), cx);
        }
        let detail = reports.detail(format!(
            "Close {} {description}? {consequence} “{keeper}” will remain open.",
            targets.len()
        ));
        let answer = window.prompt(
            PromptLevel::Warning,
            title,
            Some(&detail),
            &["Cancel", button],
            cx,
        );
        cx.spawn_in(window, async move |entity, cx| {
            let confirmed = matches!(answer.await, Ok(1));
            drop(permit);
            let _ = cx.update(|window, cx| {
                entity.update(cx, |this, cx| {
                    if this.close_prompt != Some(keep) {
                        return;
                    }
                    this.close_prompt = None;
                    if confirmed {
                        this.close_tab_targets(keep, &targets, window, cx);
                    }
                })
            });
        })
        .detach();
    }

    fn close_tab_targets(
        &mut self,
        keep: EntityId,
        targets: &[EntityId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current: Vec<_> = self.tabs.iter().map(Entity::entity_id).collect();
        let indices = pane_view::other_tab_close_indices(&current, keep, targets);
        if indices.is_empty() {
            return;
        }
        let selected = self.tabs.active().map(Entity::entity_id);
        let closing_editor = indices.contains(&self.tabs.active_index()) && self.rename.is_some();
        let editor_focused = closing_editor
            && self
                .rename
                .as_ref()
                .is_some_and(|(_, input)| input.read(cx).focus.contains_focused(window, cx));
        if closing_editor {
            self.rename = None;
        }
        let replace_focus =
            editor_focused || indices.iter().any(|i| self.tabs[*i].read(cx).is_focused(window, cx));
        for index in indices {
            self.tabs[index].read(cx).request_process_close(cx);
            let removed = self.tabs.remove(index);
            self.tab_subscriptions.remove(&removed.entity_id());
        }
        let selected_index = self
            .tabs
            .iter()
            .position(|tab| Some(tab.entity_id()) == selected)
            .or_else(|| self.tabs.iter().position(|tab| tab.entity_id() == keep))
            .expect("batch close preserves its keeper");
        self.tabs.select(selected_index);
        self.tab_scroll.scroll_to_item(self.tabs.active_index());
        self.reconcile_tab_picker(cx);
        if replace_focus {
            self.focus(window, cx);
        }
        cx.emit(WorkspaceMetadataChanged);
        cx.notify();
    }

    fn dump_metrics(&mut self, window: &Window, cx: &mut Context<Self>) {
        if cx.global::<diagnostics::ExportState>().0 {
            return;
        }
        let Some(path) = diagnostics::destination() else {
            return;
        };
        let timestamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        let mut output = String::new();
        for entity in self
            .tabs
            .iter()
            .flat_map(|tab| &tab.read(cx).terminals)
        {
            let view = entity.read(cx);
            if let Some(metrics) = &view.metrics {
                output.push_str(&metrics.snapshot(
                    timestamp,
                    view.session.output_bytes(),
                    view.focus.is_focused(window),
                    window.is_window_active(),
                    &view.frame,
                    view.session.try_memory_usage().ok().flatten(),
                ));
            }
        }
        cx.global_mut::<diagnostics::ExportState>().0 = true;
        let executor = cx.background_executor().clone();
        cx.spawn(async move |entity, cx| {
            let result = executor
                .spawn(async move {
                    use std::io::Write;
                    std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(path)
                        .and_then(|mut file| file.write_all(output.as_bytes()))
                })
                .await;
            let _ = cx.update(|cx| {
                cx.global_mut::<diagnostics::ExportState>().0 = false;
                if let Err(error) = result {
                    let _ = entity.update(cx, |view, cx| {
                        view.error = Some(format!("Write render metrics: {error}"));
                        cx.notify();
                    });
                }
            });
        })
        .detach();
    }
}

fn this_picker(
    picker: &mut Option<(Entity<text_field::TextField>, Option<EntityId>, ListState)>,
) -> Option<&mut (Entity<text_field::TextField>, Option<EntityId>, ListState)> {
    picker.as_mut()
}

impl crate::tab_actions::TabCommandHost for Workspace {
    fn select_tab_number(&mut self, number: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(index) = number.checked_sub(1) {
            self.select_tab(index, window, cx);
        }
    }
    fn run_tab_command(
        &mut self,
        command: rmux_core::commands::CommandId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use rmux_core::commands::CommandId;
        match command {
            CommandId::ShowTabMenu => self.show_active_tab_menu(window, cx),
            CommandId::NewTab => self.add_tab(true, window, cx),
            CommandId::RenameTab => self.edit_tab(false, window, cx),
            CommandId::CloseOtherTabs => {
                self.close_tabs(pane_view::TabCloseScope::Others, window, cx)
            }
            CommandId::CloseTabsToRight => {
                self.close_tabs(pane_view::TabCloseScope::Right, window, cx)
            }
            CommandId::NextTab => self.cycle_tab(1, window, cx),
            CommandId::PreviousTab => self.cycle_tab(-1, window, cx),
            CommandId::MoveTabLeft => self.reorder_tab(-1, cx),
            CommandId::MoveTabRight => self.reorder_tab(1, cx),
            CommandId::ClosePane => {
                if let Some(tab) = self.tabs.active().cloned() {
                    tab.update(cx, |tab, cx| tab.close_active_pane(window, cx));
                }
            }
            _ => {}
        }
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        for (index, tab) in self.tabs.iter().enumerate() {
            if index != self.tabs.active_index() {
                tab.update(cx, |tab, cx| tab.release_render_caches(cx));
            }
        }
        let control_focus = self
            .active_tab()
            .and_then(|tab| tab.read(cx).active_terminal())
            .map(|terminal| terminal.read(cx).focus.clone());
        let focused = window.is_window_active() && self.is_focused(window, cx);
        let controls_on_hover = cx.global::<Preferences>().controls_on_hover;
        let inherits_ssh = self
            .active_tab()
            .and_then(|tab| tab.read(cx).live_ssh_destination(cx))
            .is_some();

        div()
            .size_full()
            .relative()
            .text_color(crate::chrome_style::foreground())
            .flex()
            .flex_col()
            .min_w_0()
            .min_h_0()
            .on_action(cx.listener(|this, _: &NewLocalTab, window, cx| {
                this.add_tab(false, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CloseFinishedTabs, window, cx| {
                this.close_tabs(pane_view::TabCloseScope::Finished, window, cx)
            }))
            .on_action(cx.listener(|this, _: &CancelNewTab, _, cx| this.cancel_tab_launch(cx)))
            .on_action(cx.listener(|this, _: &ShowTabPicker, window, cx| {
                this.show_tab_picker(window, cx)
            }))
            .on_action(cx.listener(|view, _: &DumpRenderMetrics, window, cx| {
                view.dump_metrics(window, cx)
            }))
            .map(|root| crate::tab_actions::bind(root, cx))
            .when(!self.benchmark, |root| {
                let scope = cx.entity_id();
                root.child(
                    crate::tab_presentation::strip()
                        .group("pane-controls")
                        .child(
                            crate::tab_presentation::tab_row("tabs")
                                .overflow_x_scroll()
                                .track_scroll(&self.tab_scroll)
                                .children(self.tabs.iter().enumerate().map(|(index, tab)| {
                                    let target = tab.entity_id();
                                    if !self.editing_tab_color
                                        && let Some((id, input)) = &self.rename
                                        && *id == target
                                    {
                                        return crate::tab_presentation::editing_tab(("tab", target), input.clone(), cx)
                                            .debug_selector(|| "inline-tab-title".into());
                                    }
                                    let tab_read = tab.read(cx);
                                    let label: SharedString = tab_read.tab_title(cx).into();
                                    let display_title = label.clone();
                                    let color = tab_read.tab_color;
                                    let attention = tab_read.needs_attention(cx);
                                    let finished = tab_read.all_finished(cx);
                                    let active_terminal = tab_read.active_terminal().cloned();
                                    let hint_workspace = cx.entity().downgrade();

                                    crate::tab_presentation::tab(
                                        ("tab", target),
                                        index == self.tabs.active_index(),
                                        focused,
                                        color,
                                    )
                                    .debug_selector(move || format!("outer-tab-{index}"))
                                    .on_drag(
                                        drag_item::DragItem {
                                            kind: drag_item::DragKind::Tab,
                                            scope,
                                            container: scope,
                                            item: target,
                                            label,
                                        },
                                        |item, _, _, cx| drag_item::begin(item, cx),
                                    )
                                    .can_drop(move |item, _, _| {
                                        item.downcast_ref::<drag_item::DragItem>().is_some_and(
                                            |item| {
                                                item.scope == scope
                                                    && ((item.kind == drag_item::DragKind::Tab
                                                        && item.item != target)
                                                        || item.kind == drag_item::DragKind::Pane)
                                            },
                                        )
                                    })
                                    .drag_over(move |style, item: &drag_item::DragItem, _, _| {
                                        if item.scope == scope
                                            && ((item.kind == drag_item::DragKind::Tab
                                                && item.item != target)
                                                || item.kind == drag_item::DragKind::Pane)
                                        {
                                            style
                                                .bg(crate::chrome_style::elevated())
                                                .border_color(crate::chrome_style::accent())
                                        } else {
                                            style
                                        }
                                    })
                                    .on_drop(cx.listener(
                                        move |this, item: &drag_item::DragItem, window, cx| {
                                            this.drop_on_tab_strip(item, Some(target), window, cx)
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |this, event: &MouseDownEvent, window, cx| {
                                                this.show_tab_menu(
                                                    target,
                                                    event.position,
                                                    window,
                                                    cx,
                                                );
                                                cx.stop_propagation();
                                            },
                                        ),
                                    )
                                    .on_click(cx.listener(
                                        move |this, event: &ClickEvent, window, cx| {
                                            if !event.standard_click() {
                                                return;
                                            }
                                            let Some(index) = this
                                                .tabs
                                                .iter()
                                                .position(|t| t.entity_id() == target)
                                            else {
                                                return;
                                            };
                                            this.select_tab(index, window, cx);
                                            if matches!(event, ClickEvent::Mouse(mouse) if mouse.down.click_count == 2)
                                                && let Some(tab) = this.tabs.get(index).cloned()
                                            {
                                                tab.update(cx, |tab, cx| tab.toggle_zoom(window, cx));
                                            }
                                        },
                                    ))
                                    .on_mouse_down(
                                        MouseButton::Middle,
                                        cx.listener(move |this, _, window, cx| {
                                            cx.stop_propagation();
                                            if let Some(index) = this
                                                .tabs
                                                .iter()
                                                .position(|t| t.entity_id() == target)
                                            {
                                                this.close_tab(index, window, cx);
                                            }
                                        }),
                                    )
                                    .when(attention, |pill| {
                                        pill.child(
                                            div()
                                                .w(px(6.))
                                                .h(px(6.))
                                                .flex_shrink_0()
                                                .rounded_full()
                                                .bg(crate::chrome_style::warning()),
                                        )
                                    })
                                    .when_some(
                                        active_terminal.as_ref().and_then(|t| {
                                            let view = t.read(cx);
                                            view.program_status
                                                .as_ref()
                                                .filter(|_| view.process_exit.is_none())
                                                .map(|status| (t.downgrade(), status.clone()))
                                        }),
                                        |pill, (source, status)| {
                                            let record = &status.record;
                                            let (label, tint) = pane_view::task_badge(record);
                                            let mut text = if record.app == "Claude" {
                                                format!("Claude · {label}")
                                            } else {
                                                label.to_owned()
                                            };
                                            if let Some(percent) = record.progress {
                                                text.push_str(&format!(" {percent}%"));
                                            }
                                            if status.count > 1 {
                                                text.push_str(&format!(" +{}", status.count - 1));
                                            }
                                            pill.child(
                                                div()
                                                    .id(("program-status", target))
                                                    .text_xs()
                                                    .flex_shrink_0()
                                                    .text_color(rgb(tint))
                                                    .tooltip(move |_, cx| {
                                                        let detail = source
                                                            .upgrade()
                                                            .and_then(|terminal| {
                                                                let terminal = terminal.read(cx);
                                                                let record = &terminal
                                                                    .program_status
                                                                    .as_ref()?
                                                                    .record;
                                                                let label = if terminal
                                                                    .process_exit
                                                                    .is_some()
                                                                {
                                                                    "Last reported status"
                                                                } else {
                                                                    pane_view::task_badge(record).0
                                                                };
                                                                Some(format!(
                                                                    "{label} · {} · {}\n{}",
                                                                    record.app,
                                                                    record.title,
                                                                    record.message
                                                                ))
                                                            })
                                                            .unwrap_or_else(|| {
                                                                "Task status unavailable".to_owned()
                                                            });
                                                        cx.new(|_| {
                                                            pane_view::ControlHint(detail.into())
                                                        })
                                                        .into()
                                                    })
                                                    .child(text),
                                            )
                                        },
                                    )
                                    .when_some(
                                        active_terminal.as_ref().and_then(|t| {
                                            let view = t.read(cx);
                                            view.progress.filter(|_| view.process_exit.is_none())
                                        }),
                                        |pill, progress| {
                                            use rmux_terminal::ProgressState;
                                            let (label, tint) = match progress.state {
                                                ProgressState::Running => ("", 0x86b8f5),
                                                ProgressState::Error => ("Error", 0xf18a8a),
                                                ProgressState::Indeterminate => {
                                                    ("Working", 0x86b8f5)
                                                }
                                                ProgressState::Paused => ("Paused", 0xf0b85b),
                                            };
                                            let text = match progress.percent {
                                                Some(percent)
                                                    if progress.state
                                                        != ProgressState::Indeterminate =>
                                                {
                                                    format!("{label} {percent}%").trim().to_owned()
                                                }
                                                _ if label.is_empty() => "Working".to_owned(),
                                                _ => label.to_owned(),
                                            };
                                            pill.child(
                                                div()
                                                    .text_xs()
                                                    .flex_shrink_0()
                                                    .text_color(rgb(tint))
                                                    .child(text),
                                            )
                                        },
                                    )
                                    .when(finished, |pill| {
                                        pill.child(
                                            div()
                                                .text_xs()
                                                .flex_shrink_0()
                                                .text_color(crate::chrome_style::muted())
                                                .child("Finished"),
                                        )
                                    })
                                    .child({
                                        let fallback = display_title.clone();
                                        crate::tab_presentation::title_frame(("tab-title", target))
                                            .child(crate::tab_presentation::tail_text(
                                                display_title,
                                            ))
                                            .tooltip(move |_, cx| {
                                                let detail = hint_workspace
                                                    .upgrade()
                                                    .and_then(|ws| {
                                                        ws.read(cx)
                                                            .tabs
                                                            .iter()
                                                            .find(|t| t.entity_id() == target)
                                                            .map(|t| {
                                                                t.read(cx).tab_search_title(cx)
                                                            })
                                                    })
                                                    .map(SharedString::from)
                                                    .unwrap_or_else(|| fallback.clone());
                                                cx.new(|_| pane_view::ControlHint(detail)).into()
                                            })
                                    })
                                    .child(
                                        crate::tab_presentation::close_button((
                                            "close-tab",
                                            target,
                                        ))
                                        .when(controls_on_hover, |button| {
                                            button
                                                .invisible()
                                                .group_hover("pane-controls", |style| {
                                                    style.visible()
                                                })
                                        })
                                        .on_click(cx.listener(
                                            move |this, event: &ClickEvent, window, cx| {
                                                cx.stop_propagation();
                                                if !event.standard_click() {
                                                    return;
                                                }
                                                if let Some(index) = this
                                                    .tabs
                                                    .iter()
                                                    .position(|t| t.entity_id() == target)
                                                {
                                                    this.close_tab(index, window, cx);
                                                }
                                            },
                                        )),
                                    )
                                }))
                                .child({
                                    div()
                                        .id("tab-drop-end")
                                        .w(px(20.))
                                        .h_full()
                                        .flex_shrink_0()
                                        .border_l_2()
                                        .border_color(gpui::transparent_black())
                                        .can_drop(move |item, _, _| {
                                            item.downcast_ref::<drag_item::DragItem>().is_some_and(
                                                |item| {
                                                    item.scope == scope
                                                        && matches!(
                                                            item.kind,
                                                            drag_item::DragKind::Tab
                                                                | drag_item::DragKind::Pane
                                                        )
                                                },
                                            )
                                        })
                                        .drag_over(move |style, item: &drag_item::DragItem, _, _| {
                                            if item.scope == scope
                                                && matches!(
                                                    item.kind,
                                                    drag_item::DragKind::Tab
                                                        | drag_item::DragKind::Pane
                                                )
                                            {
                                                style
                                                    .bg(crate::chrome_style::elevated())
                                                    .border_color(crate::chrome_style::accent())
                                            } else {
                                                style
                                            }
                                        })
                                        .on_drop(cx.listener(
                                            |this, item: &drag_item::DragItem, window, cx| {
                                                this.drop_on_tab_strip(item, None, window, cx)
                                            },
                                        ))
                                }),
                        )
                        .when(self.tabs.len() > 1, |header| {
                            header.child(
                                pane_view::action_control(
                                    "tab-picker",
                                    "Choose Terminal Tab",
                                    ShowTabPicker,
                                    control_focus.clone(),
                                )
                                .when(controls_on_hover, |button| {
                                    button
                                        .invisible()
                                        .group_hover("pane-controls", |style| style.visible())
                                })
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                    if !event.standard_click() {
                                        return;
                                    }
                                    this.show_tab_picker(window, cx);
                                }))
                                .child(icons::icon("chevron-down")),
                            )
                        })
                        .when(self.spawning_tab.is_some(), |header| {
                            header.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px_2()
                                    .text_xs()
                                    .text_color(crate::chrome_style::muted())
                                    .child(
                                        if self.tab_launch_canceled.as_ref().is_some_and(|cancel| {
                                            cancel.load(Ordering::Relaxed)
                                        }) {
                                            "Canceling…"
                                        } else {
                                            "Starting…"
                                        },
                                    )
                                    .child(
                                        pane_view::action_control(
                                            "cancel-new-tab",
                                            "Cancel New Terminal Tab",
                                            CancelNewTab,
                                            control_focus.clone(),
                                        )
                                        .when(controls_on_hover, |button| {
                                            button.invisible().group_hover(
                                                "pane-controls",
                                                |style| style.visible(),
                                            )
                                        })
                                        .on_click(cx.listener(|this, event: &ClickEvent, _, cx| {
                                            if event.standard_click() {
                                                this.cancel_tab_launch(cx);
                                            }
                                        }))
                                        .child(icons::icon("close")),
                                    ),
                            )
                        })
                        .child(
                            pane_view::action_control(
                                "new-tab",
                                if self.spawning_tab.is_some() {
                                    "Starting terminal…"
                                } else if inherits_ssh {
                                    "New SSH Tab"
                                } else {
                                    "New Terminal Tab"
                                },
                                NewTab,
                                control_focus.clone(),
                            )
                            .when(controls_on_hover, |button| {
                                button
                                    .invisible()
                                    .group_hover("pane-controls", |style| style.visible())
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if event.standard_click() {
                                    this.add_tab(true, window, cx);
                                }
                            }))
                            .child(icons::icon("plus")),
                        )
                        .child(
                            pane_view::action_control(
                                "split-right",
                                "Split Right",
                                Split,
                                control_focus.clone(),
                            )
                            .when(controls_on_hover, |button| {
                                button
                                    .invisible()
                                    .group_hover("pane-controls", |style| style.visible())
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if !event.standard_click() {
                                    return;
                                }
                                if let Some(tab) = this.tabs.active().cloned() {
                                    tab.update(cx, |tab, cx| {
                                        tab.focus(window, cx);
                                        tab.add_split(SplitAxis::Columns, window, cx);
                                    });
                                }
                            }))
                            .child(icons::icon("split-right")),
                        )
                        .child(
                            pane_view::action_control(
                                "split-down",
                                "Split Down",
                                SplitBelow,
                                control_focus.clone(),
                            )
                            .when(controls_on_hover, |button| {
                                button
                                    .invisible()
                                    .group_hover("pane-controls", |style| style.visible())
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if !event.standard_click() {
                                    return;
                                }
                                if let Some(tab) = this.tabs.active().cloned() {
                                    tab.update(cx, |tab, cx| {
                                        tab.focus(window, cx);
                                        tab.add_split(SplitAxis::Rows, window, cx);
                                    });
                                }
                            }))
                            .child(icons::icon("split-down")),
                        )
                        .child(
                            pane_view::action_control(
                                "pane-zoom",
                                "Toggle Pane Zoom",
                                TogglePaneZoom,
                                control_focus.clone(),
                            )
                            .when(controls_on_hover, |button| {
                                button
                                    .invisible()
                                    .group_hover("pane-controls", |style| style.visible())
                            })
                            .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                                if !event.standard_click() {
                                    return;
                                }
                                if let Some(tab) = this.tabs.active().cloned() {
                                    tab.update(cx, |tab, cx| {
                                        tab.focus(window, cx);
                                        tab.toggle_zoom(window, cx);
                                    });
                                }
                            }))
                            .child(icons::icon("expand")),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_hidden()
                    .relative()
                    .when_some(self.tabs.active().cloned(), |body, tab| body.child(tab)),
            )
            .when_some(self.rename.as_ref().filter(|_| self.editing_tab_color), |root, (_, input)| {
                root.child(
                    div()
                        .px_3()
                        .py_2()
                        .bg(crate::chrome_style::surface())
                        .child(crate::metadata_presets::editor(
                            input,
                            "Tab color · #RRGGBB or empty for default",
                            Some(false),
                            cx,
                        )),
                )
            })
            .when_some(self.error.clone(), |root, error| {
                root.child(div_error(
                    error,
                    cx.listener(|this, event: &ClickEvent, _, cx| {
                        if event.standard_click() {
                            this.error = None;
                            cx.stop_propagation();
                            cx.notify();
                        }
                    }),
                ))
            })
            .when_some(self.tab_menu.clone(), |root, menu| {
                root.child(self.tab_menu_element(menu, window, cx))
            })
            .when_some(self.tab_picker.clone(), |root, (input, selected, scroll)| {
                let matches = self.matching_tabs(cx);
                let selected = matches
                    .iter()
                    .map(|index| self.tabs[*index].entity_id())
                    .find(|id| Some(*id) == selected)
                    .or_else(|| matches.first().map(|index| self.tabs[*index].entity_id()));
                let count = matches.len();
                let selected_row = matches
                    .iter()
                    .position(|index| Some(self.tabs[*index].entity_id()) == selected)
                    .unwrap_or(0);
                root.child(
                    deferred(
                        div()
                            .absolute()
                            .top(px(30.))
                            .bottom_0()
                            .left_0()
                            .right_0()
                            .flex()
                            .flex_col()
                            .min_h_0()
                            .child(
                                div()
                                    .id("tab-picker-container")
                                    .occlude()
                                    .w(px(520.))
                                    .max_w_full()
                                    .min_w_0()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .flex()
                                    .flex_col()
                                    .bg(crate::chrome_style::elevated())
                                    .border_1()
                                    .border_color(crate::chrome_style::border())
                                    .rounded_md()
                                    .shadow_md()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_down(MouseButton::Middle, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_down(MouseButton::Right, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_up(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_up(MouseButton::Middle, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_up(MouseButton::Right, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_mouse_move(|_, _, cx| cx.stop_propagation())
                                    .on_scroll_wheel(|_, _, cx| cx.stop_propagation())
                                    .on_mouse_down_out(cx.listener(|this, _, window, cx| {
                                        this.dismiss_tab_picker(window, cx);
                                    }))
                                    .on_key_down(cx.listener(
                                        |this, event: &KeyDownEvent, _, cx| {
                                            let Some(key) = crate::palette_view::navigation_key(
                                                &event.keystroke,
                                            ) else {
                                                return;
                                            };
                                            let Some((input, _, _)) = &this.tab_picker else {
                                                return;
                                            };
                                            if input.read(cx).is_composing() {
                                                return;
                                            }
                                            cx.stop_propagation();
                                            let matches = this.matching_tabs(cx);
                                            let Some((_, selected, scroll)) = &mut this.tab_picker
                                            else {
                                                return;
                                            };
                                            let current = matches
                                                .iter()
                                                .position(|index| {
                                                    Some(this.tabs[*index].entity_id()) == *selected
                                                })
                                                .unwrap_or(0);
                                            let destination =
                                                if matches!(key, "pageup" | "pagedown") {
                                                    command_palette::paged_result(
                                                        current,
                                                        matches.len(),
                                                        key == "pageup",
                                                        f32::from(
                                                            scroll.viewport_bounds().size.height,
                                                        ),
                                                        |_| 52.,
                                                    )
                                                } else {
                                                    command_palette::navigated_result(
                                                        current,
                                                        matches.len(),
                                                        key,
                                                    )
                                                };
                                            if let Some(next) = destination {
                                                *selected =
                                                    Some(this.tabs[matches[next]].entity_id());
                                                this.tab_picker_selected_row = next;
                                                crate::list_navigation::reveal(scroll, next);
                                                cx.stop_propagation();
                                                cx.notify();
                                            }
                                        },
                                    ))
                                    .child(crate::palette_view::header(
                                        format!(
                                            "Terminal tabs · {} of {}",
                                            matches.len(),
                                            self.tabs.len()
                                        ),
                                        crate::palette_view::close_button().on_click(cx.listener(
                                            |this, event: &ClickEvent, window, cx| {
                                                cx.stop_propagation();
                                                if event.standard_click() {
                                                    this.dismiss_tab_picker(window, cx);
                                                }
                                            },
                                        )),
                                    ))
                                    .child(crate::palette_view::search(input, cx))
                                    .child(if matches.is_empty() {
                                        div()
                                            .p_3()
                                            .text_sm()
                                            .text_color(crate::chrome_style::muted())
                                            .child("No matching tabs")
                                            .into_any_element()
                                    } else {
                                        let entity = cx.entity();
                                        let height = px((matches.len() as f32 * 52.).min(240.));
                                        list(scroll, move |row, _, cx| {
                                            let Some(&index) = matches.get(row) else {
                                                return div().into_any_element();
                                            };
                                            entity.update(cx, |ws, cx| {
                                                ws.render_tab_picker_row(index, selected, cx)
                                            })
                                        })
                                        .with_sizing_behavior(ListSizingBehavior::Auto)
                                        .w_full()
                                        .min_h_0()
                                        .h(height)
                                        .into_any_element()
                                    })
                                    .child(
                                        crate::palette_view::footer()
                                            .justify_between()
                                            .child(crate::keycap::guide(&[("↑↓","Choose"),("Enter","Open"),("Esc","Close")]))
                                            .child(crate::palette_view::result_position(
                                                selected_row,
                                                count,
                                            )),
                                    ),
                            ),
                    )
                    .with_priority(1),
                )
            })
    }
}
fn open_window(benchmark_panes: Option<usize>, cx: &mut App) -> anyhow::Result<()> {
    if cx.global::<Shutdowns>().quitting {
        return Ok(());
    }
    open_window_with_activation(benchmark_panes, true, cx)?;
    Ok(())
}

fn open_window_with_activation(benchmark_panes: Option<usize>, activate: bool, cx: &mut App) -> anyhow::Result<WindowHandle<window_view::WorkspaceWindow>> {
    anyhow::ensure!(!cx.global::<Shutdowns>().quitting, "application is quitting");
    let bounds = Bounds::centered(None, size(px(1000.), px(680.)), cx);
    let handle = cx.open_window(
        WindowOptions {
                        titlebar: workspace_titlebar(),
                    app_id: Some("rmux".into()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            focus: activate,
            ..Default::default()
        },
        move |window, cx| {
            window.set_window_title("rmux");
            cx.new(|cx| window_view::WorkspaceWindow::new(benchmark_panes, window, cx))
        },
    )?;
    if activate { cx.activate(true); }
    Ok(handle)
}

// Keep native window buttons while sharing their row with app chrome on macOS.
fn workspace_titlebar() -> Option<TitlebarOptions> {
    Some(TitlebarOptions {
        appears_transparent: cfg!(target_os = "macos"),
        traffic_light_position: cfg!(target_os = "macos").then(|| point(px(10.), px(10.))),
        ..Default::default()
    })
}

fn main() {
    #[cfg(unix)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--rmux-review-guard")) {
        if agent_check_guard::helper().is_err() {
            std::process::exit(1);
        }
        return;
    }
    #[cfg(unix)]
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--rmux-serve-helper")) {
        if agent_remote::serve_proxy::helper().is_err() {
            std::process::exit(1);
        }
        return;
    }
    let mut initial_directory = None;
    let mut initial_environment = Vec::new();
    let mut initial_command_label = None;
    let mut initial_command = Vec::new();
    let mut initial_layout = None;
    let mut initial_session = None;
    let command = startup::parse(std::env::args_os().skip(1)).unwrap_or_else(|error| {
        eprintln!("rmux: {error}");
        std::process::exit(2);
    });
    // Automation fixtures can open a window without taking keyboard focus
    // away from the desktop the user is actively working in.
    let activate_startup = std::env::var_os("RMUX_STARTUP_ACTIVATE").as_deref()
        != Some(std::ffi::OsStr::new("0"));
    let live_rpc_stdio = match &command {
        startup::Command::Launch { live_rpc_stdio, .. } | startup::Command::Layout { live_rpc_stdio, .. } | startup::Command::Session { live_rpc_stdio, .. } | startup::Command::Preset { live_rpc_stdio, .. } | startup::Command::CustomCommand { live_rpc_stdio, .. } => *live_rpc_stdio,
        _ => false,
    };
    let (preferences, editor_notice) = if matches!(
        &command,
        startup::Command::Help | startup::Command::Version | startup::Command::CheckLayout(_) | startup::Command::CheckSession(_) | startup::Command::RpcStdio
    ) {
        (Preferences::default(), None)
    } else {
        Preferences::load().unwrap_or_else(|error| {
            eprintln!("rmux: {error:#}");
            std::process::exit(2);
        })
    };
    if matches!(&command, startup::Command::Launch { .. } | startup::Command::Layout { .. }
        | startup::Command::Session { .. } | startup::Command::Preset { .. } | startup::Command::CustomCommand { .. })
        && std::env::var_os("RMUX_BENCH_PANES").is_none() {
        if let Err(error) = shell_history::configure(preferences.shell_history_directory.clone()) {
            eprintln!("rmux: terminal history: {error:#}");
            std::process::exit(2);
        }
    }
    let agents_launch = matches!(&command, startup::Command::Launch {directory:None, argv, ..} if argv.is_empty())
        && !live_rpc_stdio && activate_startup && std::env::var_os("RMUX_BENCH_PANES").is_none();
    let offer_agents = agents_launch && preferences.offer_agents();
    // Freeze recovery policy for this launch. Explicit commands/layouts and
    // benchmarks neither restore nor overwrite the normal recovery file.
    let recovery_path = if matches!(&command, startup::Command::Launch { directory: None, argv, .. } if argv.is_empty())
        && std::env::var_os("RMUX_BENCH_PANES").is_none() {
        preferences.recovery_path()
    } else { None };
    let mut recovery_notice = None;
    let mut recovery_lease = recovery_path.and_then(|path| match recovery::Lease::acquire(path.clone()) {
        Ok(lease) => Some(lease),
        Err(error) => {
            eprintln!("rmux: recovery disabled for {}: {error:#}", path.display());
            recovery_notice = Some(format!("Session recovery is unavailable for {}: {error}. Close any other rmux instance using this session, or choose a different Session file in Settings and restart. Check that its parent directory is writable. This window will not overwrite the recovery file; use Save Session to save separately.", path.display()));
            None
        }
    });
    match command {
        startup::Command::RpcStdio => {
            if let Err(error) = automation::serve(std::io::stdin().lock(), std::io::stdout().lock()) {
                eprintln!("rmux: RPC stream: {error}");
                std::process::exit(2);
            }
            return;
        }
        startup::Command::CheckConfig => {
            println!("Configuration valid");
            return;
        }
        startup::Command::CheckLayout(path) => {
            match snapshot::WindowSnapshot::load(&path) {
                Ok(_) => {
                    println!("Layout structure valid (directories and executables not checked)")
                }
                Err(error) => {
                    eprintln!("rmux: layout {}: {error:#}", path.display());
                    std::process::exit(2);
                }
            }
            return;
        }
        startup::Command::CheckSession(path) => {
            match snapshot::SessionSnapshot::load(&path) {
                Ok(_) => println!("Session structure valid (directories and executables not checked)"),
                Err(error) => { eprintln!("rmux: session {}: {error:#}", path.display()); std::process::exit(2); }
            }
            return;
        }
        startup::Command::CustomCommand { name, .. } => {
            if std::env::var_os("RMUX_BENCH_PANES").is_some() {
                eprintln!("rmux: --command cannot be combined with RMUX_BENCH_PANES");
                std::process::exit(2);
            }
            let Some(configured) = preferences.commands.iter().find(|command| command.name == name) else {
                eprintln!("rmux: command is not configured: {name}");
                std::process::exit(2);
            };
            let configured = match configured.clone().resolve_project(None) {
                Ok(command) => command,
                Err(error) => { eprintln!("rmux: {name}: {error:#}"); std::process::exit(2); }
            };
            if configured.mode == preferences::CommandMode::Background {
                if live_rpc_stdio {
                    eprintln!("rmux: background --command does not open a GUI or RPC session");
                    std::process::exit(2);
                }
                if let Err(error) = background_command::launch(&configured, std::env::current_dir().ok().as_deref()).and_then(|child| child.wait()) {
                    eprintln!("rmux: {name}: {error:#}");
                    std::process::exit(1);
                }
                return;
            }
            initial_command = configured.argv.iter().map(std::ffi::OsString::from).collect();
            initial_environment = configured.env.iter().map(|(key, value)| (key.into(), value.into())).collect();
            initial_directory = configured.cwd.clone().or_else(|| std::env::current_dir().ok());
            initial_command_label = Some(name);
        }
        startup::Command::Preset { name, .. } => {
            if std::env::var_os("RMUX_BENCH_PANES").is_some() {
                eprintln!("rmux: --preset cannot be combined with RMUX_BENCH_PANES");
                std::process::exit(2);
            }
            let Some(preset) = preferences.layout_presets.iter().find(|preset| preset.name == name) else {
                eprintln!("rmux: layout preset is not configured: {name}");
                std::process::exit(2);
            };
            let token = std::sync::atomic::AtomicBool::new(false);
            match restore::PreparedSession::read_import(&preset.path, preset.session, preset.cwd.as_deref(), &token, preferences.scrollback_bytes(), |_, _| {}) {
                Ok(prepared) => initial_session = Some(prepared),
                Err(error) => { eprintln!("rmux: preset {name}: {error:#}"); std::process::exit(2); }
            }
        }
        startup::Command::Session { path, .. } => {
            if std::env::var_os("RMUX_BENCH_PANES").is_some() {
                eprintln!("rmux: --session cannot be combined with RMUX_BENCH_PANES");
                std::process::exit(2);
            }
            let token = std::sync::atomic::AtomicBool::new(false);
            match restore::PreparedSession::read(&path, &token, preferences.scrollback_bytes()) {
                Ok(prepared) => initial_session = Some(prepared),
                Err(error) => { eprintln!("rmux: session {}: {error:#}", path.display()); std::process::exit(2); }
            }
        }
        startup::Command::DumpConfig => {
            println!(
                "{}",
                serde_json::to_string_pretty(&preferences).expect("validated settings serialize")
            );
            return;
        }
        startup::Command::Help => {
            print!("{}", startup::HELP);
            return;
        }
        startup::Command::Version => {
            println!("rmux {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        startup::Command::Launch { directory, argv, .. } => {
            initial_command = argv;
            if !initial_command.is_empty() && std::env::var_os("RMUX_BENCH_PANES").is_some() {
                eprintln!("rmux: a startup command cannot be combined with RMUX_BENCH_PANES");
                std::process::exit(2);
            }
            if let Some(path) = directory {
                if let Err(error) = std::env::set_current_dir(&path) {
                    eprintln!("rmux: working directory {}: {error}", path.display());
                    std::process::exit(2);
                }
                initial_directory =
                    Some(std::env::current_dir().expect("read selected working directory"));
            } else if !initial_command.is_empty() {
                initial_directory = std::env::current_dir().ok();
            }
        }
        startup::Command::Layout { path, .. } => {
            if std::env::var_os("RMUX_BENCH_PANES").is_some() {
                eprintln!("rmux: --layout cannot be combined with RMUX_BENCH_PANES");
                std::process::exit(2);
            }
            let token = std::sync::atomic::AtomicBool::new(false);
            match restore::Prepared::read(&path, &token, preferences.scrollback_bytes()) {
                Ok(prepared) => initial_layout = Some(prepared),
                Err(error) => {
                    eprintln!("rmux: layout {}: {error:#}", path.display());
                    std::process::exit(2);
                }
            }
        }
    }
    if let Some(lease) = &recovery_lease {
        let path = &lease.path;
        if path.exists() {
            let token = std::sync::atomic::AtomicBool::new(false);
            match restore::PreparedSession::read(path, &token, preferences.scrollback_bytes()) {
                Ok(prepared) => initial_session = Some(prepared),
                Err(error) => {
                    eprintln!("rmux: could not recover session {}; opening a fresh window: {error:#}", path.display());
                    recovery_notice = Some(format!("Could not restore the saved session: {error}. The original file is preserved; automatic saving is disabled for this launch. Use Save Session to save this window separately."));
                }
            }
        }
    }
    if recovery_notice.is_some() { recovery_lease = None; }
    // Opt-in only: deterministic shell startup for local performance runs.
    // Normal launches continue to use the user's configured login shell.
    let benchmark_panes = std::env::var("RMUX_BENCH_PANES").ok().map(|value| {
        let panes: usize = value.parse().expect("RMUX_BENCH_PANES must be an integer");
        assert!((1..=32).contains(&panes), "RMUX_BENCH_PANES must be 1..32");
        panes
    });
    let mut prepared_command = if initial_command.is_empty() {
        None
    } else {
        let label = std::path::Path::new(&initial_command[0])
            .file_name()
            .map(|name| {
                name.to_string_lossy()
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(128)
                    .collect::<String>()
            })
            .filter(|name| !name.is_empty());
        match Session::command_in_with_environment(
            &initial_command,
            80,
            24,
            initial_directory.as_deref(),
            preferences.scrollback_bytes(),
            &initial_environment,
        ) {
            Ok(session) => Some((session, initial_command_label.or(label))),
            Err(error) => {
                eprintln!(
                    "rmux: could not start {}: {error:#}",
                    initial_command[0].to_string_lossy()
                );
                std::process::exit(2);
            }
        }
    };
    let (project_sender, project_receiver) = async_channel::bounded(32);
    let application = Application::new().with_assets(icons::Assets);
    application.on_open_urls(move |urls| {
        for uri in urls {
            if uri.len() > 8192 || project_sender.try_send(uri).is_err() {
                eprintln!("rmux: folder-open request exceeds the size or pending request limit");
            }
        }
    });
    application.run(move |cx: &mut App| {
        cx.set_global(Shutdowns::default());
        cx.set_global(events::Journal::default());
        cx.set_global(native_notifications::Dispatcher::default());
        cx.set_global(copy_buffers::Store::default());
        cx.set_global(preferences.confirm_close);
        cx.set_global(preferences.clone());
        chrome_style::set_palette(preferences.chrome_palette());
        cx.observe_global::<Preferences>(|cx| {
            chrome_style::set_palette(cx.global::<Preferences>().chrome_palette());
            shortcuts::refresh_agents(cx);
            cx.refresh_windows();
        }).detach();
        cx.set_global(preferences::AppearanceBaseline(preferences.clone()));
        cx.set_global(preferences::StartupSocket {
            configured: preferences.socket_directory.clone(),
            environment_override: std::env::var_os("RMUX_SOCKET_DIR").is_some(),
        });
        recovery::install(recovery_lease.clone(), cx);
        shell_history::install_error_notices(cx);
        cx.set_global(preferences::ReloadState::default());
        cx.set_global(preferences::LastSettingsSave::default());
        cx.set_global(diagnostics::ExportState::default());
        cx.set_global(PromptGate::default());
        dialog::install(cx);
        cx.set_global(InitialDirectory(initial_directory.clone()));
        cx.set_global(InitialCommand(prepared_command.take()));
        if diagnostics::destination().is_some() {
            cx.bind_keys([KeyBinding::new("f12", DumpRenderMetrics, None)]);
        }
        if cfg!(target_os = "macos") {
            cx.bind_keys([
                KeyBinding::new("cmd-q", Quit, None),
                KeyBinding::new("cmd-p", ShowCommandPalette, None),
                shortcuts::mission_default(true),
                KeyBinding::new("cmd-o", OpenFolder, None),
                KeyBinding::new("cmd-shift-f", ShowTerminalSearch, None),
                KeyBinding::new("cmd-shift-n", NewWindow, None),
                KeyBinding::new("cmd-shift-w", CloseWindow, None),
                KeyBinding::new("cmd-shift-r", RenameWorkspace, None),
                KeyBinding::new("cmd-t", NewTab, Some("Terminal")),
                KeyBinding::new("cmd-shift-t", ShowTabPicker, Some("Terminal")),
                KeyBinding::new("cmd-shift-u", NextUnreadTerminal, None),
                KeyBinding::new("cmd-v", Paste, Some("Terminal")),
                KeyBinding::new("cmd-c", CopySelection, Some("Terminal")),
                KeyBinding::new("cmd-a", EditorSelectAll, Some("Terminal")),
                KeyBinding::new("cmd-k", ClearToStart, Some("Terminal")),
                KeyBinding::new("cmd-left", MoveToLineStart, Some("Terminal")),
                KeyBinding::new("cmd-right", MoveToLineEnd, Some("Terminal")),
                KeyBinding::new("cmd-backspace", DeleteToLineStart, Some("Terminal")),
                KeyBinding::new("cmd-up", PreviousPrompt, Some("Terminal")),
                KeyBinding::new("cmd-down", NextPrompt, Some("Terminal")),
                KeyBinding::new("cmd-=", IncreaseFontSize, Some("Terminal")),
                KeyBinding::new("cmd--", DecreaseFontSize, Some("Terminal")),
                KeyBinding::new("cmd-0", ResetFontSize, Some("Terminal")),
                KeyBinding::new("cmd-v", Paste, Some("TextInput")),
                KeyBinding::new("cmd-c", CopySelection, Some("TextInput")),
                KeyBinding::new("cmd-c", CopySelection, Some("Notifications")),
                KeyBinding::new("cmd-c", CopySelection, Some("ListeningPorts")),
                KeyBinding::new("cmd-c", CopySelection, Some("CopyMode")),
                KeyBinding::new("cmd-a", EditorSelectAll, Some("CopyMode")),
                KeyBinding::new("cmd-f", Find, Some("CopyMode")),
                KeyBinding::new("cmd-x", EditorCut, Some("TextInput")),
                KeyBinding::new("cmd-z", EditorUndo, Some("TextInput")),
                KeyBinding::new("cmd-shift-z", EditorRedo, Some("TextInput")),
                KeyBinding::new("cmd-a", EditorSelectAll, Some("TextInput")),
                KeyBinding::new("cmd-w", ClosePane, Some("Terminal")),
            ]);
        } else {
            cx.bind_keys([
                KeyBinding::new("ctrl-shift-q", Quit, None),
                KeyBinding::new("ctrl-shift-p", ShowCommandPalette, None),
                shortcuts::mission_default(false),
                KeyBinding::new("ctrl-shift-o", OpenFolder, None),
                KeyBinding::new("ctrl-alt-shift-f", ShowTerminalSearch, None),
                KeyBinding::new("ctrl-alt-n", NewWindow, None),
                KeyBinding::new("ctrl-alt-w", CloseWindow, None),
                KeyBinding::new("ctrl-shift-r", RenameWorkspace, None),
                KeyBinding::new("ctrl-shift-t", NewTab, Some("Terminal")),
                KeyBinding::new("ctrl-pagedown", NextTab, Some("Terminal")),
                KeyBinding::new("ctrl-alt-shift-t", ShowTabPicker, Some("Terminal")),
                KeyBinding::new("ctrl-pageup", PreviousTab, Some("Terminal")),
                KeyBinding::new("ctrl-alt-u", NextUnreadTerminal, None),
                KeyBinding::new("ctrl-shift-v", Paste, Some("Terminal")),
                KeyBinding::new("ctrl-shift-c", CopySelection, Some("Terminal")),
                KeyBinding::new("ctrl-shift-a", EditorSelectAll, Some("Terminal")),
                KeyBinding::new("ctrl-shift-up", PreviousPrompt, Some("Terminal")),
                KeyBinding::new("ctrl-shift-down", NextPrompt, Some("Terminal")),
                KeyBinding::new("ctrl-=", IncreaseFontSize, Some("Terminal")),
                KeyBinding::new("ctrl--", DecreaseFontSize, Some("Terminal")),
                KeyBinding::new("ctrl-0", ResetFontSize, Some("Terminal")),
                KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
                KeyBinding::new("ctrl-c", CopySelection, Some("TextInput")),
                KeyBinding::new("ctrl-c", CopySelection, Some("Notifications")),
                KeyBinding::new("ctrl-c", CopySelection, Some("ListeningPorts")),
                KeyBinding::new("ctrl-c", CopySelection, Some("CopyMode")),
                KeyBinding::new("ctrl-a", EditorSelectAll, Some("CopyMode")),
                KeyBinding::new("ctrl-f", Find, Some("CopyMode")),
                KeyBinding::new("ctrl-x", EditorCut, Some("TextInput")),
                KeyBinding::new("ctrl-z", EditorUndo, Some("TextInput")),
                KeyBinding::new("ctrl-shift-z", EditorRedo, Some("TextInput")),
                KeyBinding::new("ctrl-y", EditorRedo, Some("TextInput")),
                KeyBinding::new("ctrl-a", EditorSelectAll, Some("TextInput")),
                KeyBinding::new("ctrl-shift-w", ClosePane, Some("Terminal")),
            ]);
        }
        cx.bind_keys(shortcuts::title_defaults(cfg!(target_os = "macos")));
        cx.bind_keys(pane_shortcuts::splits(cfg!(target_os = "macos")));
        cx.bind_keys(pane_shortcuts::directions(cfg!(target_os = "macos")));
        cx.bind_keys(workspace_shortcuts::bindings(cfg!(target_os = "macos")));
        cx.bind_keys(find_presentation::bindings(cfg!(target_os = "macos")));
        cx.bind_keys(pane_shortcuts::pane_numbers(cfg!(target_os = "macos")));
        cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-," } else { "ctrl-," }, ToggleSettings, None)]);
        cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" }, SaveAppearanceSettings, Some("Settings"))]);
        cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-w" } else { "ctrl-w" }, CloseWindow, Some("Settings"))]);
        cx.bind_keys(pane_shortcuts::tab_reordering());
        cx.bind_keys([
            KeyBinding::new("shift-f10", ShowTabMenu, Some("Terminal")),
            KeyBinding::new("ctrl-tab", NextPane, Some("Terminal")),
            KeyBinding::new("ctrl-shift-tab", PreviousPane, Some("Terminal")),
        ]);
        #[cfg(target_os = "macos")]
        cx.bind_keys(shortcuts::bracket_navigation());
        cx.bind_keys(pane_shortcuts::tab_numbers(cfg!(target_os = "macos")));
        app_menu::initialize(cx);
        native_quit::initialize(cx);
        cx.bind_keys([KeyBinding::new(if cfg!(target_os = "macos") { "cmd-shift-c" } else { "ctrl-shift-c" }, CopySearchExcerpt, Some("CommandPalette"))]);
        cx.bind_keys([KeyBinding::new("ctrl-alt-w", TogglePreviewWrap, Some("TextPreview")),
            KeyBinding::new("ctrl-alt-left", ScrollPreviewLeft, Some("MarkdownPreview")),
            KeyBinding::new("ctrl-alt-right", ScrollPreviewRight, Some("MarkdownPreview")),
            KeyBinding::new("ctrl-alt-up", ScrollPreviewUp, Some("MarkdownPreview")),
            KeyBinding::new("ctrl-alt-down", ScrollPreviewDown, Some("MarkdownPreview")),
            KeyBinding::new("alt-enter", OpenPreviewLink, Some("MarkdownPreview")),
            KeyBinding::new("tab", NextPreviewLink, Some("MarkdownPreview")),
            KeyBinding::new("shift-tab", PreviousPreviewLink, Some("MarkdownPreview")),
        ]);
        cx.bind_keys([
            KeyBinding::new("f5", RefreshFilePreview, Some("FilePreview")),
            KeyBinding::new("alt-up", PreviewDirectory, Some("FilePreview")),
            KeyBinding::new("ctrl-alt-m", SwitchPreviewMode, Some("FilePreview")),
            KeyBinding::new("ctrl-alt-v", ToggleMarkdownPreview, Some("FilePreview")),
        ]);
        cx.bind_keys([
            KeyBinding::new(if cfg!(target_os = "macos") { "cmd-[" } else { "alt-left" }, PreviewBack, Some("FilePreview")),
            KeyBinding::new(if cfg!(target_os = "macos") { "cmd-]" } else { "alt-right" }, PreviewForward, Some("FilePreview")),
            KeyBinding::new("alt-left", FileBrowserBack, Some("FileBrowser")),
            KeyBinding::new("alt-right", FileBrowserForward, Some("FileBrowser")),
            KeyBinding::new("alt-up", FileBrowserParent, Some("FileBrowser")),
            KeyBinding::new("f5", RefreshFileBrowser, Some("FileBrowser")),
            KeyBinding::new(if cfg!(target_os = "macos") { "cmd-l" } else { "ctrl-l" }, FileBrowserLocation, Some("FileBrowser")),
        ]);
        cx.bind_keys([
            KeyBinding::new("ctrl-alt-e", EditSelectedFile, Some("FileBrowser")),
            KeyBinding::new("ctrl-alt-e", EditSelectedFile, Some("FilePreview")),
        ]);
        #[cfg(all(target_os = "macos", feature = "browser"))]
        browser_window::initialize(cx);
        #[cfg(target_os = "macos")]
        cx.bind_keys(shortcuts::mac_window_defaults());
        shortcuts::initialize(cx);
        cx.on_action(|_: &Quit, cx| request_quit(cx));
        #[cfg(target_os = "macos")]
        {
            // AppKit already supplies the View menu item.
            cx.on_action(|_: &ToggleFullScreen, cx| {
                if let Some(handle) = cx.active_window() {
                    let _ = handle.update(cx, |_, window, _| window.toggle_fullscreen());
                }
            });
            cx.on_action(|_: &MinimizeWindow, cx| {
                if let Some(handle) = cx.active_window() {
                    let _ = handle.update(cx, |_, window, _| window.minimize_window());
                }
            });
        }
        cx.on_action(|_: &OpenUserGuide, cx| cx.open_url(rmux_core::commands::CommandId::OpenUserGuide.help_url().unwrap()));
        cx.on_action(|_: &ReportIssue, cx| cx.open_url(rmux_core::commands::CommandId::ReportIssue.help_url().unwrap()));
        cx.on_action(|_: &OpenWebsite, cx| cx.open_url(rmux_core::commands::CommandId::OpenWebsite.help_url().unwrap()));
        cx.on_action(|_: &NewWindow, cx| {
            if let Err(error) = open_window(None, cx) {
                eprintln!("open rmux window: {error:#}");
            }
        });
        #[cfg(all(target_os = "macos", feature = "browser"))]
        cx.on_action(|_: &NewBrowserWindow, cx| {
            if let Err(error) = browser_window::open(cx) { eprintln!("open browser: {error:#}"); }
        });
        let updater_available = updater::initialize();
        if updater_available { cx.on_action(|_: &CheckForUpdates, _| updater::check()); }
        cx.set_menus(vec![
            Menu {
                name: "rmux".into(),
                items: app_menu::items(updater_available),
            },
            #[cfg(all(target_os = "macos", feature = "browser"))]
            browser_window::menu(),
            Menu {
                name: "File".into(),
                items: vec![
                    MenuItem::action("New Window", NewWindow),
                    MenuItem::action("Open Folder…", OpenFolder),
                    #[cfg(all(target_os = "macos", feature = "browser"))]
                    MenuItem::action("New Browser Window (Experimental)", NewBrowserWindow),
                    MenuItem::action("Run Configured Command…", ShowCustomCommandPicker),
                    MenuItem::action("New Tab", NewTab),
                    MenuItem::action("Split Right", Split),
                    MenuItem::action("Split Below", SplitBelow),
                    MenuItem::submenu(Menu {
                        name: "Workspaces".into(),
                        items: vec![
                            MenuItem::action("New Workspace", NewWorkspace),
                            MenuItem::action("Cancel New Workspace", CancelNewWorkspace),
                            MenuItem::action("Rename Workspace", RenameWorkspace),
                            MenuItem::action("Edit Workspace Icon", EditWorkspaceIcon),
                            MenuItem::action("Edit Workspace Color", EditWorkspaceColor),
                            MenuItem::action("Edit Workspace Description", EditWorkspaceDescription),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Workspace Groups".into(),
                        items: vec![
                            MenuItem::action("New Empty Workspace Group", NewWorkspaceGroup),
                            MenuItem::action("New Group from Workspace", GroupCurrentWorkspace),
                            MenuItem::action("Group Selected Workspaces", GroupSelectedWorkspaces),
                            MenuItem::action("Rename Workspace Group", RenameWorkspaceGroup),
                            MenuItem::action("Edit Group Color", EditGroupColor),
                            MenuItem::action("Edit Group Icon", EditGroupIcon),
                            MenuItem::action("Pin / Unpin Workspace Group", ToggleGroupPin),
                            MenuItem::action("Ungroup Workspaces", UngroupWorkspaces),
                            MenuItem::action("Close Workspace Group…", CloseWorkspaceGroup),
                            MenuItem::action("Remove Workspace from Group", RemoveWorkspaceFromGroup),
                            MenuItem::action("Use Workspace as Group Anchor", SetGroupAnchor),
                            MenuItem::action("Use Current Terminal Directory for Group", UseCurrentDirectoryForGroup),
                            MenuItem::action("Reset Group Directory to Follow Anchor", ResetGroupDirectory),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "SSH".into(),
                        items: vec![
                            MenuItem::action("Connect via SSH…", ShowSshConnection),
                            MenuItem::action("SSH Hosts…", ShowSshHosts),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Layouts and Sessions".into(),
                        items: vec![
                            MenuItem::action("Save Layout…", SaveLayout),
                            MenuItem::action("Save Session…", SaveSession),
                            MenuItem::action("Open Session in New Windows…", OpenSession),
                            MenuItem::action("Open Layout Preset…", ShowLayoutPresetPicker),
                            MenuItem::action("Open Layout in New Window…", OpenLayout),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Files".into(),
                        items: vec![
                            MenuItem::action("Open Text Preview…", OpenTextPreview),
                            MenuItem::action("Cancel File / SSH Host Loading", CancelFileLoading),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Settings".into(),
                        items: vec![
                            MenuItem::action("Reload Settings", ReloadSettings),
                            MenuItem::action("Revert Unsaved Settings", RevertAppearanceSettings),
                            MenuItem::action("Undo Last Settings Save", UndoSettingsSave),
                            MenuItem::action("Open Settings File", OpenSettingsFile),
                            MenuItem::action("Import Terminal Theme…", ImportTerminalTheme),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Tabs".into(),
                        items: vec![
                            MenuItem::action("New Local Tab", NewLocalTab),
                            MenuItem::action("Cancel New Terminal Tab", CancelNewTab),
                            MenuItem::action("Cancel Split Terminal", CancelSplit),
                            MenuItem::action("Close Other Tabs…", CloseOtherTabs),
                            MenuItem::action("Close Tabs to the Right…", CloseTabsToRight),
                            MenuItem::action("Close Finished Tabs…", CloseFinishedTabs),
                        ],
                    }),
                    MenuItem::separator(),
                    MenuItem::action("Close Tab", ClosePane),
                    MenuItem::action("Close Workspace", CloseWorkspace),
                    MenuItem::action("Close Window", CloseWindow),
                ],
            },
            Menu {
                name: "Edit".into(),
                items: vec![
                    MenuItem::action("Copy", CopySelection),
                    MenuItem::action("Copy with Line Breaks", CopySelectionWithLineBreaks),
                    MenuItem::action("Cancel Queued Paste", CancelQueuedPaste),
                    MenuItem::action("Cut", EditorCut),
                    MenuItem::action("Undo", EditorUndo),
                    MenuItem::action("Redo", EditorRedo),
                    MenuItem::action("Select All", EditorSelectAll),
                    MenuItem::action("Clear to Start", ClearToStart),
                    MenuItem::action("Clear Scrollback", ClearScrollback),
                    MenuItem::action("Paste", Paste),
                    MenuItem::submenu(Menu {
                        name: "Find".into(),
                        items: vec![
                            MenuItem::action("Find", Find),
                            MenuItem::action("Search Terminal Output…", ShowTerminalSearch),
                            MenuItem::action("Find Older Match", FindOlder),
                            MenuItem::action("Find Newer Match", FindNewer),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Working Directory".into(),
                        items: vec![
                            MenuItem::action("Copy Working Directory", CopyWorkingDirectory),
                            MenuItem::action("Reveal Working Directory", RevealWorkingDirectory),
                            MenuItem::action("Browse Terminal Directory…", BrowseTerminalFiles),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Copy Buffers".into(),
                        items: vec![
                            MenuItem::action("Enter Copy Mode", EnterCopyMode),
                            MenuItem::action("Paste Named Buffer…", ShowBufferPicker),
                            MenuItem::action("Delete Named Buffer…", ShowDeleteBufferPicker),
                            MenuItem::action("Rename Named Buffer…", ShowRenameBufferPicker),
                            MenuItem::action("Copy Named Buffer…", ShowCopyBufferPicker),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Font".into(),
                        items: vec![
                            MenuItem::action("Increase Font Size", IncreaseFontSize),
                            MenuItem::action("Decrease Font Size", DecreaseFontSize),
                            MenuItem::action("Reset Font Size", ResetFontSize),
                            MenuItem::action("Choose Terminal Font…", ShowFontPicker),
                            MenuItem::action("Choose Default Font…", ShowDefaultFontPicker),
                            MenuItem::action("Use Configured Font", UseConfiguredFont),
                        ],
                    }),
                ],
            },
            Menu {
                name: "View".into(),
                items: vec![
                    MenuItem::action("Command Palette…", ShowCommandPalette),
                    MenuItem::action("Keyboard Shortcuts…", ShowKeyboardShortcuts),
                    MenuItem::action("Toggle Pane Zoom", TogglePaneZoom),
                    MenuItem::action("Toggle Sidebar", ToggleSidebar),
                    MenuItem::action("Mission Control", ToggleMissionControl),
                    MenuItem::action("Rename Tab…", RenameTab),
                    MenuItem::action("Rename Terminal…", RenameTerminal),
                    MenuItem::action("Pin / Unpin Workspace", ToggleWorkspacePin),
                    MenuItem::submenu(Menu {
                        name: "Workspace Icon".into(),
                        items: WORKSPACE_ICONS
                            .iter()
                            .map(|(name, icon)| {
                                MenuItem::action(
                                    *name,
                                    SetWorkspaceIcon {
                                        icon: icon.map(str::to_owned),
                                    },
                                )
                            })
                            .collect(),
                    }),
                    MenuItem::submenu(Menu {
                        name: "Workspace Color".into(),
                        items: WORKSPACE_COLORS
                            .iter()
                            .map(|(name, color)| {
                                MenuItem::action(*name, SetWorkspaceColor { color: *color })
                            })
                            .collect(),
                    }),
                    MenuItem::submenu(Menu {
                        name: "Split Panes".into(),
                        items: vec![
                            MenuItem::action("Split Right", Split),
                            MenuItem::action("Split Below", SplitBelow),
                            MenuItem::action("Split Left", SplitLeft),
                            MenuItem::action("Split Above", SplitAbove),
                            MenuItem::action("Equalize Pane Sizes", EqualizePanes),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Resize Pane".into(),
                        items: vec![
                            MenuItem::action("Resize Pane Left", ResizePaneLeft),
                            MenuItem::action("Resize Pane Right", ResizePaneRight),
                            MenuItem::action("Resize Pane Up", ResizePaneUp),
                            MenuItem::action("Resize Pane Down", ResizePaneDown),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Move Panes and Tabs".into(),
                        items: vec![
                            MenuItem::action("Swap Pane with Next", SwapPaneNext),
                            MenuItem::action("Swap Pane Left", SwapPaneLeft),
                            MenuItem::action("Swap Pane Right", SwapPaneRight),
                            MenuItem::action("Swap Pane Up", SwapPaneUp),
                            MenuItem::action("Swap Pane Down", SwapPaneDown),
                            MenuItem::action("Move Tab to Split Right", BreakTabRight),
                            MenuItem::action("Move Tab to Split Below", BreakTabBelow),
                            MenuItem::action("Move Tab to Split Left", BreakTabLeft),
                            MenuItem::action("Move Tab to Split Above", BreakTabAbove),
                            MenuItem::action("Move Split to New Tab", MovePaneToNewTab),
                            MenuItem::action("Move Tab to Next Workspace", MoveTabNextWorkspace),
                            MenuItem::action("Detach Tab to New Window", DetachTab),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Move Workspace".into(),
                        items: vec![
                            MenuItem::action("Move Workspace to New Window", DetachWorkspace),
                            MenuItem::action("Merge Workspace into…", ShowWorkspaceMergePicker),
                            MenuItem::action("Move Workspace to Window…", ShowWorkspaceWindowPicker),
                            MenuItem::action("Move Workspace to Next Window", MoveWorkspaceToNextWindow),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Focus".into(),
                        items: vec![
                            MenuItem::action("Focus Left", FocusLeft),
                            MenuItem::action("Focus Right", FocusRight),
                            MenuItem::action("Focus Up", FocusUp),
                            MenuItem::action("Focus Down", FocusDown),
                            MenuItem::action("Previous Pane", PreviousPane),
                            MenuItem::action("Next Pane", NextPane),
                            MenuItem::action("Previous Tab", PreviousTab),
                            MenuItem::action("Next Tab", NextTab),
                            MenuItem::action("Next Workspace", NextWorkspace),
                            MenuItem::action("Last Workspace", LastWorkspace),
                            MenuItem::action("Last Terminal", LastTerminal),
                            MenuItem::action("Focus Back", FocusBack),
                            MenuItem::action("Focus Forward", FocusForward),
                            MenuItem::action("Previous Workspace", PreviousWorkspace),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Scroll".into(),
                        items: vec![
                            MenuItem::action("Previous Prompt", PreviousPrompt),
                            MenuItem::action("Next Prompt", NextPrompt),
                            MenuItem::action("Last Prompt", LastPrompt),
                            MenuItem::action("Scroll to Top", ScrollToTop),
                            MenuItem::action("Scroll to Bottom", ScrollToBottom),
                        ],
                    }),
                    MenuItem::submenu(Menu {
                        name: "Status and Notifications".into(),
                        items: vec![
                            MenuItem::action("Next Unread Terminal", NextUnreadTerminal),
                            MenuItem::action("Toggle Agents Dashboard", ToggleAgentDashboard),
                            MenuItem::action("Show Agents", ShowAgents),
                            MenuItem::action("Next Agent Needing Attention", NextAgentAttention),
                            MenuItem::action("Mark All Read in This Window", MarkAllRead),
                            MenuItem::action("Toggle Notifications", ToggleNotifications),
                            MenuItem::action("Toggle Program Status", ToggleProgramStatus),
                            MenuItem::action("Show Listening Ports", ShowListeningPorts),
                            MenuItem::action("Show / Refresh Terminal Memory", RefreshTerminalMemory),
                        ],
                    }),
                ],
            },
            #[cfg(target_os = "macos")]
            Menu {
                name: "Window".into(),
                items: vec![MenuItem::action("Minimize", MinimizeWindow)],
            },
            Menu {
                name: "Help".into(),
                items: vec![
                    MenuItem::action("rmux User Guide", OpenUserGuide),
                    MenuItem::action("Keyboard Shortcuts…", ShowKeyboardShortcuts),
                    MenuItem::separator(),
                    MenuItem::action("Report an Issue…", ReportIssue),
                    MenuItem::action("rmux Website", OpenWebsite),
                ],
            },
        ]);
        // System-originated quits can bypass our Quit action. This callback
        // cannot veto shutdown; GPUI gives its returned future only 100 ms.
        // Request every process shutdown synchronously before awaiting any one.
        cx.on_app_quit(|cx| {
            let checkpoint = checkpoint_before_quit(cx);
            let handles = begin_shutdown(cx).unwrap_or_default();
            async move {
                if let Some(checkpoint) = checkpoint {
                    if let Err(error) = checkpoint.await { eprintln!("rmux: save session: {error:#}"); }
                }
                for handle in handles {
                    handle.wait().await;
                }
                agent_history::flush().await;
            }
        }).detach();
        cx.on_window_closed(|cx| {
            recovery::changed(cx);
            if cx.windows().is_empty() {
                quit_after_cleanup(cx);
            }
        })
        .detach();
        if let Some(session) = initial_session.take().filter(|session| !session.windows.is_empty()) {
            let active = session.active_window.unwrap_or(0);
            let mut selected = None;
            for (index, prepared) in session.windows.into_iter().enumerate() {
                let handle = cx.open_window(
                    WindowOptions {
                        titlebar: workspace_titlebar(),
                    app_id: Some("rmux".into()),
                        focus: activate_startup && index == active,
                        window_bounds: Some(prepared.snapshot.geometry.map(|geometry| geometry.restore(cx)).unwrap_or_else(|| WindowBounds::centered(size(px(1000.), px(680.)), cx))),
                        ..Default::default()
                    },
                    move |window, cx| cx.new(|cx| window_view::WorkspaceWindow::restored(prepared, window, cx)),
                ).expect("open restored session window");
                if index == active { selected = Some(handle); }
            }
            if activate_startup {
                if let Some(handle) = selected { let _ = handle.update(cx, |_, window, _| window.activate_window()); }
                cx.activate(true);
            }
        } else if let Some(prepared) = initial_layout.take() {
            let bounds = prepared.snapshot.geometry.map(|geometry| geometry.restore(cx)).unwrap_or_else(|| WindowBounds::centered(size(px(1000.), px(680.)), cx));
            cx.open_window(
                WindowOptions {
                        titlebar: workspace_titlebar(),
                    app_id: Some("rmux".into()),
                    window_bounds: Some(bounds),
                    focus: activate_startup,
                    ..Default::default()
                },
                move |window, cx| {
                    cx.new(|cx| window_view::WorkspaceWindow::restored(prepared, window, cx))
                },
            )
            .expect("open restored rmux window");
            if activate_startup { cx.activate(true); }
        } else {
            let handle = open_window_with_activation(benchmark_panes, activate_startup, cx).expect("open rmux window");
            if let Some(notice) = recovery_notice.take() {
                let _ = handle.update(cx, |view, _, cx| view.show_startup_notice(notice, cx));
            }
        }
        if let Some(notice) = editor_notice {
            for handle in cx.windows() {
                if let Some(handle) = handle.downcast::<window_view::WorkspaceWindow>() {
                    let _ = handle.update(cx, |view, _, cx| view.show_startup_notice(notice.clone(), cx));
                }
            }
        }
        if agents_launch && (offer_agents || (preferences.agents_enabled && preferences.agents_startup)) {
            if let Some(handle) = cx.active_window().and_then(|w| w.downcast::<window_view::WorkspaceWindow>())
                .or_else(|| cx.windows().into_iter().find_map(|w| w.downcast::<window_view::WorkspaceWindow>())) {
                let _ = handle.update(cx, |root,window,cx| root.agent_startup(offer_agents,window,cx));
            }
        }
        #[cfg(target_os = "macos")]
        if !live_rpc_stdio && benchmark_panes.is_none() { window_view::agent_menu::install(cx); }
        if !live_rpc_stdio && benchmark_panes.is_none() { agent_tasks::schedules::install(cx); }
        open_project::listen(project_receiver, cx);
        let socket_directory = std::env::var_os("RMUX_SOCKET_DIR").map(std::path::PathBuf::from)
            .or_else(|| cx.global::<Preferences>().socket_directory.clone());
        if live_rpc_stdio || socket_directory.is_some() {
            if let Err(error) = automation::attach_live(cx, live_rpc_stdio, socket_directory) {
                eprintln!("rmux: RPC stream: {error}");
                let notice = format!("Automation could not start: {error}. Check socket_directory or RMUX_SOCKET_DIR, then restart rmux.");
                for handle in cx.windows() {
                    if let Some(handle) = handle.downcast::<window_view::WorkspaceWindow>() {
                        let _ = handle.update(cx, |view, _, cx| view.show_startup_notice(notice.clone(), cx));
                    }
                }
            }
        }
    });
}
