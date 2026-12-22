//! A foreground Serve session belongs to one window. The helper retains a
//! pipe to the app so even an abrupt app exit shuts down the proxy.
use anyhow::{Context, Result, ensure};
use std::{
    io::{Read, Write},
    process::{Child, Command, Stdio},
    time::Duration,
};

pub fn helper() -> Result<()> {
    let mut input = std::io::stdin();
    let mut bytes = [0; 2];
    input.read_exact(&mut bytes)?;
    let port = u16::from_be_bytes(bytes);
    ensure!(port > 1023);
    #[cfg(target_os = "macos")]
    let cli = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
    #[cfg(not(target_os = "macos"))]
    let cli = "/usr/bin/tailscale";
    supervise(Command::new(cli), port, input)
}

fn supervise(mut cmd: Command, port: u16, mut input: impl Read + Send + 'static) -> Result<()> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new().spawn(move || {
        let _ = input.read(&mut [0]);
        let _ = tx.send(());
    })?;
    let mut child = cmd
        .env("TAILSCALE_BE_CLI", "1")
        .args([
            "serve",
            &format!("--https={port}"),
            &format!("http://127.0.0.1:{port}"),
        ])
        .stdin(Stdio::null())
        .spawn()?;
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
            Err(std::sync::mpsc::RecvTimeoutError::Timeout)
                if matches!(child.try_wait(), Ok(None)) =>
            {
                continue;
            }
            _ => break,
        }
    }
    let _ = child.kill();
    child.wait()?;
    Ok(())
}

struct Proxy(Child);
impl Drop for Proxy {
    fn drop(&mut self) {
        self.0.stdin.take();
        let _ = self.0.wait();
    }
}

async fn banner(reader: impl futures_lite::io::AsyncRead + Unpin, port: u16) -> Result<String> {
    use futures_lite::StreamExt;
    use futures_lite::io::{AsyncBufReadExt, AsyncReadExt, BufReader};
    let mut lines = BufReader::new(reader.take(4096)).lines();
    let mut next = async || -> Result<String> {
        loop {
            let line = lines.next().await.context("Missing Serve output")??;
            if !line.trim().is_empty() {
                return Ok(line.trim().to_owned());
            }
        }
    };
    ensure!(next().await? == "Available within your tailnet:");
    let url = next().await?;
    let authority = url
        .strip_prefix("https://")
        .and_then(|s| s.strip_suffix('/'))
        .context("Expected HTTPS")?;
    let name = authority
        .strip_suffix(&format!(":{port}"))
        .context("Unexpected port")?;
    ensure!(
        name.len() <= 253
            && name.ends_with(".ts.net")
            && name.split('.').all(|s| {
                (1..=63).contains(&s.len())
                    && !s.starts_with('-')
                    && !s.ends_with('-')
                    && s.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
            })
    );
    ensure!(next().await?.trim_end_matches('/') == format!("|-- proxy http://127.0.0.1:{port}"));
    ensure!(next().await? == "Press Ctrl+C to exit.");
    Ok(authority.into())
}

pub(super) async fn run(port: u16, state: super::Shared) -> Result<()> {
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("--rmux-serve-helper");
    connect(cmd, port, state).await
}

