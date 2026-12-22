//! Team-only transport. No fallback to the app automation socket.
use std::ffi::OsString;
#[cfg(not(unix))]
pub fn run(_: &[OsString]) -> Result<i32, String> {
    Err("Team channels require Unix.".into())
}

#[cfg(unix)]
fn operation(args: &[OsString], input: impl std::io::Read) -> Result<serde_json::Value, String> {
    use serde_json::json;
    use std::io::Read;
    let number = |v: &OsString| v.to_str().and_then(|s| s.parse::<u64>().ok());
    let post_id = |v: &OsString| {
        number(v)
            .filter(|n| *n > 0)
            .ok_or("Expected a positive post number.")
    };
    let message = || -> Result<String, String> {
        let mut text = String::new();
        input
            .take(rmux_protocol::TEAM_MESSAGE_BYTES as u64 + 1)
            .read_to_string(&mut text)
            .map_err(|_| "Expected UTF-8 text on stdin.")?;
        if !rmux_protocol::valid_team_message(&text) {
            return Err("Provide nonempty plain text up to 2048 bytes on stdin.".into());
        }
        Ok(text)
    };
    match args {
        [cmd] if cmd == "post" => Ok(json!({"post":message()?})),
        [cmd, post] if cmd == "reply" => {
            let sequence = post_id(post)?;
            Ok(json!({"reply":{"reply_to":sequence,"text":message()?}}))
        }
        [cmd] if cmd == "read" => Ok(json!({"read":0})),
        [cmd, cursor] if cmd == "read" => {
            let after = number(cursor).ok_or("Expected a numeric cursor.")?;
            Ok(json!({"read":after}))
        }
        [cmd, cursor, flags @ ..] if cmd == "wait" => {
            let after = number(cursor).ok_or("Expected a numeric cursor.")?;
            let mut seconds = None;
            let mut from = None;
            let mut reply_to = None;
            for pair in flags.chunks(2) {
                match pair {
                    [name, v] if name == "--reply-to" && reply_to.is_none() => {
                        let post = post_id(v)?;
                        if post > after {
                            return Err("The cursor must include the original post.".into());
                        }
                        reply_to = Some(post);
                    }
                    [name, v] if name == "--from" && from.is_none() => {
                        from = Some(
                            number(v)
                                .filter(|n| *n > 0)
                                .ok_or("Expected a positive task ID.")?,
                        );
                    }
                    [name, v] if name == "--timeout" && seconds.is_none() => {
                        seconds = Some(
                            number(v)
                                .filter(|n| (1..=rmux_protocol::TEAM_WAIT_SECONDS).contains(n))
                                .ok_or("Timeout must be 1 to 60 seconds.")?,
                        );
                    }
                    _ => {
                        return Err(
                            "Expected --from TASK, --reply-to POST or --timeout SECONDS once each."
                                .into(),
                        );
                    }
                }
            }
            let mut wait = json!({"after":after,"from":from,"seconds":seconds.unwrap_or(30)});
            if let Some(post) = reply_to {
                wait["reply_to"] = json!(post);
            }
            Ok(json!({"wait":wait}))
        }
        _ => Err(concat!(
            "Usage: rmuxctl channel read [CURSOR] | channel post < message.txt | ",
            "channel reply POST < message.txt | ",
            "channel wait CURSOR [--reply-to POST] [--from TASK] [--timeout SECONDS]"
        )
        .into()),
    }
}

#[cfg(unix)]
fn connect(
    socket: &std::path::Path,
    grant: &str,
) -> std::io::Result<std::os::unix::net::UnixStream> {
    use std::{
        io::{Error, ErrorKind},
        os::unix::{
            fs::{FileTypeExt, MetadataExt},
            net::UnixStream,
        },
    };
    let denied = || Error::from(ErrorKind::PermissionDenied);
    let parent = socket.parent().ok_or_else(denied)?;
    let meta = parent.symlink_metadata()?;
    let endpoint = socket.symlink_metadata()?;
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    if parent.parent() != Some(std::path::Path::new("/tmp"))
        || !parent.file_name().is_some_and(|x| {
            x.as_encoded_bytes()
                .starts_with(rmux_protocol::TEAM_PREFIX.as_bytes())
        })
        || socket.file_name() != Some(std::ffi::OsStr::new("team"))
        || !meta.is_dir()
        || meta.uid() != uid
        || meta.mode() & 0o077 != 0
        || !endpoint.file_type().is_socket()
        || endpoint.uid() != uid
        || grant.len() != 64
        || !grant.bytes().all(|x| x.is_ascii_hexdigit())
    {
        return Err(denied());
    }
    UnixStream::connect(socket)
}

