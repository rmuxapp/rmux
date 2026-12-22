#!/usr/bin/env python3
"""Opt-in macOS PTY check with installed CLIs, disposable profiles and local SSE."""
import fcntl
import http.server
import json
import os
from pathlib import Path
import pty
import re
import select
import shutil
import signal
import socket
import struct
import subprocess
import sys
import tempfile
import termios
import threading
import time
import uuid

CLIENT = Path(__file__).resolve().parents[1] / "target/debug/rmuxctl"
ANSWER = "Local fixture completed."
REJECT = "Reject this test request."
PROMPTS = {"claude": "resume", "codex": "review"}


def conversation(request):
    for message in request.get("messages", request.get("input", [])):
        if not isinstance(message, dict) or message.get("role") not in ("user", "assistant"):
            continue
        content = message.get("content", [])
        if isinstance(content, str):
            yield message["role"], content
        else:
            for block in content:
                if isinstance(block, dict) and "text" in block:
                    yield message["role"], block["text"]


def events(path, model):
    usage = dict(input_tokens=120, output_tokens=8)
    if path == "/responses":
        item = dict(id="msg_1", type="message", role="assistant", status="completed",
                    content=[dict(type="output_text", text=ANSWER, annotations=[])])
        response = dict(id="resp_1", object="response", created_at=int(time.time()),
                        model=model, output=[item], status="completed",
                        usage=dict(usage, total_tokens=128))
        yield dict(type="response.created", response=dict(response, status="in_progress", output=[]))
        yield dict(type="response.output_item.done", output_index=0, item=item)
        yield dict(type="response.completed", response=response)
    else:
        message = dict(id="msg_test", type="message", role="assistant", model=model,
                       content=[], stop_reason=None, stop_sequence=None,
                       usage=dict(usage, output_tokens=1, cache_read_input_tokens=0,
                                  cache_creation_input_tokens=0))
        yield dict(type="message_start", message=message)
        yield dict(type="content_block_start", index=0, content_block=dict(type="text", text=""))
        yield dict(type="content_block_delta", index=0, delta=dict(type="text_delta", text=ANSWER))
        yield dict(type="content_block_stop", index=0)
        yield dict(type="message_delta", delta=dict(stop_reason="end_turn", stop_sequence=None),
                   usage=dict(output_tokens=8))
        yield dict(type="message_stop")


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        self.connection.settimeout(3)
        path = self.path.split("?")[0]
        length = int(self.headers.get("Content-Length", 0))
        if path not in ("/v1/messages", "/responses") or not 0 < length < 2**20:
            self.send_error(404)
            return
        request = json.loads(self.rfile.read(length))
        messages = list(conversation(request))
        if messages and messages[-1] == ("user", self.server.prompt):
            self.server.literal.set()
        if messages and messages[-1] == ("user", "Continue."):
            if ("assistant", ANSWER) in messages[:-1]:
                self.server.continued.set()
        if messages and messages[-1] == ("user", REJECT):
            self.server.rejected.set()
            self.send_response(400)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(b'{"type":"error","error":{"message":"Sample failure",'
                             b'"type":"invalid_request_error"}}')
            return
        model = request["model"]
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()
        for event in events(path, model):
            self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())


