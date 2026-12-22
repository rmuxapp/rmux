//! A Review command and its helper are siblings in a private process group.
//! The helper receives no command, output, directory or target PID. Losing
//! the app's socket makes it terminate its own group, even after an app crash.
use std::{
    io::{self, Read, Write},
    os::{
        fd::{AsFd, OwnedFd},
        unix::{net::UnixStream, process::CommandExt},
    },
    process::{Child, Command, Stdio},
    time::Duration,
};

const HELLO: &[u8] = b"rmux-review-v1";
const READY: u8 = 1;

pub fn helper() -> io::Result<()> {
    // Never signal an inherited group. Require a working socket on stdin,
    // not a terminal or pipe from an ordinary command-line invocation.
    if unsafe { libc::getpgrp() } != std::process::id() as i32 {
        return Err(io::Error::other("Missing private command group"));
    }
    let mut input = UnixStream::from(io::stdin().as_fd().try_clone_to_owned()?);
    input.peer_addr()?;
    input.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut hello = [0; HELLO.len()];
    input.read_exact(&mut hello)?;
    if hello != HELLO {
        return Err(io::Error::other("Invalid review connection"));
    }
    input.set_read_timeout(None)?;
    input.write_all(&[READY])?;
    loop {
        match input.read(&mut [0]) {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            _ => break,
        }
    }
    // SAFETY: the helper is the leader. No PID from the caller is accepted.
    unsafe {
        libc::kill(0, libc::SIGKILL);
    }
    Err(io::Error::last_os_error())
}

struct Group {
    leader: Child,
    control: UnixStream,
}

impl Group {
    fn start() -> io::Result<Self> {
        let (control, peer) = UnixStream::pair()?;
        control.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut command = Command::new(std::env::current_exe()?);
        #[cfg(not(test))]
        command.arg("--rmux-review-guard");
        #[cfg(test)]
        command
            .args(["--exact", "agent_check_guard::tests::helper_entry"])
            .env("RMUX_TEST_REVIEW_GUARD", "1");
        let leader = command
            .process_group(0)
            .stdin(OwnedFd::from(peer))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        drop(command);
        let mut group = Self { leader, control };
        group.control.write_all(HELLO)?;
        let mut ack = [0];
        group.control.read_exact(&mut ack)?;
        if ack != [READY] {
            return Err(io::Error::other("Review helper unavailable"));
        }
        group.control.set_nonblocking(true)?;
        Ok(group)
    }

    fn alive(&mut self) -> bool {
        matches!(self.control.read(&mut [0]), Err(e) if matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted))
    }
}
impl Drop for Group {
    fn drop(&mut self) {
        // SAFETY: the leader is our direct child and has never been reaped.
        // Its ID cannot be reused before this signal. Also stop any workers
        // remaining after a successful test command has returned.
        unsafe {
            libc::kill(-(self.leader.id() as i32), libc::SIGKILL);
        }
        let _ = self.leader.kill();
        let _ = self.leader.wait();
    }
}

pub struct Run {
    group: Option<Group>,
    child: Child,
}
impl Run {
    pub fn spawn(command: &mut Command) -> io::Result<Self> {
        let group = Group::start()?;
        let child = command.process_group(group.leader.id() as i32).spawn()?;
        Ok(Self {
            group: Some(group),
            child,
        })
    }

    pub fn try_wait(&mut self) -> io::Result<Option<std::process::ExitStatus>> {
        if !self.group.as_mut().is_some_and(Group::alive) {
            return Err(io::Error::other(
                "Review helper disconnected. Test stopped.",
            ));
        }
        self.child.try_wait()
    }
}
impl Drop for Run {
    fn drop(&mut self) {
        drop(self.group.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Instant};

    #[test]
    fn helper_entry() {
        if std::env::var_os("RMUX_TEST_REVIEW_GUARD").is_some() {
            helper().unwrap();
        }
    }

    // Use inherited stdout as a liveness witness. A worker holds its write
    // end until killed, so EOF proves cleanup without signalling a reused PID.
    fn workers() -> Command {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 20 & echo ready; wait"]);
        cmd
    }

    #[test]
    fn app_entry() {
        if std::env::var_os("RMUX_TEST_REVIEW_PARENT").is_some() {
            let _run = Run::spawn(&mut workers()).unwrap();
            thread::sleep(Duration::from_secs(20));
        }
    }

    #[test]
    fn agent_review_guard_exit_and_siblings() -> io::Result<()> {
        let (mut reader, writer) = UnixStream::pair()?;
        reader.set_read_timeout(Some(Duration::from_secs(4)))?;
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "sleep 20 & echo ready"])
            .stdout(OwnedFd::from(writer));
        let mut run = Run::spawn(&mut cmd)?;
        drop(cmd);
        let deadline = Instant::now() + Duration::from_secs(4);
        while run.try_wait()?.is_none() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let mut ready = [0; 6];
        reader.read_exact(&mut ready)?;
        assert_eq!(&ready, b"ready\n");
        reader.set_nonblocking(true)?;
        assert_eq!(
            reader.read(&mut [0]).unwrap_err().kind(),
            io::ErrorKind::WouldBlock
        );
        reader.set_nonblocking(false)?;
        drop(run);
        assert_eq!(reader.read(&mut [0])?, 0);
        Ok(())
    }

    #[test]
    fn agent_review_guard_lost_helper() -> io::Result<()> {
        let (mut reader, writer) = UnixStream::pair()?;
        reader.set_read_timeout(Some(Duration::from_secs(4)))?;
        let mut run = Run::spawn(workers().stdout(OwnedFd::from(writer)))?;
        let mut ready = [0; 6];
        reader.read_exact(&mut ready)?;
        assert_eq!(&ready, b"ready\n");
        run.group.as_mut().unwrap().leader.kill()?;
        let deadline = Instant::now() + Duration::from_secs(4);
        while let Ok(status) = run.try_wait() {
            assert!(status.is_none() && Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        drop(run);
        assert_eq!(reader.read(&mut [0])?, 0);
        Ok(())
    }

    #[test]
    fn agent_review_guard_abrupt_exit() -> io::Result<()> {
        let (mut socket, writer) = UnixStream::pair()?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        let mut app = Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "agent_check_guard::tests::app_entry",
                "--nocapture",
            ])
            .env("RMUX_TEST_REVIEW_PARENT", "1")
            .stdout(OwnedFd::from(writer))
            .spawn()?;
        let mut ready = Vec::new();
        while !ready.ends_with(b"ready\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte)?;
            ready.push(byte[0]);
            assert!(ready.len() < 4096);
        }
        let mut unrelated = Command::new("/bin/sleep").arg("10").spawn()?;
        app.kill()?;
        app.wait()?;
        let end = socket.read(&mut [0]);
        let survived = unrelated.try_wait()?.is_none();
        let _ = unrelated.kill();
        unrelated.wait()?;
        assert!(survived);
        assert_eq!(end?, 0);
        Ok(())
    }
}
