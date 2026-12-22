"""Private OpenSSH forwards for the macOS device browser test. EOF stops all jobs."""
from contextlib import ExitStack
import http.client
import os
from pathlib import Path
import pwd
import socket
import subprocess
import sys
import tempfile
import time


def free_port():
    with socket.socket() as reservation:
        reservation.bind(("127.0.0.1", 0))
        return reservation.getsockname()[1]


def stop(process):
    if process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=3)


def start(stack, args, port):
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL)
    stack.callback(stop, process)
    until = time.monotonic() + 5
    while process.poll() is None and time.monotonic() < until:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=.2):
                return process
        except OSError:
            time.sleep(.05)
    raise RuntimeError("OpenSSH fixture did not start")


def page(port, authority):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
    try:
        conn.request("GET", "/", headers={"Host": f"127.0.0.1:{authority}"})
        response = conn.getresponse()
        return response.status, response.read()
    finally:
        conn.close()


def main(targets):
    if sys.platform != "darwin" or len(set(targets)) != 2 or len(targets) != 2:
        raise ValueError("Expected two macOS fixture ports")
    if any(not 1024 <= port <= 65535 for port in targets):
        raise ValueError("Invalid fixture port")
    with tempfile.TemporaryDirectory(prefix="rmux-forward-") as directory, ExitStack() as stack:
        root = Path(directory)
        for key in ("host", "client"):
            subprocess.run(["/usr/bin/ssh-keygen", "-q", "-t", "ed25519", "-N", "",
                            "-f", str(root / key)], check=True, timeout=5)
        port = free_port()
        user = pwd.getpwuid(os.getuid()).pw_name
        config = root / "sshd_config"
        destinations = " ".join(f"127.0.0.1:{target}" for target in targets)
        config.write_text(f"""ListenAddress 127.0.0.1
Port {port}
HostKey {root}/host
PidFile {root}/sshd.pid
AuthorizedKeysFile {root}/client.pub
AllowUsers {user}
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
UsePAM no
MaxSessions 0
AllowStreamLocalForwarding no
AllowTcpForwarding local
PermitOpen {destinations}
LogLevel ERROR
""")
        known = root / "known_hosts"
        known.write_text(f"[127.0.0.1]:{port} " + (root / "host.pub").read_text())
        start(stack, ["/usr/sbin/sshd", "-D", "-e", "-f", str(config)], port)

        def forward(local, target):
            args = ["/usr/bin/ssh", "-F", "/dev/null", "-N", "-p", str(port),
                    "-i", str(root / "client"), "-o", "BatchMode=yes", "-o", "IdentitiesOnly=yes",
                    "-o", "IdentityAgent=none", "-o", "StrictHostKeyChecking=yes",
                    "-o", f"UserKnownHostsFile={known}", "-o", "GlobalKnownHostsFile=/dev/null",
                    "-o", "ExitOnForwardFailure=yes", "-L", f"127.0.0.1:{local}:127.0.0.1:{target}",
                    f"{user}@127.0.0.1"]
            client = start(stack, args, local)
            status, html = page(local, target)
            if status != 200 or b"Request access" not in html or page(local, local)[0] != 403:
                raise RuntimeError("Forwarded page or strict Host check failed")
            return client

        first = free_port()
        client = forward(first, targets[0])
        second = free_port()
        forward(second, targets[1])
        print(first, second, flush=True)
        for action in sys.stdin:
            if action == "stop\n":
                stop(client)
                print("stopped", flush=True)
            elif action == "restart\n" and client.poll() is not None:
                client = forward(first, targets[0])
                print("ready", flush=True)
            else:
                raise ValueError("Unexpected fixture command")


if __name__ == "__main__":
    main([int(port) for port in sys.argv[1:]])
