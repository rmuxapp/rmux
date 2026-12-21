//! In-memory demo session service. Emits terminal output without owning a view
//! or terminal parser; deliberately does not execute commands on the host.
use crate::{sample_input::SampleInput, terminal_text::Grapheme};
use std::collections::VecDeque;
const HISTORY_ENTRIES: usize = 32;
const HISTORY_BYTES: usize = 16 * 1024;

/// Local demo tasks belong to sessions, so moving or renaming a pane preserves progress.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoTask {
    Checkout, Handbook, Retry, Deploy, TestsPassed, DocsUpdated,
}
impl DemoTask {
    pub fn agent(self) -> &'static str {
        match self {
            Self::Handbook | Self::DocsUpdated | Self::Deploy => "Claude Code",
            _ => "Codex",
        }
    }
    pub fn status(self) -> &'static str {
        match self {
            Self::Checkout => "Approval",
            Self::Handbook => "Question",
            Self::Retry => "Working 48%",
            _ => "Done",
        }
    }
    pub fn reply(self) -> Option<&'static str> {
        match self {
            Self::Checkout => Some("approve"),
            Self::Handbook => Some("python"),
            _ => None,
        }
    }
    pub fn waiting(self) -> bool { self.reply().is_some() }

    pub fn respond(&mut self, answer: &str) -> Option<&'static str> {
        let (next, message) = match (*self, answer) {
            (Self::Checkout, "approve") => (Self::TestsPassed, "Checkout tests passed (sample). 20 passed, 0 failed.\r\nOpen Agents to see the completed task.\r\n"),
            (Self::Handbook, "python" | "typescript") => (Self::DocsUpdated, "Quickstart example updated (sample).\r\nOpen Agents to review the result.\r\n"),
            _ => return None,
        };
        *self = next;
        Some(message)
    }
}

#[derive(Clone, Default)]
pub struct SampleSession {
    pub task: Option<DemoTask>,
    directory: String,
    draft: SampleInput,
    history: VecDeque<String>,
    history_bytes: usize,
    history_index: Option<usize>,
    unfinished: Option<SampleInput>,
}
impl SampleSession {
    pub fn in_directory(directory: String) -> Self { Self { directory, ..Self::default() } }
    pub fn directory(&self) -> &str { if self.directory.is_empty() { "/home/demo" } else { &self.directory } }
    pub fn project_directory(name: &str) -> String {
        let name: String = name.chars().filter(|ch| ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.')).take(64).collect();
        let name = if name.is_empty() || matches!(name.as_str(), "." | "..") { "workspace" } else { &name };
        format!("/home/demo/projects/{name}")
    }
    pub fn display(&self, columns: u16) -> String { self.draft.display(columns) }

    fn remember(&mut self) {
        let text = self.draft.text();
        if !text.trim().is_empty() && self.history.back().is_none_or(|last| last != text) {
            while self.history.len() >= HISTORY_ENTRIES || self.history_bytes + text.len() > HISTORY_BYTES {
                let Some(oldest) = self.history.pop_front() else { break; };
                self.history_bytes -= oldest.len();
            }
            self.history.push_back(text.to_owned());
            self.history_bytes += text.len();
        }
        self.history_index = None;
        self.unfinished = None;
    }
    fn recall(&mut self, older: bool, measure: impl FnOnce(&str) -> Option<Vec<Grapheme>>) -> Result<bool, &'static str> {
        let index = if older {
            self.history_index.unwrap_or(self.history.len()).checked_sub(1)
        } else {
            self.history_index.map(|index| index + 1)
        };
        let Some(index) = index else { return Ok(false); };
        if index == self.history.len() {
            if let Some(draft) = self.unfinished.take() { self.draft = draft; }
            self.history_index = None;
            return Ok(true);
        }
        let mut recalled = SampleInput::default();
        // Measure before changing navigation state so a failure preserves both
        // the visible draft and the original unfinished line/cursor.
        recalled.append(&self.history[index], measure)?;
        let previous = std::mem::replace(&mut self.draft, recalled);
        if self.history_index.is_none() { self.unfinished = Some(previous); }
        self.history_index = Some(index);
        Ok(true)
    }

