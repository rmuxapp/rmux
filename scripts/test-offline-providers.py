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


WAIT = "team_wait"
RETRY = "team_wait_again"
AFTER_ESCAPE = "Continue after cancellation."
READ = '"$RMUX_CLI" channel read'
REPLY = 'printf verified | "$RMUX_CLI" channel reply 1'


def events(path, model, command=None):
    usage = dict(input_tokens=120, output_tokens=8)
    if path == "/responses":
        item = dict(id="msg_1", type="message", role="assistant", status="completed",
                    content=[dict(type="output_text", text=ANSWER, annotations=[])])
        if command:
            wait_args = {"after": 2, "reply_to": 2, "from": 1, "seconds": 60}
            kind, args = {
                READ: ("read", {}),
                REPLY: ("reply", {"text": "verified", "reply_to": 1}),
                WAIT: ("wait", wait_args),
                RETRY: ("wait", wait_args),
            }[command]
            suffix = "retry" if command == RETRY else kind
            item = dict(id="fc_" + suffix, type="function_call", status="completed",
                        namespace="mcp__rmux_team", name="team_" + kind, call_id="call_" + suffix,
                        arguments=json.dumps(args))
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
        if command:
            block = dict(type="tool_use", id="tool_" + ("read" if command == READ else "reply"),
                         name="Bash", input={})
            delta = dict(type="input_json_delta", partial_json=json.dumps(dict(command=command)))
        else:
            block = dict(type="text", text="")
            delta = dict(type="text_delta", text=ANSWER)
        yield dict(type="content_block_start", index=0, content_block=block)
        yield dict(type="content_block_delta", index=0, delta=delta)
        yield dict(type="content_block_stop", index=0)
        yield dict(type="message_delta", delta=dict(stop_reason="tool_use" if command else "end_turn", stop_sequence=None),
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
        command = None
        if self.server.team and self.server.literal.is_set():
            results = [item.get("content") for message in request.get("messages", [])
                       if isinstance(message.get("content"), list)
                       for item in message["content"] if item.get("type") == "tool_result"]
            if path == "/responses":
                results = [item.get("output") for item in request.get("input", [])
                           if item.get("type") == "function_call_output"]
                assert any(t.get("name") == "mcp__rmux_team" for t in request.get("tools", []))
            if self.server.step == 3 and messages and messages[-1] == ("user", AFTER_ESCAPE):
                command = RETRY
                self.server.step = 4
            elif not results and not self.server.step:
                command = READ
                self.server.step = 1
            elif results:
                result = str(results[-1])
                if (self.server.step == 1 and "Verify the offline check." in result
                        and '"waiting_task":1' in result):
                    command = REPLY
                    self.server.step = 2
                elif (self.server.step == 2 and '"sequence":2' in result
                      and '"reply_to":1' in result):
                    self.server.step = 3
                    if path == "/responses":
                        command = WAIT
                elif (self.server.step == 4 and '"matched_sequence":3' in result
                      and '"matched_task":1' in result and '"outcome":"message"' in result
                      and "Confirmed after interruption." in result):
                    self.server.step = 5
        for event in events(path, model, command):
            self.wfile.write(f"event: {event['type']}\ndata: {json.dumps(event)}\n\n".encode())


def run(provider, root, server, env, profile, args, session=None, *, reject=False):
    repo = root / "sample"
    with (socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as usage,
          socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM) as resume):
        usage.bind(env["RMUX_AGENT_USAGE_CHANNEL"])
        resume.bind(env["RMUX_AGENT_RESUME_CHANNEL"])
        launcher = "team-codex" if server.team and provider == "codex" else provider
        pid, fd = pty.fork()
        if pid == 0:
            try:
                os.chdir(repo)
                fcntl.ioctl(1, termios.TIOCSWINSZ, struct.pack("HHHH", 36, 116, 0, 0))
                os.execve("/usr/bin/sandbox-exec",
                          ["sandbox-exec", "-p", profile, str(CLIENT), launcher, *args], env)
            finally:
                os._exit(127)
        server.prompt = server.team_prompt if server.team else PROMPTS[provider]
        server.rejected = threading.Event()
        server.literal = threading.Event()
        server.continued = threading.Event()
        thread = threading.Thread(target=server.serve_forever, args=(0.05,))
        thread.start()
        out = b""
        reviewed = metered = restored = False
        captured = None
        states = []
        accepted = 0
        control = Path(os.environ["RMUX_TEST_WAIT_DIR"]) if server.team and provider == "codex" else None
        interrupted_sid = None
        resumed_at = 0
        prompt_start = 0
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
                    # Only these generated tool calls, in a disposable PTY.
                    # Choose the one-call approval, never session or persistent trust.
                    if (server.team and provider == "codex" and server.step in (1, 2, 3, 4)
                            and accepted + 1 == server.step and states[-1:] == [b"blocked"]):
                        expected = [b"team_read", b"team_reply", b"team_wait", b"team_wait"][server.step - 1]
                        prompt = plain[prompt_start:][-1500:]
                        if (b'Allow the rmux_team MCP server to run tool "' + expected + b'"?' in prompt
                                and b"1. Allow " in prompt
                                and b"Run the tool and continue" in prompt):
                            accepted += 1
                            time.sleep(0.15)
                            os.write(fd, b"\r")
                if control and captured and not interrupted_sid and (control / "waiting").exists():
                    interrupted_sid = captured
                    os.write(fd, b"\x1b")
                if (interrupted_sid and not resumed_at and states[-1:] == [b"idle"]
                        and (control / "cancelled").exists()):
                    resumed_at = len(states)
                    prompt_start = len(plain)
                    os.write(fd, b"\x1b[200~" + AFTER_ESCAPE.encode() + b"\x1b[201~")
                    time.sleep(0.3)
                    os.write(fd, b"\r")
                if usage in ready:
                    packet = json.loads(usage.recv(8192))
                    metered |= packet[:3] == [int(provider == "claude"), 120, 8]
                if resume in ready:
                    app, sid, cwd, path = json.loads(resume.recv(8192))
                    assert app == provider and Path(cwd) == repo and str(uuid.UUID(sid)) == sid
                    transcript = Path(path).resolve()
                    assert transcript.is_relative_to(root / ("." + provider)) and sid in transcript.name
                    if interrupted_sid:
                        assert interrupted_sid == sid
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
                    if control and (server.step != 5 or not resumed_at or accepted != 4):
                        continue
                    turn = states[resumed_at - 1:] if resumed_at else states
                    if metered and re.search(rb"idle working (?:working |blocked )*done", b" ".join(turn)):
                        return captured
            if control:
                print("Wait check", server.step, accepted, bool(interrupted_sid), resumed_at, flush=True)
            raise RuntimeError(f"{provider} reject={reject} resume={bool(session)} states={states} "
                               f"literal={server.literal.is_set()} continued={server.continued.is_set()} "
                               f"metered={metered} captured={bool(captured)} restored={restored}")
        finally:
            # Release the master before waiting for macOS to tear down the PTY.
            os.close(fd)
            if os.waitpid(pid, os.WNOHANG)[0] == 0:
                try:
                    os.killpg(pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                os.waitpid(pid, 0)
            server.shutdown()
            thread.join()
            for name in ("RMUX_AGENT_USAGE_CHANNEL", "RMUX_AGENT_RESUME_CHANNEL"):
                Path(env[name]).unlink()


def check(provider, team):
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
        server.team = team
        if team:
            channel = Path(os.environ["RMUX_TEAM_SOCKET"])
            assert channel.parent.parent == Path("/tmp") and channel.name == "team"
            assert channel.parent.name.startswith("rmux-team-") and channel.is_socket()
            env.update(RMUX_CLI=str(CLIENT), RMUX_TEAM_SOCKET=str(channel),
                       RMUX_TEAM_GRANT=os.environ["RMUX_TEAM_GRANT"])
            if provider == "codex":
                # Check shell policy separately. The interactive test below
                # uses the launch-scoped MCP tools under the offline PTY profile.
                restricted = subprocess.run(
                    [program, "sandbox", "--", CLIENT, "channel", "read"],
                    cwd=repo, env=env, stdin=subprocess.DEVNULL, capture_output=True, timeout=8)
                if restricted.returncode:
                    assert b"Team socket access denied. Nothing sent." in restricted.stderr
                    print("codex sandbox default denied, verified no delivery", flush=True)
                else:
                    print("codex sandbox default allowed", flush=True)
            server.step = 0
            profile += (f'(allow network-outbound (remote unix-socket '
                        f'(literal {json.dumps(str(channel.resolve()))})))')
            if provider == "claude":
                args = ["--strict-mcp-config", "--tools", "Bash", "--allowedTools",
                        f"Bash({READ})", f"Bash({REPLY})", "--model", "sonnet"]
            server.team_prompt = "Check the team channel.\n\n" + os.environ["RMUX_TEST_TEAM_PROMPT"]
            run(provider, root, server, env, profile, [*args, "--", server.team_prompt])
            assert server.step == (5 if provider == "codex" else 3), (provider, server.step)
            print(provider, "channel read and directed reply passed", flush=True)
            return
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
    team = sys.argv[1:2] == ["--team"]
    providers = sys.argv[2:] if team else sys.argv[1:]
    for name in providers or ["claude", "codex"]:
        if name not in ("codex", "claude"):
            sys.exit("Choose claude or codex")
        check(name, team)