#[cfg(unix)]
fn write_request(
    mut stream: std::os::unix::net::UnixStream,
    grant: &str,
    operation: serde_json::Value,
) -> std::io::Result<std::os::unix::net::UnixStream> {
    use std::{io::Write, time::Duration};
    let seconds = operation
        .pointer("/wait/seconds")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    stream.set_read_timeout(Some(Duration::from_secs(seconds + 2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let request = serde_json::json!({"grant":grant,"operation":operation});
    stream.write_all(&serde_json::to_vec(&request)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    Ok(stream)
}

#[cfg(unix)]
fn receive(stream: std::os::unix::net::UnixStream) -> Result<serde_json::Value, String> {
    use std::io::Read;
    let mut response = vec![];
    stream
        .take(524289)
        .read_to_end(&mut response)
        .map_err(|_| UNKNOWN)?;
    if response.len() > 524288 {
        return Err(UNKNOWN.into());
    }
    serde_json::from_slice(&response).map_err(|_| UNKNOWN.into())
}

#[cfg(unix)]
const UNKNOWN: &str =
    "Channel unavailable or closed. Delivery is unknown. The request was not retried.";

#[cfg(unix)]
fn send(request: serde_json::Value) -> Result<serde_json::Value, String> {
    receive(begin(request)?)
}

#[cfg(unix)]
fn begin(request: serde_json::Value) -> Result<std::os::unix::net::UnixStream, String> {
    let socket = std::env::var_os(rmux_protocol::TEAM_SOCKET)
        .ok_or("No local team channel for this process.")?;
    let grant = std::env::var(rmux_protocol::TEAM_GRANT).map_err(|_| "No team access.")?;

    let stream = connect(std::path::Path::new(&socket), &grant).map_err(|error| {
        if error.kind() == std::io::ErrorKind::PermissionDenied {
            "Team socket access denied. Nothing sent. Check provider permissions with the user."
        } else {
            "Team channel unavailable or closed. Nothing sent."
        }
    })?;
    write_request(stream, &grant, request).map_err(|_| UNKNOWN.into())
}

#[cfg(unix)]
#[path = "team_mcp.rs"]
pub mod mcp;

#[cfg(unix)]
pub fn run(args: &[OsString]) -> Result<i32, String> {
    let response = send(operation(args, std::io::stdin().lock())?)?;
    println!("{response}");
    Ok(if response.get("error").is_some() {
        1
    } else {
        0
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    #[test]
    fn agent_channel_wait_arguments() {
        let parse = |s: &str| {
            operation(
                &s.split_whitespace().map(OsString::from).collect::<Vec<_>>(),
                std::io::empty(),
            )
        };
        assert_eq!(
            parse("wait 0").unwrap(),
            serde_json::json!({"wait":{"after":0,"seconds":30,"from":null}})
        );
        assert_eq!(
            parse("wait 9 --timeout 60 --from 3").unwrap(),
            serde_json::json!({"wait":{"after":9,"seconds":60,"from":3}})
        );
        assert_eq!(
            parse("wait 9 --reply-to 7 --from 3").unwrap(),
            serde_json::json!({"wait":{"after":9,"seconds":30,"from":3,"reply_to":7}})
        );
        for invalid in [
            "wait 3 --reply-to 0",
            "wait 3 --reply-to 4",
            "wait 3 --reply-to 2 --reply-to 2",
            "wait",
            "wait -1",
            "wait 1 --timeout 61",
            "wait 0 --timeout 0",
            "wait 1 --from 0",
            "wait 2 --from 1 --from 3",
            "wait 1 --timeout",
            "wait 1 --other 1",
        ] {
            assert!(parse(invalid).is_err(), "{invalid}");
        }
    }
    #[test]
    fn agent_channel_only_accepts_bounded_literal_stdin() {
        let reply = |id: &str| operation(&["reply".into(), id.into()], b"ready".as_slice());
        assert_eq!(
            reply("7").unwrap(),
            serde_json::json!({"reply":{"reply_to":7,"text":"ready"}})
        );
        assert!(reply("0").is_err());
        assert!(reply("-1").is_err());
        let post = ["post".into()];
        assert_eq!(
            operation(&post, b"$(false)\n".as_slice()).unwrap()["post"],
            "$(false)\n"
        );
        for text in ["", "\x1b[31m", "spoof\u{202e}", "\0", &"x".repeat(2049)] {
            assert!(operation(&post, text.as_bytes()).is_err());
        }
        assert!(operation(&["post".into(), "extra".into()], std::io::empty()).is_err());
        assert!(operation(&["read".into(), "-1".into()], std::io::empty()).is_err());
        assert_eq!(
            operation(&["read".into(), "5".into()], std::io::empty()).unwrap()["read"],
            5
        );
    }
}
