//! Explicit, review-local test evidence. Never infer a process exit from a PTY.
use super::*;
use anyhow::{Context as _, Result};
use ring::digest::SHA256;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

type Digest = [u8; 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::window_view::agent_dashboard::tools) struct Stamp {
    head: Digest,
    staged: Digest,
    unstaged: Digest,
    // Never open untracked files. Preserve tracked evidence if enumeration
    // fails or exceeds the Git output limit.
    paths: Option<(Digest, usize)>,
}
fn digest(data: &[u8]) -> Digest {
    ring::digest::digest(&SHA256, data)
        .as_ref()
        .try_into()
        .unwrap()
}
fn path_summary(bytes: &[u8]) -> (Digest, usize) {
    (digest(bytes), bytes.iter().filter(|&&b| b == 0).count())
}
fn stamp(dir: &Path) -> Result<Stamp> {
    let head = git::git(dir, &["rev-parse", "--verify", "HEAD"])?;
    let patch = |cached: bool| -> Result<Digest> {
        let mut args = vec![
            "diff",
            "--no-ext-diff",
            "--no-textconv",
            "--no-color",
            "--binary",
            "--no-renames",
            "--ignore-submodules=none",
        ];
        if cached {
            args.extend(["--cached", "HEAD"]);
        }
        args.push("--");
        #[cfg(unix)]
        return git::patch_digest(dir, &args, 64 * 1024 * 1024);
        #[cfg(not(unix))]
        Ok(digest(&git::git_bytes(dir, &args)?))
    };
    let staged = patch(true)?;
    let unstaged = patch(false)?;
    let paths = git::git_bytes(dir, &["ls-files", "--others", "--exclude-standard", "-z"])
        .ok()
        .map(|bytes| path_summary(&bytes));
    ensure!(
        head == git::git(dir, &["rev-parse", "--verify", "HEAD"])?,
        "HEAD moved while checking files."
    );
    Ok(Stamp {
        head: digest(head.as_bytes()),
        staged,
        unstaged,
        paths,
    })
}

struct Last {
    command: String,
    status: String,
    success: bool,
    elapsed: Duration,
    started: String,
    head: String,
    output: String,
    clipped: bool,
    before: Stamp,
    finished: Option<Stamp>,
    current: Option<Stamp>,
}
impl Last {
    fn changes(&self) -> Vec<String> {
        let mut notices = Vec::new();
        let Some(exit) = self.finished else {
            return vec!["Checkout unverified at exit".into()];
        };
        let mut compare = |from: Stamp, to: Stamp, when: &str| {
            let mut changed = vec![];
            if from.head != to.head {
                changed.push("HEAD");
            }
            if from.staged != to.staged {
                changed.push("staged diff");
            }
            if from.unstaged != to.unstaged {
                changed.push("unstaged diff");
            }
            if let (Some(a), Some(b)) = (from.paths, to.paths)
                && a != b
            {
                changed.push("untracked paths");
            }
            if !changed.is_empty() {
                notices.push(format!("{when} · {}", changed.join(", ")));
            }
        };
        compare(self.before, exit, "Changed during run");
        if let Some(current) = self.current {
            compare(exit, current, "Changed since run");
        } else {
            notices.push("Refresh to check files".into());
        }
        if self.before.paths.is_none()
            || exit.paths.is_none()
            || self.current.is_some_and(|s| s.paths.is_none())
        {
            notices.push("Untracked paths unverified".into());
        }
        notices
    }
    fn coverage(&self) -> String {
        match self.current.and_then(|s| s.paths) {
            Some((_, 0)) => "No untracked paths at last check".into(),
            Some((_, 1)) => "1 untracked path · Contents unchecked".into(),
            Some((_, n)) => format!("{n} untracked paths · Contents unchecked"),
            None => "Untracked path count unavailable".into(),
        }
    }
}

#[derive(Default)]
pub(super) struct Check {
    profile: Option<PathBuf>,
    pub(super) field: Option<Entity<TextField>>,
    last: Option<Last>,
    page: ScrollHandle,
    reader: Option<ScrollHandle>,
    cancel: Option<Arc<AtomicBool>>,
}
impl Check {
    fn output(&self) -> Option<&str> {
        self.last
            .as_ref()
            .map(|last| last.output.as_str())
            .filter(|s| !s.is_empty())
    }
    fn scroll(&self) -> &ScrollHandle {
        self.reader.as_ref().unwrap_or(&self.page)
    }
}
impl Drop for Check {
    fn drop(&mut self) {
        if let Some(stop) = &self.cancel {
            stop.store(true, Ordering::Release);
        }
    }
}

