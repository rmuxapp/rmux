#!/usr/bin/env python3
"""Unix PTY fixture. No installed Codex, user settings, credentials or network needed."""
import errno
import json
import os
from pathlib import Path
import pty
import select
import signal
import subprocess
import sys
import tempfile
import time

client = Path(__file__).resolve().parents[1] / "target/debug/rmuxctl"
with tempfile.TemporaryDirectory(prefix="rmux-codex-") as directory:
    root = Path(directory)
    env = dict(os.environ, PATH=str(root) + os.pathsep + os.environ["PATH"],
               TERM_PROGRAM="rmux", CODEX_HOME=directory, RMUX_CODEX_INTEGRATION="1")
    env.pop("RMUX_CODEX_EVENTS", None)
    env.pop("RMUX_CODEX_NO_DAEMON", None)
    hooks = subprocess.check_output([client, "codex-hooks"], env=env)
    assert not list(root.iterdir()), "generation wrote files"
    config = root / "hooks.json"
    original = {"description": "fixture", "hooks": {
        "Stop": [{"hooks": [{"type": "command", "command": "echo unrelated"}]}],
        "SubagentStop": [{"hooks": [{"type": "command", "command": "echo private"}]}],
    }}
    before = json.dumps(original).encode()
    config.write_bytes(before)

    def preview(flag, data=None, code=0):
        result = subprocess.run([client, "codex-hooks", flag, config if data is None else "-"],
                                input=data, env=env, capture_output=True, timeout=5)
        assert result.returncode == code, result
        assert config.read_bytes() == before
        if code == 2:
            assert not result.stdout
            return result.stderr
        return json.loads(result.stdout)

    check = preview("--check", code=1)
    assert len(check["missing"]) == 8 and "private" not in json.dumps(check)
    merged = preview("--merge")
    merged_bytes = json.dumps(merged).encode()
    assert len(merged["hooks"]["Stop"]) == 2
    assert preview("--merge", merged_bytes) == merged
    assert len(preview("--check", merged_bytes)["present"]) == 8
    assert preview("--remove", merged_bytes) == original
    modified = json.loads(merged_bytes)
    modified["hooks"]["Stop"][-1]["hooks"][0]["timeout"] = 1
    modified_bytes = json.dumps(modified).encode()
    assert preview("--check", modified_bytes, code=1)["conflicts"] == ["Stop"]
    assert b"private" not in preview("--merge", modified_bytes, code=2)
    assert preview("--remove", modified_bytes)["hooks"]["Stop"] == modified["hooks"]["Stop"]
    assert b"private" not in preview("--merge", b'{"private":1,"private":2}', code=2)
    (root / "hooks.json").write_bytes(hooks)
    fake = root / "codex"
    fake.write_text(f"#!{sys.executable}\n" + r'''
import json, os, subprocess, sys
from pathlib import Path
if "RMUX_CODEX_EVENTS" not in os.environ:
    print(json.dumps(sys.argv[1:]))
    sys.exit(7)
if os.environ.get("RMUX_CODEX_NO_DAEMON") == "1":
    assert sys.argv[1:] == ["--no-daemon", "resume", "example session"]
    sys.exit(0)
assert sys.argv[1:] == ["resume", "example session"]
root = Path(os.environ["CODEX_HOME"])
assert Path(os.environ["RMUX_CODEX_EVENTS"]).stat().st_mode & 0o077 == 0
(root / "channel").write_text(os.environ["RMUX_CODEX_EVENTS"])
hooks = json.loads((root / "hooks.json").read_bytes())["hooks"]
for event, turn in (
    ("SessionStart", None), ("UserPromptSubmit", "private-1"), ("PreToolUse", "private-1"),
    ("PermissionRequest", "private-1"), ("PostToolUse", "private-1"), ("Stop", "private-1"),
    ("UserPromptSubmit", "private-2"), ("Stop", "private-1"), ("PermissionRequest", "private-1"),
    ("Interrupt", "private-2"), ("PostToolUse", "private-2"), ("Stop", "private-2"),
    ("SessionEnd", None),
):
    handler = hooks[event][0]["hooks"][0]
    response = "private data " * 100000 if event == "PostToolUse" else ""
    body = json.dumps(dict(tool_response=response, hook_event_name=event, session_id="private-id", turn_id=turn,
                           prompt="private prompt", tool_input={"command":"private tool"}))
    result = subprocess.run(handler["command"], shell=True, input=body, text=True,
                            capture_output=True, timeout=handler["timeout"], check=True)
    assert not result.stdout and not result.stderr, result
sys.exit(9)
''')
    fake.chmod(0o700)
    pid, fd = pty.fork()
    if pid == 0:
        os.execve(client, [str(client), "codex", "resume", "example session"], env)
    output = bytearray()
    deadline = time.monotonic() + 12
    try:
        while time.monotonic() < deadline:
            if not select.select([fd], [], [], .1)[0]:
                continue
            try:
                chunk = os.read(fd, 65536)
            except OSError as error:
                if error.errno == errno.EIO:
                    break
                raise
            if not chunk:
                break
            output.extend(chunk)
        else:
            os.killpg(pid, signal.SIGKILL)
            raise AssertionError("Codex supervisor timed out")
    finally:
        os.close(fd)
        _, status = os.waitpid(pid, 0)
    assert os.waitstatus_to_exitcode(status) == 9, output
    assert b"private" not in output and b"Claude" not in output, output
    assert b"app=Codex:kind=permission" in output, output
    assert output.count(b"777;notify;Codex;Response ready") == 1, output
    assert output.count(b"777;notify;Codex;Approval needed") == 1, output
    states = [part.split(b":", 1)[0] for part in output.split(b"7501;state=")[1:]]
    assert states[:9] == [b"idle", b"working", b"working", b"blocked", b"working",
                          b"done", b"working", b"idle", b"clear"], states
    assert not Path((root / "channel").read_text()).exists()
    assert (root / "hooks.json").read_bytes() == hooks
    env["RMUX_CODEX_NO_DAEMON"] = "1"
    for flags in ([], ["--no-daemon"]):
        master, slave = pty.openpty()
        try:
            probe = subprocess.run([client, "codex", *flags, "resume", "example session"],
                                   env=env, stdin=slave, stdout=slave, stderr=subprocess.PIPE, timeout=5)
            assert probe.returncode == 0, probe.stderr
        finally:
            os.close(slave)
            os.close(master)
    passthrough = subprocess.run([client, "codex", "exec", "--json", "two words"],
                                 capture_output=True, env=env, timeout=5)
    assert passthrough.returncode == 7 and json.loads(passthrough.stdout) == ["exec", "--json", "two words"]
    dormant = subprocess.run([client, "codex-hook"], input=b'{"hook_event_name":"Stop"}',
                             capture_output=True, env=env, timeout=5, check=True)
    assert not dormant.stdout and not dormant.stderr
print("Codex hook generation, PTY status, unchanged arguments, passive approval and cleanup passed")
