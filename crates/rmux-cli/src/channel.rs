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
    match args {
        [cmd] if cmd == "post" => {
            let mut text = String::new();
            input
                .take(rmux_protocol::TEAM_MESSAGE_BYTES as u64 + 1)
                .read_to_string(&mut text)
                .map_err(|_| "Expected UTF-8 text on stdin.")?;
            if !rmux_protocol::valid_team_message(&text) {
                return Err("Provide nonempty plain text up to 2048 bytes on stdin.".into());
            }
            Ok(json!({"post":text}))
        }
        [cmd] if cmd == "read" => Ok(json!({"read":0})),
        [cmd, cursor] if cmd == "read" => {
            let after = cursor
                .to_str()
                .and_then(|s| s.parse::<u64>().ok())
                .ok_or("Expected a numeric cursor.")?;
            Ok(json!({"read":after}))
        }
        _ => Err("Usage: rmuxctl channel read [CURSOR] | channel post < message.txt".into()),
    }
}

#[cfg(unix)]
fn exchange(
    socket: &std::path::Path,
    grant: &str,
    operation: serde_json::Value,
) -> std::io::Result<serde_json::Value> {
    use std::{
        io::{Error, ErrorKind, Read, Write},
        os::unix::{
            fs::{FileTypeExt, MetadataExt},
            net::UnixStream,
        },
        time::Duration,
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
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    let request = serde_json::json!({"grant":grant,"operation":operation});
    stream.write_all(&serde_json::to_vec(&request)?)?;
    stream.shutdown(std::net::Shutdown::Write)?;
    let mut response = vec![];
    stream.take(524289).read_to_end(&mut response)?;
    if response.len() > 524288 {
        return Err(Error::from(ErrorKind::InvalidData));
    }
    Ok(serde_json::from_slice(&response)?)
}

#[cfg(unix)]
pub fn run(args: &[OsString]) -> Result<i32, String> {
    let socket = std::env::var_os(rmux_protocol::TEAM_SOCKET)
        .ok_or("No local team channel for this process.")?;
    let grant = std::env::var(rmux_protocol::TEAM_GRANT).map_err(|_| "No team access.")?;
    let request = operation(args, std::io::stdin().lock())?;
    let response = exchange(std::path::Path::new(&socket), &grant, request).map_err(
        |_| "Channel unavailable or closed. Delivery is unknown. The request was not retried.",
    )?;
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
    fn agent_channel_only_accepts_bounded_literal_stdin() {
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