struct Plan {
    args: Vec<String>,
    checkout: agent_tasks::Checkout,
    head: String,
    main: PathBuf,
    scope: git::ReviewScope,
    file: Option<String>,
    diff: String,
}

fn parse(text: &str) -> Result<Vec<String>> {
    ensure!(
        text.len() <= 2048
            && !text
                .chars()
                .any(|c| c.is_control()
                    || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')),
        "Use one command line up to 2,048 bytes."
    );
    let args = shell_words::split(text).context("Check the quotes in your command.")?;
    ensure!(
        args.first().is_some_and(|a| !a.is_empty()),
        "Enter a test command."
    );
    Ok(args)
}

#[cfg(unix)]
impl Plan {
    fn run(self, stop: &AtomicBool, limit: Duration) -> Result<Last> {
        use std::{
            io::{ErrorKind, Read},
            os::fd::OwnedFd,
            os::unix::net::UnixStream,
            process::{Command, Stdio},
        };
        let dir = &self.checkout.root;
        let before = stamp(dir)
            .context("Cannot verify tracked files. Check repository access and the 64 MiB limit per staged or unstaged diff.")?;
        let current = git::review(dir, &self.main, self.scope, self.file.as_deref())?;
        ensure!(
            !current.locked
                && current.checkout == self.checkout
                && current.head == self.head
                && current.diff? == self.diff,
            "Checkout changed. Return to Review and refresh."
        );
        let (mut reader, writer) = UnixStream::pair()?;
        reader.set_nonblocking(true)?;
        let search = provider_environment()
            .into_iter()
            .next()
            .map(|(_, v)| v)
            .or_else(|| std::env::var_os("PATH"))
            .unwrap_or_default();
        let path =
            std::env::join_paths(std::env::split_paths(&search).filter(|d| d.is_absolute()))?;
        let mut cmd = Command::new(&self.args[0]);
        cmd.current_dir(dir)
            .env("PATH", path)
            .env("NO_COLOR", "1")
            .args(&self.args[1..])
            .stdin(Stdio::null())
            .stdout(OwnedFd::from(writer.try_clone()?))
            .stderr(OwnedFd::from(writer));
        for name in [
            "GIT_DIR",
            "GIT_INDEX_FILE",
            "GIT_COMMON_DIR",
            "GIT_WORK_TREE",
        ] {
            cmd.env_remove(name);
        }
        ensure!(!stop.load(Ordering::Acquire), "Cancelled before starting.");
        let started = jiff::tz::TimeZone::system()
            .to_datetime(jiff::Timestamp::now())
            .strftime("%H:%M:%S")
            .to_string();
        let start = Instant::now();
        let mut child = crate::agent_check_guard::Run::spawn(&mut cmd)
            .context("Cannot start the command. Check the executable and permissions.")?;
        drop(cmd);
        let mut tail = Vec::new();
        let mut clipped = false;
        let mut buffer = [0; 8192];
        // Drain in bounded batches so a noisy child cannot delay Stop.
        let mut drain = || -> std::io::Result<bool> {
            for _ in 0..64 {
                match reader.read(&mut buffer) {
                    Ok(0) => return Ok(false),
                    Ok(n) => {
                        tail.extend_from_slice(&buffer[..n]);
                        if tail.len() > 8192 {
                            clipped = true;
                            tail.drain(..tail.len() - 8192);
                        }
                    }
                    Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(false),
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => return Err(e),
                }
            }
            Ok(true)
        };
        let (status, success) = loop {
            let batch = drain();
            let cancelled = stop.load(Ordering::Acquire);
            if cancelled || start.elapsed() >= limit || batch.is_err() {
                batch?;
                break (
                    if cancelled { "Stopped" } else { "Timed out" }.into(),
                    false,
                );
            }
            if let Some(exit) = child.try_wait()? {
                drain()?;
                break (
                    exit.code()
                        .map_or_else(|| "Terminated".to_owned(), |n| format!("Exit {n}")),
                    exit.success(),
                );
            }
            if !batch? {
                std::thread::sleep(Duration::from_millis(35));
            }
        };
        drop(child);
        let elapsed = start.elapsed();
        let finished = stamp(dir)
            .ok()
            .filter(|_| git::task_checkout(dir).ok().as_ref() == Some(&self.checkout));
        let mut output = String::new();
        output.extend(String::from_utf8_lossy(&tail).chars().filter(|&c| {
            c == '\n'
                || c == '\t'
                || (!c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        }));
        Ok(Last {
            command: shell_words::join(self.args),
            status,
            success,
            elapsed,
            started,
            head: self.head.trim()[..8].into(),
            output,
            clipped,
            before,
            finished,
            current: finished,
        })
    }
}

fn profile(cx: &App) -> Option<PathBuf> {
    if !cfg!(unix)
        || !cx.global::<Preferences>().agents_previews
        || !cx
            .try_global::<crate::preferences::AppearanceBaseline>()?
            .0
            .agents_previews
    {
        return None;
    }
    agent_tasks::path(cx)
}
impl Tools {
    pub(in crate::window_view::agent_dashboard::tools) fn testing(&self) -> bool {
        self.patch.as_ref().is_some_and(|r| r.check.field.is_some())
    }
    pub(in crate::window_view::agent_dashboard::tools) fn test_scroll(
        &self,
    ) -> Option<&ScrollHandle> {
        let check = &self.patch.as_ref()?.check;
        check.field.as_ref().map(|_| check.scroll())
    }
    pub(in crate::window_view::agent_dashboard::tools) fn test_guide(
        &self,
    ) -> &'static [(&'static str, &'static str)] {
        let Some(check) = self.patch.as_ref().map(|r| &r.check) else {
            return &[];
        };
        if check.reader.is_some() {
            &[
                ("PgUp/PgDn", "Scroll"),
                ("Home/End", "First / last"),
                ("Esc", "Tests"),
            ]
        } else if check.output().is_some() {
            &[
                ("Tab", "Read output"),
                ("PgUp/PgDn", "Scroll"),
                ("Esc", "Review"),
            ]
        } else if check.cancel.is_some() {
            &[("Esc", "Stop")]
        } else {
            &[("PgUp/PgDn", "Scroll"), ("Esc", "Review")]
        }
    }
    pub(in crate::window_view::agent_dashboard) fn clear_private_test(&mut self, cx: &App) {
        if let Some(r) = &mut self.patch
            && r.check.profile.is_some()
            && r.check.profile != profile(cx)
        {
            r.check = Check::default();
            self.message = "Test details cleared after a privacy or profile change.".into();
        }
    }
}

impl Review {
    pub(in crate::window_view::agent_dashboard::tools) fn begin_refresh(&mut self) -> bool {
        if let Some(last) = &mut self.check.last {
            last.current = None;
            true
        } else {
            false
        }
    }
    fn has_result(&self) -> bool {
        self.check.last.is_some()
    }
    pub(in crate::window_view::agent_dashboard::tools) fn restore_check(
        &mut self,
        previous: &mut Self,
        current: Option<Stamp>,
    ) {
        if !previous.has_result() {
            return;
        }
        self.check = std::mem::take(&mut previous.check);
        self.check.last.as_mut().unwrap().current = current;
    }
}
pub(in crate::window_view::agent_dashboard::tools) fn refresh(dir: &Path) -> Option<Stamp> {
    stamp(dir).ok()
}

impl Root {
    fn toggle_check_output(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        let Some(r) = &mut b.tools.patch else { return };
        let check = &mut r.check;
        let Some(field) = &check.field else { return };
        if check.output().is_none() || field.read(cx).is_composing() {
            return;
        }
        if check.reader.take().is_some() {
            scroll_page(&check.page, "home");
            field.read(cx).focus.focus(w);
        } else {
            check.reader = Some(ScrollHandle::new());
            b.focus.focus(w);
        }
        cx.notify();
    }
    fn close_check(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(b) = &mut self.dashboard else { return };
        let Some(r) = &mut b.tools.patch else { return };
        if let Some(stop) = &r.check.cancel {
            stop.store(true, Ordering::Release);
        } else {
            r.check.field = None;
            b.tools.message.clear();
            b.focus.focus(w);
        }
        cx.notify();
    }
    pub(in crate::window_view::agent_dashboard::tools) fn check_key(
        &mut self,
        key: &str,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let Some(r) = &self.tool().patch else {
            return false;
        };
        let reading = r.check.reader.is_some();
        if (reading || matches!(key, "pageup" | "pagedown")) && scroll_page(r.check.scroll(), key) {
            return true;
        }
        match key {
            "tab" if r.check.output().is_some() => self.toggle_check_output(w, cx),
            "escape" if reading => self.toggle_check_output(w, cx),
            _ if reading => return key == "enter",
            "escape" => self.close_check(w, cx),
            "enter" => self.confirm_check(w, cx),
            _ => return false,
        }
        true
    }
    pub(super) fn open_check(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = profile(cx) else { return };
        let t = self.tool();
        if t.busy || !t.message.is_empty() || t.trees.get(t.index).is_none_or(|tree| tree.locked) {
            return;
        }
        let Some(review) = &mut t.patch else { return };
        if review.data.locked
            || review.data.diff.is_err()
            || review.draft.is_some()
            || review.check.field.is_some()
        {
            return;
        }
        let text = review
            .check
            .last
            .as_ref()
            .map_or("", |last| last.command.as_str());
        let field = cx.new(|cx| {
            let mut f = TextField::new(text, cx);
            f.placeholder = Some("e.g. mise run test");
            f
        });
        cx.subscribe_in(&field, w, |r, f, event: &EditEvent, w, cx| {
            if !r
                .dashboard
                .as_ref()
                .and_then(|b| b.tools.patch.as_ref())
                .is_some_and(|p| p.check.field.as_ref() == Some(&f))
            {
                return;
            }
            match event {
                EditEvent::Cancelled => r.close_check(w, cx),
                EditEvent::Submitted { .. } => r.confirm_check(w, cx),
                EditEvent::Changed(_) => {
                    let tools = r.tool();
                    tools.message.clear();
                    if let Some(page) = tools.test_scroll() {
                        scroll_page(page, "home");
                    }
                    cx.notify();
                }
            }
        })
        .detach();
        field.read(cx).focus.focus(w);
        review.check.page = ScrollHandle::new();
        review.check.field = Some(field);
        review.check.profile = Some(path);
        cx.notify();
    }

    #[cfg(not(unix))]
    fn confirm_check(&mut self, _: &mut Window, _: &mut Cx) {}
    #[cfg(unix)]
    fn confirm_check(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(path) = profile(cx) else { return };
        let t = self.tool();
        let Some(review) = &t.patch else { return };
        let Some(field) = review.check.field.clone() else {
            return;
        };
        if review.check.reader.is_some()
            || review.check.cancel.is_some()
            || review.check.profile.as_ref() != Some(&path)
            || field.read(cx).is_composing()
        {
            return;
        }
        let text = field.read(cx).value().to_owned();
        let args = match parse(&text) {
            Ok(args) => args,
            Err(e) => {
                t.message = e.to_string();
                cx.notify();
                return;
            }
        };
        let Some(permit) = cx.global::<PromptGate>().acquire() else {
            return;
        };
        let data = &review.data;
        let tree = &t.trees[t.index];
        let Ok(diff) = &data.diff else { return };
        let plan = Plan {
            args,
            checkout: data.checkout.clone(),
            head: data.head.clone(),
            main: t.trees[tree.base_index].path.clone(),
            scope: data.scope,
            file: data.file().map(str::to_owned),
            diff: diff.clone(),
        };
        let detail = format!(
            "{} on {}\n\n{}\n\nRuns with your permissions in the live worktree, including unstaged edits. Project code may change files or access the network. Only run commands you trust.",
            data.checkout.root.display(),
            tree.branch,
            shell_words::join(&plan.args)
        );
        let answer = w.prompt(
            PromptLevel::Warning,
            "Run this test command?",
            Some(&detail),
            &["Cancel", "Run"],
            cx,
        );
        cx.spawn_in(w, async move |root, cx| {
            let approved = matches!(answer.await, Ok(1));
            drop(permit);
            if !approved {
                return;
            }
            let Ok(Some(job)) = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let b = r.dashboard.as_mut()?;
                    let check = &mut b.tools.patch.as_mut()?.check;
                    if check.field.as_ref() != Some(&field)
                        || field.read(cx).value() != text
                        || check.reader.is_some()
                        || check.cancel.is_some()
                        || profile(cx).as_ref() != Some(&path)
                    {
                        return None;
                    }
                    let stop = Arc::new(AtomicBool::new(false));
                    check.cancel = Some(stop.clone());
                    check.page = ScrollHandle::new();
                    check.last = None;
                    b.tools.message.clear();
                    b.focus.focus(w);
                    cx.notify();
                    Some(
                        cx.background_executor()
                            .spawn(async move { plan.run(&stop, Duration::from_secs(900)) }),
                    )
                })
                .ok()
                .flatten()
            }) else {
                return;
            };
            let result = job.await;
            let _ = cx.update(|w, cx| {
                root.update(cx, |r, cx| {
                    let Some(b) = &mut r.dashboard else { return };
                    let Some(review) = &mut b.tools.patch else {
                        return;
                    };
                    if review.check.field.as_ref() != Some(&field) {
                        return;
                    }
                    review.check.cancel = None;
                    if profile(cx).as_ref() != Some(&path) {
                        review.check = Check::default();
                    } else {
                        if b.focus.is_focused(w) {
                            field.read(cx).focus.focus(w);
                        }
                        match result {
                            Ok(last) => review.check.last = Some(last),
                            Err(e) => b.tools.message = e.to_string(),
                        }
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

pub(super) fn available(cx: &App) -> bool {
    profile(cx).is_some()
}
pub(super) fn summary(r: &Review) -> Option<Div> {
    let last = r.check.last.as_ref()?;
    let changes = last.changes();
    let mut card = panel()
        .gap_2()
        .child(
            row()
                .child(title("Last run").text_base())
                .child(badge(
                    last.status.clone(),
                    if last.success {
                        color::success()
                    } else {
                        color::danger()
                    },
                ))
                .child(muted(format!(
                    "{} · HEAD {} · {:.1}s",
                    last.started,
                    last.head,
                    last.elapsed.as_secs_f32()
                ))),
        )
        .child(
            div()
                .bg(color::background())
                .rounded_md()
                .px_3()
                .py_2()
                .font_family(FONT_FAMILY)
                .text_sm()
                .child(last.command.clone()),
        );
    if last.clipped {
        card = card.child(
            muted("Output truncated · Only the last 8 KiB are available")
                .text_color(color::warning()),
        );
    }
    if changes.is_empty() {
        card = card.child(muted(
            "HEAD, tracked diffs and untracked paths matched at last check",
        ));
    } else {
        let mut warnings = div()
            .flex()
            .flex_col()
            .gap_1()
            .border_l_2()
            .border_color(color::warning())
            .pl_2();
        for change in changes {
            warnings = warnings.child(muted(change).text_color(color::warning()));
        }
        card = card.child(warnings);
    }
    if r.check.field.is_some()
        || last
            .current
            .is_some_and(|s| s.paths.is_some_and(|(_, n)| n > 0))
    {
        card = card.child(muted(last.coverage()).text_xs());
    }
    Some(card)
}
pub(super) fn view(r: &Review, field: &Entity<TextField>, w: &Window, cx: &Cx) -> Div {
    if r.check.reader.is_some()
        && let Some(output) = r.check.output()
    {
        return div()
            .flex()
            .flex_col()
            .gap_3()
            .w_full()
            .child(
                row()
                    .child(
                        button(
                            "check-output-back",
                            "‹ Tests",
                            false,
                            cx,
                            Root::toggle_check_output,
                        )
                        .child(crate::keycap::cap("Esc")),
                    )
                    .child(title("Command output").ml_2())
                    .child(
                        muted(match output.lines().count() {
                            1 => "1 line".to_owned(),
                            n => format!("{n} lines"),
                        })
                        .ml_auto(),
                    ),
            )
            .children(summary(r))
            .child(
                panel().child(
                    div()
                        .font_family(FONT_FAMILY)
                        .text_sm()
                        .child(output.to_owned()),
                ),
            );
    }
    let running = r.check.cancel.is_some();
    let mut body = div()
        .flex()
        .flex_col()
        .w_full()
        .max_w(px(760.))
        .mx_auto()
        .gap_3()
        .child(
            row()
                .child(
                    button(
                        "check-back",
                        if running { "Stop" } else { "‹ Review" },
                        false,
                        cx,
                        Root::close_check,
                    )
                    .child(crate::keycap::cap("Esc")),
                )
                .child(title("Tests").ml_2()),
        );
    let mut form = panel()
        .p_4()
        .gap_3()
        .child(
            row()
                .child(title(r.data.checkout.branch.clone()).text_base())
                .child(muted(format!("HEAD {}", &r.data.head[..8]))),
        )
        .child(muted(r.data.checkout.root.display().to_string()).font_family(FONT_FAMILY));
    if running {
        form = form
            .child(
                div()
                    .font_family(FONT_FAMILY)
                    .text_sm()
                    .child(field.read(cx).value().to_owned()),
            )
            .child(muted(
                if r.check.cancel.as_ref().unwrap().load(Ordering::Acquire) {
                    "Stopping…"
                } else {
                    "Checking the checkout and running locally…"
                },
            ));
    } else {
        form = form
            .child(title("Test command").text_base())
            .child(
                div()
                    .p_2()
                    .border_1()
                    .rounded_md()
                    .border_color(if field.read(cx).focus.is_focused(w) {
                        color::selected_border()
                    } else {
                        color::border()
                    })
                    .bg(color::background())
                    .child(field.clone()),
            )
            .child(muted(
                "One command with quoted arguments. No shell expansion or interactive input.",
            ))
            .child(
                row()
                    .child(muted("15 min limit · Leaving Review stops the run"))
                    .child(
                        primary(button(
                            "check-run",
                            "Review command",
                            false,
                            cx,
                            Root::confirm_check,
                        ))
                        .py_1()
                        .child(crate::keycap::cap("Enter"))
                        .ml_auto(),
                    ),
            );
    }
    body = body.child(form);
    if let Some(summary) = summary(r) {
        body = body.child(summary);
        if let Some(output) = r.check.output() {
            let lines = output.lines().count();
            let skip = lines.saturating_sub(6);
            let preview = output.lines().skip(skip).collect::<Vec<_>>().join("\n");
            body = body.child(
                panel()
                    .child(
                        row()
                            .child(title("Command output").text_base())
                            .when(skip > 0, |d| {
                                d.child(muted(format!("Last 6 of {lines} lines")).text_xs().ml_3())
                            })
                            .child(
                                button(
                                    "check-output",
                                    "Expand",
                                    false,
                                    cx,
                                    Root::toggle_check_output,
                                )
                                .child(crate::keycap::cap("Tab"))
                                .ml_auto(),
                            ),
                    )
                    .child(div().font_family(FONT_FAMILY).text_xs().child(preview)),
            );
        }
    }
    body.child(muted("Compares HEAD, staged and unstaged diffs, and untracked paths. Untracked contents and ignored files are excluded. Results stay in this review."))
}

#[cfg(all(test, unix))]
mod tests {
    #[cfg(feature = "ui-tests")]
    use super::Preferences;
    use super::{AtomicBool, Duration, Ordering, Path, Plan, Result, git, parse, stamp};
    fn plan(dir: &Path, command: &str) -> Result<Plan> {
        let scope = git::ReviewScope::Unstaged;
        let data = git::review(dir, dir, scope, None)?;
        Ok(Plan {
            args: parse(command)?,
            checkout: data.checkout,
            head: data.head,
            main: dir.to_owned(),
            scope,
            file: None,
            diff: data.diff?,
        })
    }
    #[test]
    fn agent_review_check_process_evidence() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        let stop = AtomicBool::new(false);
        let run = |text: &str| plan(&dir, text)?.run(&stop, Duration::from_secs(5));
        let ok = run("/usr/bin/printf '%s' 'literal $(false)'")?;
        assert!(ok.success && ok.changes().is_empty());
        assert_eq!(ok.output, "literal $(false)");
        let failed = run("/bin/sh -c 'echo error >&2; exit 7'")?;
        assert!(!failed.success && failed.output.contains("error"));
        assert_eq!(failed.status, "Exit 7");
        let noisy = run("/usr/bin/printf '%12000s' done")?;
        assert!(noisy.clipped && noisy.output.ends_with("done") && noisy.output.len() == 8192);
        let changed = run("/bin/sh -c 'echo new > \"shared file\"'")?;
        assert!(changed.success && changed.changes() == ["Changed during run · unstaged diff"]);
        let after = stamp(&dir)?;
        git::git(&dir, &["add", "shared file"])?;
        assert_ne!(stamp(&dir)?, after);
        assert!(parse("test 'missing").is_err());
        assert!(parse("test\nagain").is_err());
        Ok(())
    }
    #[test]
    fn agent_review_check_large_checkout_from_selected_file() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        let large = dir.join("zz-large.txt");
        std::fs::write(&large, "initial\n")?;
        git::git(&dir, &["add", "zz-large.txt"])?;
        std::fs::write(&large, "large change\n".repeat(360_000))?;
        std::fs::write(dir.join("shared file"), "small change\n")?;
        let scope = git::ReviewScope::Unstaged;
        assert!(git::review(&dir, &dir, scope, None)?.diff.is_err());
        let file = "shared file";
        let data = git::review(&dir, &dir, scope, Some(file))?;
        let plan = Plan {
            args: parse("/bin/sh -c 'echo end >> zz-large.txt'")?,
            checkout: data.checkout,
            head: data.head,
            main: dir.clone(),
            scope,
            file: Some(file.into()),
            diff: data.diff?,
        };
        let mut result = plan.run(&AtomicBool::new(false), Duration::from_secs(5))?;
        assert!(result.success);
        assert_eq!(result.changes(), ["Changed during run · unstaged diff"]);
        git::git(&dir, &["add", "zz-large.txt"])?;
        result.current = Some(stamp(&dir)?);
        assert_eq!(
            result.changes()[1],
            "Changed since run · staged diff, unstaged diff"
        );
        Ok(())
    }

    #[test]
    fn agent_review_check_rejects_incomplete_git_streams() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        let args = ["rev-parse", "HEAD"];
        let bytes = git::git_bytes(&dir, &args)?;
        assert_eq!(
            git::patch_digest(&dir, &args, bytes.len())?,
            super::digest(&bytes)
        );
        assert!(git::patch_digest(&dir, &args, bytes.len() - 1).is_err());
        assert!(git::patch_digest(&dir, &["rev-parse", "HEAD", "missing-ref"], 1024).is_err());
        Ok(())
    }

    #[test]
    fn agent_review_check_separates_paths_index_and_worktree() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        let file = dir.join("new file");
        std::fs::write(&file, "before")?;
        let mut result =
            plan(&dir, "/usr/bin/true")?.run(&AtomicBool::new(false), Duration::from_secs(5))?;
        assert_eq!(result.coverage(), "1 untracked path · Contents unchecked");
        std::fs::write(&file, "different content")?;
        result.current = Some(stamp(&dir)?);
        assert!(result.changes().is_empty());
        std::fs::rename(&file, dir.join("new name"))?;
        result.current = Some(stamp(&dir)?);
        assert_eq!(result.changes(), ["Changed since run · untracked paths"]);
        git::git(&dir, &["add", "new name"])?;
        result.current = Some(stamp(&dir)?);
        assert_eq!(
            result.changes(),
            ["Changed since run · staged diff, untracked paths"]
        );
        std::fs::write(dir.join("new name"), "unstaged")?;
        result.current = Some(stamp(&dir)?);
        assert_eq!(
            result.changes(),
            ["Changed since run · staged diff, unstaged diff, untracked paths"]
        );
        // APFS rejects non-UTF-8 names. Exercise raw Git records directly.
        let raw = super::path_summary(b"file-\xff\0line\nbreak\0");
        assert_eq!(raw.1, 2);
        assert_ne!(raw, super::path_summary(b"file-\xfe\0line\nbreak\0"));
        // Simulate a failed path listing without losing the tracked edits.
        result.current.as_mut().unwrap().paths = None;
        assert_eq!(
            result.changes(),
            [
                "Changed since run · staged diff, unstaged diff",
                "Untracked paths unverified"
            ]
        );
        result.current = None;
        assert_eq!(result.changes(), ["Refresh to check files"]);
        result.finished = None;
        assert_eq!(result.changes(), ["Checkout unverified at exit"]);
        Ok(())
    }
    #[test]
    fn agent_review_check_head_and_ignored_output() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        std::fs::write(dir.join(".git/info/exclude"), "generated.log\n")?;
        let mut result = plan(&dir, "/usr/bin/touch generated.log")?
            .run(&AtomicBool::new(false), Duration::from_secs(5))?;
        assert!(result.changes().is_empty());
        assert_eq!(result.coverage(), "No untracked paths at last check");
        git::git(
            &dir,
            &[
                "-c",
                "user.email=review@example.org",
                "-c",
                "user.name=Review",
                "commit",
                "--allow-empty",
                "--no-gpg-sign",
                "-m",
                "New HEAD",
            ],
        )?;
        result.current = Some(stamp(&dir)?);
        assert_eq!(result.changes(), ["Changed since run · HEAD"]);
        Ok(())
    }
    #[test]
    fn agent_review_check_stale_timeout_and_cancel() -> Result<()> {
        let (_d, dir) = git::fixture()?;
        let stop = AtomicBool::new(false);
        let stale = plan(&dir, "/usr/bin/touch marker")?;
        std::fs::write(dir.join("shared file"), "changed")?;
        assert!(stale.run(&stop, Duration::from_secs(2)).is_err());
        assert!(!dir.join("marker").exists());
        let timed = plan(&dir, "/bin/sleep 10")?.run(&stop, Duration::from_millis(50))?;
        assert_eq!(timed.status, "Timed out");
        let pending = plan(&dir, "/bin/sh -c 'touch started; sleep 10'")?;
        let cancelled = std::thread::scope(|scope| {
            let job = scope.spawn(|| pending.run(&stop, Duration::from_secs(4)));
            for _ in 0..250 {
                if dir.join("started").exists() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            stop.store(true, Ordering::Release);
            job.join().unwrap()
        })?;
        assert_eq!(cancelled.status, "Stopped");
        Ok(())
    }
    #[cfg(feature = "ui-tests")]
    #[gpui::test]
    fn agent_review_check_keyboard(cx: &mut gpui::TestAppContext) {
        use crate::{
            preferences::AppearanceBaseline,
            window_view::agent_ui_tests::{setup, workspace},
        };
        let (d, dir) = git::fixture().unwrap();
        setup(cx);
        let mut prefs = Preferences::agent_test_profile(d.path().join("settings.json"));
        prefs.agents_enabled = true;
        prefs.agents_previews = true;
        cx.update(|cx| {
            cx.set_global(prefs.clone());
            cx.set_global(AppearanceBaseline(prefs.clone()));
        });
        let h = cx.add_window(workspace);
        let key = |cx: &mut gpui::TestAppContext, k: &str| {
            cx.simulate_keystrokes(h.into(), k);
            cx.run_until_parked();
        };
        key(cx, "ctrl-alt-a");
        h.update(cx, |r, w, cx| {
            r.show_agent_tools("g", Some(dir.clone()), w, cx)
        })
        .unwrap();
        cx.run_until_parked();
        key(cx, "enter");
        key(cx, "t");
        h.update(cx, |r, w, cx| {
            let field = r
                .tool()
                .patch
                .as_ref()
                .unwrap()
                .check
                .field
                .clone()
                .unwrap();
            assert!(field.read(cx).focus.is_focused(w));
            field.update(cx, |f, cx| {
                f.replace_draft("/bin/sh -c 'touch marker && seq 1 160'", cx)
            });
        })
        .unwrap();
        key(cx, "enter");
        assert!(cx.pending_prompt().unwrap().1.contains("touch marker"));
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert!(!dir.join("marker").exists());
        key(cx, "enter");
        cx.simulate_prompt_answer("Run");
        cx.run_until_parked();
        assert!(dir.join("marker").exists());
        h.update(cx, |r, w, cx| {
            let field = r
                .tool()
                .patch
                .as_ref()
                .unwrap()
                .check
                .field
                .as_ref()
                .unwrap();
            assert!(field.read(cx).focus.is_focused(w));
        })
        .unwrap();
        cx.simulate_window_resize(h.into(), gpui::size(gpui::px(760.), gpui::px(540.)));
        cx.run_until_parked();
        let offset = |cx: &mut gpui::TestAppContext| {
            h.update(cx, |r, _, _| {
                let scroll = r.tool().test_scroll().unwrap();
                (scroll.offset().y, scroll.max_offset().height)
            })
            .unwrap()
        };
        key(cx, "pagedown");
        assert!(offset(cx).0 < gpui::px(0.));
        h.update(cx, |r, w, cx| {
            let check = &r.tool().patch.as_ref().unwrap().check;
            let field = check.field.as_ref().unwrap();
            assert!(field.read(cx).focus.is_focused(w));
            field.update(cx, |f, cx| f.replace_draft("draft command", cx));
        })
        .unwrap();
        key(cx, "tab");
        assert_eq!(offset(cx).0, gpui::px(0.));
        key(cx, "pagedown");
        assert!(offset(cx).0 < gpui::px(0.));
        key(cx, "end");
        let (y, max) = offset(cx);
        assert!(max > gpui::px(1000.));
        assert_eq!(y, -max);
        key(cx, "pageup");
        assert!(offset(cx).0 > y);
        key(cx, "home");
        assert_eq!(offset(cx).0, gpui::px(0.));
        key(cx, "enter");
        assert!(cx.pending_prompt().is_none());
        key(cx, "escape");
        h.update(cx, |r, w, cx| {
            let check = &r.tool().patch.as_ref().unwrap().check;
            assert!(check.reader.is_none());
            let field = check.field.as_ref().unwrap().read(cx);
            assert!(field.focus.is_focused(w));
            assert_eq!(field.value(), "draft command");
        })
        .unwrap();
        key(cx, "escape");
        std::fs::write(dir.join("shared file"), "modified").unwrap();
        key(cx, "r");
        h.update(cx, |r, _, cx| {
            let check = &r.tool().patch.as_ref().unwrap().check;
            assert!(check.field.is_none());
            assert_eq!(
                check.last.as_ref().unwrap().changes(),
                [
                    "Changed during run · untracked paths",
                    "Changed since run · unstaged diff"
                ]
            );
            prefs.agents_privacy = true;
            cx.set_global(prefs);
            cx.notify();
        })
        .unwrap();
        cx.run_until_parked();
        h.update(cx, |r, _, _| {
            assert!(!r.tool().patch.as_ref().unwrap().has_result())
        })
        .unwrap();
    }
}
