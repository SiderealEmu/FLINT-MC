#!/usr/bin/env python3
"""What ends a Flint server around a live update, and what does not.

    python3 tools/upgrade_stop.py <flint> <cache folder> <new folder> <java port>

- A stop signal at many moments of an update: afterwards no process may be left, and
  `live-updates.log` says how the update ended.
- A reload signal while the server still starts must not end it: it updates once it runs.
- The new process is killed while it gets ready: the old one goes on and says why.
- In a terminal: Ctrl+C in the middle of an update stops the server; a terminal that is closed
  does not (its hang-up signal is a request to update).
- Nothing reads what the server writes any more: it still updates, answers and stops.

Linux only: it looks for the processes in /proc.
"""
import fcntl
import os
import pty
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time

flint, cache, folder, port = sys.argv[1], sys.argv[2], os.path.abspath(sys.argv[3]), int(sys.argv[4])
os.makedirs(folder)
exe = os.path.join(folder, "flint")
shutil.copy(flint, exe)
shutil.copytree(cache, os.path.join(folder, "cache"))
with open(os.path.join(folder, "flint.toml"), "w") as f:
    f.write(f'online_mode = false\nlevel_type = "flat"\n[java]\nbind = "127.0.0.1:{port}"\n[bedrock]\nenabled = false\n')
bad = 0


def check(ok, what):
    global bad
    bad += not ok
    print("PASS" if ok else "FAIL", what, flush=True)


def left():
    """The processes that run this folder's binary."""
    found = []
    for pid in filter(str.isdigit, os.listdir("/proc")):
        try:
            if os.readlink(f"/proc/{pid}/exe") == exe:
                found.append(int(pid))
        except OSError:
            pass
    return sorted(found)


def read(name):
    try:
        with open(os.path.join(folder, name)) as f:
            return f.read()
    except FileNotFoundError:
        return ""


def wait(what, until, seconds=60):
    end = time.time() + seconds
    while time.time() < end:
        if until():
            return True
        time.sleep(0.005)
    print("gave up waiting for", what)
    return False


def start(ready=True, out=None):
    for name in ("server.log", "live-updates.log"):
        if os.path.exists(os.path.join(folder, name)):
            os.remove(os.path.join(folder, name))
    with open(os.path.join(folder, "server.log"), "w") as log:
        p = subprocess.Popen([exe, "flint.toml"], cwd=folder, stdin=subprocess.DEVNULL, stdout=out or log, stderr=subprocess.STDOUT)
    if out:
        wait("the port", answers)
        time.sleep(0.2)
    elif ready:
        wait("the server", lambda: "Flint ready" in read("server.log"))
        time.sleep(0.2)
    return p


def answers():
    """Whether a player's server list gets an answer."""
    try:
        with socket.create_connection(("127.0.0.1", port), 5) as s:
            s.settimeout(5)
            s.sendall(b"\x0f\x00\x00\x09localhost\x00\x00\x01" + b"\x01\x00")
            return len(s.recv(100)) > 0
    except OSError:
        return False


def last():
    lines = read("live-updates.log").splitlines()
    return lines[-1].split("] ", 1)[1] if lines else ""


def end(p):
    p.send_signal(signal.SIGTERM)
    try:
        return p.wait(30)
    except subprocess.TimeoutExpired:
        return "still running"


called_off = 0
for ms in [0, 5, 10, 15, 20, 25, 30, 35, 40, 45, 50, 60, 70, 80, 90, 100, 120, 140, 160, 200, 300, 500]:
    p = start()
    p.send_signal(signal.SIGHUP)
    time.sleep(ms / 1000)
    code = end(p)
    gone = wait("the processes to end", lambda: not left(), 10)
    log = read("live-updates.log")
    # (Asked at the same instant, the stop may come first: then there was no update.)
    told = "Update failed: the server was told to stop by a terminate signal" in log or "The server stops: told to by" in log or log == ""
    called_off += "Update failed: " in log
    check(code == 0 and gone and told, f"stop {ms} ms into an update: exit {code}, left {left()}, {last()!r}")
    for pid in left():
        os.kill(pid, signal.SIGKILL)