async fn connect(mut cmd: Command, port: u16, state: super::Shared) -> Result<()> {
    use futures_lite::io::AsyncReadExt;
    let mut proxy = Proxy(
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?,
    );
    proxy
        .0
        .stdin
        .as_mut()
        .unwrap()
        .write_all(&port.to_be_bytes())?;
    let mut out = async_io::Async::new(proxy.0.stdout.take().unwrap())?;
    let authority = tokio::time::timeout(Duration::from_secs(15), banner(&mut out, port)).await??;
    {
        let mut s = state.lock().unwrap();
        s.tail.as_mut().context("Sharing stopped")?.authority = authority;
        s.invite(super::device_time())?;
    }
    // EOF or any unexpected change in the CLI announcement ends access.
    let mut buf = [0; 256];
    while let Ok(n) = out.read(&mut buf).await {
        if n == 0 || !buf[..n].iter().all(u8::is_ascii_whitespace) {
            break;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        sync::{Arc, Mutex},
        time::Instant,
    };
    const GOOD: &str = "Available within your tailnet:\n\nhttps://demo.tailnet.ts.net:4593/\n|-- proxy http://127.0.0.1:4593\n\nPress Ctrl+C to exit.\n";
    #[test]
    fn agent_remote_serve_rejects_unexpected_endpoints() {
        let parse = |s: &str| futures_lite::future::block_on(banner(s.as_bytes(), 4593));
        assert_eq!(parse(GOOD).unwrap(), "demo.tailnet.ts.net:4593");
        for (from, to) in [
            ("within your tailnet", "on the internet"),
            ("https:", "http:"),
            ("demo.", "evil@demo."),
            ("ts.net", "ts.net.invalid"),
            ("4593/", "4594/"),
            ("127.0.0.1", "localhost"),
            ("Press Ctrl+C to exit.", "running in the background."),
        ] {
            assert!(parse(&GOOD.replace(from, to)).is_err());
        }
    }
    #[test]
    fn agent_remote_serve_parent_pipe_controls_lifetime() {
        let (parent, input) = std::os::unix::net::UnixStream::pair().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new("/bin/sh");
        cmd.current_dir(dir.path()).args([
            "-c",
            r#"echo "$@" > args; exec /bin/sleep 5"#,
            "test-cli",
        ]);
        let started = Instant::now();
        let handle = std::thread::spawn(move || supervise(cmd, 4593, input));
        let file = dir.path().join("args");
        while !file.exists() && started.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(10));
        }
        drop(parent);
        handle.join().unwrap().unwrap();
        assert!(started.elapsed() < Duration::from_secs(4));
        assert_eq!(
            std::fs::read_to_string(file).unwrap().trim(),
            "serve --https=4593 http://127.0.0.1:4593"
        );
    }
    #[test]
    fn agent_remote_serve_fixture_issues_and_consumes_one_ticket() {
        let state = Arc::new(Mutex::new(
            super::super::State::fresh(super::super::device_time()).unwrap(),
        ));
        state.lock().unwrap().tail = Some(Default::default());
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", r#"printf '%s' "$1"; cat >/dev/null"#, "helper", GOOD]);
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let proxy = tokio::spawn(connect(cmd, 4593, state.clone()));
                let secret = tokio::time::timeout(Duration::from_secs(3), async {
                    loop {
                        if let Some((key, _)) = &state.lock().unwrap().tail.as_ref().unwrap().ticket
                        {
                            break key.clone();
                        }
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .unwrap();
                let send = |path: &str, key: &str, origin: &str| {
                    let mut req = super::super::tests::post(path, key);
                    req.headers_mut()
                        .insert("host", "demo.tailnet.ts.net:4593".parse().unwrap());
                    req.headers_mut().insert("origin", origin.parse().unwrap());
                    super::super::route(req, 4593, &state).status().as_u16()
                };
                let origin = "https://demo.tailnet.ts.net:4593";
                assert_eq!(send("/pair", "", origin), 403);
                assert_eq!(send("/claim", "fake", origin), 403);
                assert_eq!(
                    send("/claim", &secret, "http://demo.tailnet.ts.net:4593"),
                    403
                );
                assert_eq!(send("/claim", &secret, origin), 200);
                assert_eq!(send("/claim", &secret, origin), 403);
                assert_eq!(send("/status", &secret, origin), 401);
                let key = {
                    let guard = state.lock().unwrap();
                    assert!(guard.devices.is_empty());
                    guard.pending.as_ref().unwrap().key.clone()
                };
                assert_eq!(send("/status", &key, origin), 200);
                assert_eq!(send("/disconnect", &key, origin), 204);
                assert_eq!(send("/status", &key, origin), 401);
                proxy.abort();
                assert!(proxy.await.unwrap_err().is_cancelled());
            });
    }
}
