#!/usr/bin/env python3
"""What a server says when its ports are taken, and what it leaves in logs/.

    python3 tools/ports_logs_bot.py <flint> <cache folder> <new folder> <java port>

Linux only: it looks at /proc and /dev/full.
"""
import glob
import gzip
import os
import re
import shutil
import signal
import socket
import subprocess
import sys
import time

flint, cache, folder, port = os.path.abspath(sys.argv[1]), sys.argv[2], os.path.abspath(sys.argv[3]), int(sys.argv[4])
os.makedirs(folder)
exe = os.path.join(folder, "flint")
shutil.copy(flint, exe)
shutil.copytree(cache, os.path.join(folder, "cache"))
bad = 0


def config(more="", java=port, bedrock=port):
    with open(os.path.join(folder, "flint.toml"), "w") as f:
        f.write(f'online_mode = false\nlevel_type = "flat"\n{more}\n[java]\nbind = "127.0.0.1:{java}"\n[bedrock]\nbind = "127.0.0.1:{bedrock}"\nlan_visibility = false\n')


def check(ok, what):
    global bad
    bad += not ok
    print("PASS" if ok else "FAIL", what, flush=True)


def read(name):
    try:
        with open(os.path.join(folder, name)) as f:
            return f.read()
    except FileNotFoundError:
        return ""


def wait(until, seconds=30):
    end = time.time() + seconds
    while time.time() < end:
        if until():
            return True
        time.sleep(0.02)
    return False


def start(ready=True):
    with open(os.path.join(folder, "terminal"), "w") as out:
        p = subprocess.Popen([exe, "flint.toml"], cwd=folder, stdin=subprocess.PIPE, stdout=out, stderr=out, text=True)
    if ready:
        check(wait(lambda: "Flint ready" in read("terminal")), "it starts")
    return p


def stop(p):
    p.send_signal(signal.SIGTERM)
    try:
        return p.wait(20)
    except subprocess.TimeoutExpired:
        p.kill()
        return "killed"


def say(p, line):
    p.stdin.write(line + "\n")
    p.stdin.flush()


def older():
    return sorted(os.path.basename(f) for f in glob.glob(os.path.join(folder, "logs", "20*")))


tcp = socket.create_server(("127.0.0.1", port))
udp = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
udp.bind(("127.0.0.1", port))
config()
p = start(ready=False)
try:
    code = p.wait(30)
except subprocess.TimeoutExpired:
    code = stop(p)
said = read("terminal")
print("   ", "\n    ".join(l for l in said.splitlines() if "ERROR" in l))
check(code == 1, f"both ports are taken: it ends with exit code {code}")
check("Flint ready" not in said and "Nobody could join" in said and said.count(f"already uses port {port}") == 2, "it says why, and is not ready")
check("Nobody could join" in read("logs/latest.log") and f"already uses port {port} (UDP)" in read("logs/latest.log"), "so does the log")

tcp.close()
p = start()
said = read("terminal")
check("Only Java Edition players can join" in said and "Bedrock Edition players cannot join" in said, "Bedrock's port is taken: it runs for Java and says so")
check(wait(lambda: len(older()) == 1 and older()[0].endswith("-1.log.gz")), f"the log before is kept: {older()}")
check("Nobody could join" in gzip.open(glob.glob(os.path.join(folder, "logs", "*.gz"))[0], "rt").read(), "and is whole")
check(stop(p) == 0 and "Saved" in read("logs/latest.log").splitlines()[-1], "the last line before the end is in the log")
udp.close()

# All that the terminal shows is in the file, through a live update too.
p = start()
say(p, "say before the update")
time.sleep(0.3)
p.send_signal(signal.SIGHUP)
check(wait(lambda: "Updated to" in read("terminal")), "a live update")
say(p, "say after the update")
time.sleep(0.5)
second = subprocess.run([exe, "flint.toml"], cwd=folder, stdin=subprocess.DEVNULL, capture_output=True, text=True, timeout=30)
check(second.returncode == 1, f"a second server in the same folder ends: {second.stderr.splitlines()[-1][:150]!r}")
say(p, "say after the second one")
time.sleep(0.5)
stop(p)
time.sleep(0.5)
log = read("logs/latest.log")
missing = [l for l in read("terminal").splitlines() if l not in log]
check(not missing, f"every line of the terminal is in the log, missing: {missing[:3]}")
check(all(f"after the {w}" in log for w in ("update", "second one")) and "before the update" in log, "also what came after the update and after a second server")
check(len(older()) == 2, f"neither of the two began a new file: {older()}")

# A disk that takes nothing.
latest = os.path.join(folder, "logs", "latest.log")
p = start()
stop(p)
shutil.rmtree(os.path.join(folder, "logs"))
os.makedirs(os.path.join(folder, "logs"))
os.symlink("/dev/full", latest)
began = time.time()
p = start()
for n in range(200):
    say(p, f"say line {n}")
check(wait(lambda: "line 199" in read("terminal"), 10), f"a full disk: it runs and answers ({time.time() - began:.1f} s)")
said = read("terminal")
check(said.count("Lines are missing in logs/latest.log") == 1, "it says once that lines are missing: " + "".join(re.findall("Lines are missing.*", said)[:1]))
check(stop(p) == 0, "and stops as it should")

shutil.rmtree(os.path.join(folder, "logs"))
config("[log]\nenabled = false")
stop(start())
check(not os.path.exists(os.path.join(folder, "logs")), "no logs where none are wanted")
print("ALL PASS" if not bad else f"{bad} FAILED")
sys.exit(bool(bad))