check(called_off > 0, f"{called_off} of these updates were called off")

p = start(ready=False)
wait("the first line", lambda: read("server.log") != "")
p.send_signal(signal.SIGHUP)
check(wait("the update", lambda: last().startswith("Updated to")), f"a reload signal while the server starts: {last()!r}")
check(end(p) == 0 and wait("the processes to end", lambda: not left(), 10), "and it stops when told to")

p = start()
p.send_signal(signal.SIGHUP)


def children():
    out = []
    for pid in left():
        try:
            with open(f"/proc/{pid}/cmdline", "rb") as f:
                if pid != p.pid and b"--upgrade-check" not in f.read():
                    out.append(pid)
        except OSError:
            pass
    return out


if wait("the new process", children):
    os.kill(children()[0], signal.SIGKILL)
check(wait("the outcome", lambda: last().startswith("Update failed, still running")), f"the new process is killed: {last()!r}")
check(p.poll() is None and left() == [p.pid], "the old one goes on")
check(end(p) == 0 and not left(), "and it stops when told to")

# In a terminal of its own.
def in_terminal():
    for name in ("server.log", "live-updates.log"):
        if os.path.exists(os.path.join(folder, name)):
            os.remove(os.path.join(folder, name))
    pid, screen = pty.fork()
    if pid == 0:
        os.chdir(folder)
        os.execv(exe, [exe, "flint.toml"])
    seen = bytearray()

    def reader():
        try:
            while data := os.read(screen, 65536):
                seen.extend(data)
        except OSError:
            pass

    threading.Thread(target=reader, daemon=True).start()
    wait("the server in a terminal", lambda: b"Flint ready" in seen)
    time.sleep(0.2)
    return pid, screen


for ms in [2, 15, 25, 35, 300]:
    pid, screen = in_terminal()
    os.kill(pid, signal.SIGHUP)
    time.sleep(ms / 1000)
    os.write(screen, b"\x03")
    code = os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1])
    gone = wait("the processes to end", lambda: not left(), 10)
    check(gone and "told to" in last(), f"Ctrl+C {ms} ms into an update: exit {code}, left {left()}, {last()!r}")
    for other in left():
        os.kill(other, signal.SIGKILL)

shell = subprocess.Popen(
    [sys.executable, "-c", "import pty, sys, time\npid, s = pty.fork()\nif pid == 0:\n import os; os.chdir(sys.argv[1]); os.execv(sys.argv[2], [sys.argv[2], 'flint.toml'])\nimport os\nwhile True: os.read(s, 65536)", folder, exe],
)
wait("the server in a terminal", answers)
time.sleep(0.5)
if os.path.exists(os.path.join(folder, "live-updates.log")):
    os.remove(os.path.join(folder, "live-updates.log"))
shell.kill()
shell.wait()
check(wait("the update", lambda: last().startswith("Updated to")) and answers(), f"the terminal is closed: {last()!r}, processes {left()}")
for pid in left():
    try:
        os.kill(pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
check(wait("the processes to end", lambda: not left(), 20), "and it stops when told to")

# Nobody reads the other end, and it is full.
inner, outer = os.pipe()
os.set_blocking(outer, False)
p = start(out=outer)
fcntl.fcntl(outer, fcntl.F_SETFL, fcntl.fcntl(outer, fcntl.F_GETFL) | os.O_NONBLOCK)
for size in (4096, 1):
    try:
        while True:
            os.write(outer, b"x" * size)
    except BlockingIOError:
        pass
os.set_blocking(outer, True)
began = time.time()
p.send_signal(signal.SIGHUP)
check(wait("the update", lambda: last().startswith("Updated to"), 30), f"nothing reads the output: {last()!r} after {time.time() - began:.1f} s")
check(wait("an answer", answers, 10), "and it answers")
check(end(p) == 0 and wait("the processes to end", lambda: not left(), 10), "and it stops when told to")
print("ALL PASS" if not bad else f"{bad} FAILED")
sys.exit(bool(bad))