    /// Consume unbracketed terminal paste bytes transactionally. The sample
    /// service has no bracketed-paste negotiation; real shell backends own that.
    pub fn paste(&mut self, text: &str, columns: u16,
        mut measure: impl FnMut(&str) -> Option<Vec<Grapheme>>) -> Result<String, &'static str> {
        if text.len() > crate::sample_input::MAX_INPUT_BYTES {
            return Err("Sample paste is limited to 4 KiB.");
        }
        if text.chars().any(|c| c.is_control() && c != '\r' && c != '\n') {
            return Err("Sample paste contains unsupported control characters.");
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let mut pending = self.clone();
        let mut output = String::new();
        for (index, line) in normalized.split('\n').enumerate() {
            if index > 0 { output.push_str(&pending.input("\r", columns, &mut measure)?.unwrap()); }
            if let Some(echo) = pending.input(line, columns, &mut measure)? { output.push_str(&echo); }
            if output.len() > 1024 * 1024 { return Err("Sample paste produces too much output."); }
        }
        *self = pending;
        Ok(output)
    }

    /// None means an unsupported/empty input event; errors preserve the draft.
    pub fn input(&mut self, input: &str, columns: u16,
        measure: impl FnOnce(&str) -> Option<Vec<Grapheme>>) -> Result<Option<String>, &'static str> {
        let mut output = String::new();
        match input {
            "\r" => {
                output.push_str(&format!("\r\x1b[2K$ {}\r\n", self.draft.text()));
                if let Some(text) = self.draft.text().strip_prefix("echo ") {
                    output.push_str(text);
                    output.push_str("\r\n");
                }
                if self.draft.text().trim() == "logs" {
                    for line in 1..=80 { output.push_str(&format!("Sample log {line:03}: workspace ready\r\n")); }
                }
                if self.draft.text().trim() == "pwd" { output.push_str(self.directory()); output.push_str("\r\n"); }
                let command = self.draft.text().trim();
                output.push_str(match command {
                    "approve" | "python" | "typescript" => self.task.as_mut()
                        .and_then(|task| task.respond(command))
                        .unwrap_or("Unknown sample command. Try help.\r\n"),
                    "help" => "Sample commands: help, clear, ls, pwd, git status, git branch --show-current, logs, echo <text>\r\nNo shell or server access.\r\n",
                    "logs" | "pwd" | "" => "",
                    "git branch --show-current" => "main\r\n",
                    "git status" => "On branch main\r\nNothing to commit, working tree clean (sample session)\r\n",
                    "ls" => "\x1b[34mcrates/  docs/  scripts/\x1b[0m  Cargo.toml\r\n",
                    "clear" => "\x1b[2J\x1b[H",
                    _ if self.draft.text().starts_with("echo ") => "",
                    _ => "Unknown sample command. Try help.\r\n",
                });
                self.remember();
                self.draft.clear();
            }
            "\x1b[A" | "\x1bOA" | "\x10" => { if !self.recall(true, measure)? { return Ok(None); } }
            "\x1b[B" | "\x1bOB" | "\x0e" => { if !self.recall(false, measure)? { return Ok(None); } }
            "\x7f" | "\x08" => self.draft.delete(true, measure)?,
            "\x1b[3~" | "\x04" => self.draft.delete(false, measure)?,
            "\x1b[D" | "\x1bOD" | "\x02" => self.draft.move_cursor(true, false),
            "\x1b[C" | "\x1bOC" | "\x06" => self.draft.move_cursor(false, false),
            "\x1bb" | "\x1b[1;3D" | "\x1b[1;5D" => self.draft.move_cursor(true, true),
            "\x1bf" | "\x1b[1;3C" | "\x1b[1;5C" => self.draft.move_cursor(false, true),
            "\x01" | "\x1b[H" | "\x1bOH" | "\x1b[1~" => self.draft.edge(false),
            "\x05" | "\x1b[F" | "\x1bOF" | "\x1b[4~" => self.draft.edge(true),
            "\x03" => {
                output.push_str(&format!("\r\x1b[2K$ {}^C\r\n", self.draft.text()));
                self.draft.clear();
                self.history_index = None;
                self.unfinished = None;
            }
            "\x15" => self.draft.erase_to_edge(false, measure)?,
            "\x0b" => self.draft.erase_to_edge(true, measure)?,
            text => {
                if text.is_empty() || text.chars().any(char::is_control) { return Ok(None); }
                self.draft.append(text, measure)?;
            }
        }
        output.push_str(&self.display(columns));
        Ok(Some(output))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn send(session: &mut SampleSession, input: &str) -> String {
        session.input(input, 80, |_| panic!("ASCII requires no measurement")).unwrap().unwrap()
    }
    #[test]
    fn sample_agent_replies_are_scoped_to_the_waiting_session() {
        let mut s = SampleSession { task: Some(DemoTask::Checkout), ..Default::default() };
        send(&mut s, "python");
        assert!(send(&mut s,"\r").contains("Unknown"));
        assert!(s.task.unwrap().waiting());
        send(&mut s, "approve");
        assert!(send(&mut s,"\r").contains("20 passed"));
        assert_eq!(s.task,Some(DemoTask::TestsPassed));
        let mut docs = SampleSession { task: Some(DemoTask::Handbook), ..Default::default() };
        assert!(docs.paste("typescript\n", 80, |_| unreachable!()).unwrap().contains("updated"));
        assert_eq!(docs.task, Some(DemoTask::DocsUpdated));
    }
    #[test]
    fn sample_project_context_matches_commands_and_survives_clone() {
        let directory = SampleSession::project_directory("site / 世界");
        assert_eq!(directory, "/home/demo/projects/site世界");
        assert_eq!(SampleSession::project_directory(".."), "/home/demo/projects/workspace");
        let mut session = SampleSession::in_directory(directory.clone());
        send(&mut session, "pwd");
        assert!(send(&mut session, "\r").contains(&format!("{directory}\r\n")));
        send(&mut session, "git branch --show-current");
        assert!(send(&mut session, "\r").contains("main\r\n"));
        assert_eq!(session.clone().directory(), directory);
    }
    #[test]
    fn history_restores_unfinished_cursor_and_keeps_sessions_independent() {
        let mut session = SampleSession::default();
        for command in ["echo first", "echo second", "echo second"] {
            send(&mut session, command); send(&mut session, "\r");
        }
        assert_eq!(session.history.len(), 2);
        send(&mut session, "echo draft"); send(&mut session, "\x01");
        let draft = session.display(80);
        assert!(send(&mut session, "\x1b[A").contains("echo second"));
        assert!(send(&mut session, "\x10").contains("echo first"));
        assert!(session.input("\x1b[A", 80, |_| None).unwrap().is_none());
        send(&mut session, " edited");
        assert!(send(&mut session, "\x1bOB").contains("echo second"));
        assert_eq!(send(&mut session, "\x0e"), draft);
        send(&mut session, "X");
        assert_eq!(session.draft.text(), "Xecho draft");
        send(&mut session, "\x1bOA"); send(&mut session, "\x03");
        assert!(session.unfinished.is_none() && session.history_index.is_none());
        assert!(send(&mut session, "\x1b[A").contains("echo second"));
        assert!(SampleSession::default().input("\x1b[A", 80, |_| None).unwrap().is_none());
    }
    #[test]
    fn history_is_bounded_and_failed_recall_preserves_the_draft() {
        let mut session = SampleSession::default();
        for index in 0..40 {
            send(&mut session, &format!("echo {index}")); send(&mut session, "\r");
        }
        assert_eq!(session.history.len(), HISTORY_ENTRIES);
        assert_eq!(session.history.front().unwrap(), "echo 8");
        for index in 0..10 {
            send(&mut session, &format!("{index}{}", "x".repeat(4095))); send(&mut session, "\r");
        }
        assert_eq!(session.history_bytes, HISTORY_BYTES);
        assert_eq!(session.history.len(), 4);
        let measure = |text: &str| Some(text.char_indices().map(|(offset, ch)| Grapheme { end: offset + ch.len_utf8(), width: 1 }).collect());
        session.input("echo é", 80, measure).unwrap(); send(&mut session, "\r");
        send(&mut session, "unfinished");
        let before = session.display(80);
        assert!(session.input("\x1b[A", 80, |_| None).is_err());
        assert_eq!(session.display(80), before);
        assert!(session.unfinished.is_none() && session.history_index.is_none());
        assert!(session.input("\x1b[A", 80, measure).unwrap().unwrap().contains("echo é"));
        assert_eq!(send(&mut session, "\x1b[B"), before);
    }
    #[test]
    fn cursor_editing_and_word_navigation_preserve_the_command() {
        let mut session = SampleSession::default();
        send(&mut session, "echo alpha beta");
        send(&mut session, "\x1bb");
        send(&mut session, "new ");
        send(&mut session, "\x1bf");
        send(&mut session, "!");
        assert!(send(&mut session, "\r").contains("\r\nalpha new beta!\r\n"));
        send(&mut session, "echo old");
        send(&mut session, "\x01");
        for _ in 0..5 { send(&mut session, "\x1b[C"); }
        send(&mut session, "\x1b[3~");
        send(&mut session, "\x05");
        send(&mut session, "\x7f");
        assert!(send(&mut session, "\r").contains("\r\nl\r\n"));
        send(&mut session, "discard echo keep discard");
        send(&mut session, "\x01");
        for _ in 0..8 { send(&mut session, "\x06"); }
        send(&mut session, "\x15");
        send(&mut session, "\x05");
        send(&mut session, "\x1bb");
        send(&mut session, "\x0b");
        assert!(send(&mut session, "\r").contains("\r\nkeep \r\n"));
    }
    #[test]
    fn sessions_keep_independent_drafts_and_interrupt_without_execution() {
        let mut first = SampleSession::default();
        let mut second = SampleSession::default();
        send(&mut first, "echo first");
        send(&mut second, "echo second");
        assert_eq!(send(&mut first, "\r"), "\r\x1b[2K$ echo first\r\nfirst\r\n\r\x1b[2K$ ");
        assert!(send(&mut second, "\x03").contains("echo second^C\r\n"));
        assert_eq!(second.display(80), "\r\x1b[2K$ ");
        assert!(second.input("\x1b[A", 80, |_| None).unwrap().is_none());
        send(&mut second, "logs");
        let logs = send(&mut second, "\r");
        assert_eq!(logs.matches("Sample log ").count(), 80);
    }
    #[test]
    fn multiline_paste_normalizes_line_endings_and_keeps_final_draft() {
        let mut session = SampleSession::default();
        send(&mut session, "echo ");
        let output = session.paste("one\r\necho two\recho three\necho draft", 80, |_| None).unwrap();
        for line in ["one", "two", "three"] { assert!(output.contains(&format!("\r\n{line}\r\n"))); }
        assert_eq!(session.display(80), "\r\x1b[2K$ echo draft");
        assert!(session.paste("\x03", 80, |_| None).is_err());
        assert!(session.paste(&"x".repeat(4097), 80, |_| None).is_err());
        assert!(session.paste(&"logs\n".repeat(800), 80, |_| None).is_err());
        assert_eq!(session.display(80), "\r\x1b[2K$ echo draft");
    }
}