def run(provider, root, server, env, profile, args, session=None, *, reject=False):
    repo = root / "sample"
    with (socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as usage,
          socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as resume):
        usage.bind(env["RMUX_AGENT_USAGE_CHANNEL"])
        resume.bind(env["RMUX_AGENT_RESUME_CHANNEL"])
        pid, fd = pty.fork()
        if pid == 0:
            try:
                os.chdir(repo)
                fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 116, 0, 0))
                os.execve("/usr/bin/sandbox-exec",
                          ["sandbox-exec", "-p", profile, str(CLIENT), provider, *args], env)
            finally:
                os._exit(127)
        server.prompt = PROMPTS[provider]
        server.rejected = threading.Event()
        server.literal = threading.Event()
        server.continued = threading.Event()
        thread = threading.Thread(target=server.serve_forever, args=(0.05,))
        thread.start()
        out = b""
        reviewed = metered = restored = False
        captured = None
        states = []
        deadline = time.monotonic() + 15
        try:
            while time.monotonic() < deadline:
                ready = select.select([usage, resume, fd], [], [], 0.1)[0]
                if fd in ready:
                    chunk = os.read(fd, 65536)
                    if not chunk:
                        break
                    out += chunk
                    if b"\x1b[6n" in chunk:
                        os.write(fd, b"\x1b[1;1R")
                    if len(out) > 2**20:
                        raise RuntimeError("Unexpected CLI output volume")
                    plain = re.sub(rb"\x1b\[[0-?]*[ -/]*[@-~]", b"", out)
                    restored = b"Localfixturecompleted." in b"".join(plain.split())
                    # Only the nine generated commands in this fresh CODEX_HOME.
                    if (provider == "codex" and not reviewed and session is None
                            and b"id=startup/hooks" in out
                            and b"9 hooks are new or changed" in plain
                            and b"2. Trust all and continue" in plain):
                        reviewed = True
                        os.write(fd, b"\x1b[B")
                        time.sleep(0.1)
                        os.write(fd, b"\r")
                    states = re.findall(rb"7501;state=([a-z]+):id=rmux-" + provider.encode(), out)
                if usage in ready:
                    packet = json.loads(usage.recv(8192))
                    metered |= packet[:3] == [int(provider == "claude"), 120, 8]
                if resume in ready:
                    app, sid, cwd, path = json.loads(resume.recv(8192))
                    assert app == provider and Path(cwd) == repo and str(uuid.UUID(sid)) == sid
                    transcript = Path(path).resolve()
                    assert transcript.is_relative_to(root / ("." + provider)) and sid in transcript.name
                    captured = sid
                if reject:
                    # Codex emits only a native error. Its launch hooks may lag.
                    failed = (b"\x1b]7501;state=error:app=codex\x1b\\" in out
                              if provider == "codex" else b"error" in states)
                    if (server.rejected.is_set() and captured == session and failed
                            and b"working" in states):
                        assert b"done" not in states
                        return captured
                    continue
                if captured and restored and transcript.is_file() and b"idle" in states:
                    if not session and not server.literal.is_set():
                        continue
                    if session and (captured != session or not server.continued.is_set()):
                        continue
                    if metered and b"idle working done" in b" ".join(states):
                        return captured
            raise RuntimeError(f"{provider} reject={reject} resume={bool(session)} states={states} "
                               f"literal={server.literal.is_set()} continued={server.continued.is_set()} "
                               f"metered={metered} captured={bool(captured)} restored={restored}")
        finally:
            if os.waitpid(pid, os.WNOHANG)[0] == 0:
                try:
                    os.killpg(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                os.waitpid(pid, 0)
            os.close(fd)
            server.shutdown()
            thread.join()
            for name in ("RMUX_AGENT_USAGE_CHANNEL", "RMUX_AGENT_RESUME_CHANNEL"):
                Path(env[name]).unlink()


def check(provider):
    program = Path(shutil.which(provider) or "").resolve()
    if not program.is_file():
        raise SystemExit(f"Missing installed {provider} CLI")
    with (tempfile.TemporaryDirectory(dir="/tmp", prefix="rmux-usage-") as directory,
          http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler) as server):
        root = Path(directory).resolve()
        repo = root / "sample"
        config = root / ("." + provider)
        recovery = root / "rmux-resume-test"
        for folder in (repo, config, recovery, root / "tmp"):
            folder.mkdir(mode=0o700)
        port = server.server_port
        url = f"http://127.0.0.1:{port}"
        env = dict(HOME=str(root), TMPDIR=str(root / "tmp"), TERM="xterm-256color",
                   TERM_PROGRAM="rmux", SHELL="/bin/sh", PATH=f"{program.parent}:/usr/bin:/bin",
                   LANG="en_US.UTF-8", RMUX_AGENT_USAGE_CHANNEL=directory + "/u",
                   RMUX_AGENT_RESUME_CHANNEL=str(recovery / "r"))
        profile = f"""(version 1)(allow default)(deny network*)
            (allow network-outbound (remote ip "localhost:{port}")
                (remote unix-socket (subpath "{root}")))
            (deny mach-lookup (global-name "com.apple.securityd"))
            (deny file-read-data file-write* (subpath {json.dumps(str(Path.home()))}))
            (allow file-read-data (literal {json.dumps(str(program))})
                (literal {json.dumps(str(CLIENT))}))"""
        if provider == "claude":
            env.update(CLAUDE_CONFIG_DIR=str(config), ANTHROPIC_BASE_URL=url,
                       ANTHROPIC_AUTH_TOKEN="offline-test", DISABLE_AUTOUPDATER="1",
                       CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC="1")
            (config / ".claude.json").write_text(json.dumps(dict(
                hasCompletedOnboarding=True, theme="dark",
                projects={str(repo): dict(hasTrustDialogAccepted=True)})))
            args = ["--strict-mcp-config", "--tools", "", "--model", "sonnet"]
            flag = "--resume"
        else:
            env["CODEX_HOME"] = str(config)
            hooks = subprocess.check_output([CLIENT, "codex-hooks", "--usage"], env=env, timeout=5)
            (config / "hooks.json").write_bytes(hooks)
            (config / "config.toml").write_text(f'''model_provider="fixture"
model="gpt-5.4"
check_for_update_on_startup=false
[model_providers.fixture]
name="fixture"
base_url="{url}"
wire_api="responses"
request_max_retries=0
stream_max_retries=0
[projects."{repo}"]
trust_level="trusted"
''')
            args = ["--no-daemon", "--no-alt-screen", "--sandbox", "read-only"]
            flag = "resume"
        context = provider, root, server, env, profile
        sid = run(*context, [*args, "--", PROMPTS[provider]])
        print(provider, "literal prompt, lifecycle, usage and session capture passed", flush=True)
        run(*context, [*args, flag, sid, "Continue."], sid)
        print(provider, "continued the same session with prior context", flush=True)
        run(*context, [*args, flag, sid, REJECT], sid, reject=True)
        print(provider, "reported a rejected request in the resumed session", flush=True)


if __name__ == "__main__":
    if sys.platform != "darwin" or not __debug__:
        sys.exit("Requires macOS sandbox-exec and Python assertions")
    for name in sys.argv[1:] or ["claude", "codex"]:
        if name not in ("codex", "claude"):
            sys.exit("Choose claude or codex")
        check(name)
