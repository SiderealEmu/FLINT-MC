#!/usr/bin/env python3
"""The console as somebody at a terminal sees it, and as a program that is no terminal does.

    python3 tools/console_bot.py <flint> <cache folder> <new folder> <java port>

Each server runs in a terminal of its own, whose screen is worked out from what the server
writes: the line that is typed stays at the bottom while the log runs, Tab, the arrow keys and
Ctrl+Z do what they should, a live update takes the line along, and the terminal is as it was
before when the server ends. Without a real terminal there are only plain lines.

Not for Windows (it needs pseudo-terminals and signals).
"""
import fcntl
import os
import pty
import re
import select
import shutil
import signal
import struct
import subprocess
import sys
import termios
import time

flint, cache, folder, port = sys.argv[1], sys.argv[2], os.path.abspath(sys.argv[3]), int(sys.argv[4])
os.makedirs(folder)
exe = os.path.join(folder, "flint")
shutil.copy(flint, exe)
os.symlink(os.path.abspath(cache), os.path.join(folder, "cache"))
bad = 0


def config(more=""):
    with open(os.path.join(folder, "flint.toml"), "w") as f:
        f.write(f'online_mode = false\nlevel_type = "flat"\nfit_to_machine = false\nno_such_setting = 1\n{more}\n[java]\nbind = "127.0.0.1:{port}"\n[bedrock]\nenabled = false\n')


def check(ok, what, seen=None):
    global bad
    bad += not ok
    print("PASS" if ok else "FAIL", what, "" if ok or seen is None else f"\n     {seen!r}", flush=True)


class Term:
    """A process in a terminal, and what its screen shows (with all that has moved off it)."""

    def __init__(self, argv, size=(24, 80), **env):
        self.width, self.rows, self.x, self.colour, self.raw, self.left = size[1] or 80, [[]], 0, "", b"", b""
        # The rows that go on in the next one.
        self.full = set()
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            fcntl.ioctl(0, termios.TIOCSWINSZ, struct.pack("HHHH", *size, 0, 0))
            os.chdir(folder)
            os.execvpe(argv[0], argv, {**os.environ, "TERM": "xterm-256color", **env})

    def feed(self, data):
        self.raw += data
        text = self.left + data
        # (Not half a letter or half an order.)
        m = re.search(rb"(\x1b(\[[0-9;?]*)?|[\xc0-\xff][\x80-\xbf]{0,2})$", text)
        self.left = text[m.start():] if m else b""
        for part in re.finditer(r"\x1b\[([0-9;?]*)([A-Za-z])|([\s\S])", text[:len(text) - len(self.left)].decode(errors="replace")):
            n, order, c = part.groups()
            row = self.rows[-1]
            if order == "K":
                del row[self.x:]
            elif order == "C":
                self.x += int(n or 1)
            elif order == "m":
                self.colour = n
            elif order == "J":
                self.rows += [[] for _ in range(30)]
            elif order in ("h", "l") and n.startswith("?"):
                pass
            elif order == "H":
                self.x = 0
            elif order:
                check(False, f"an order nobody expects: {part.group()!r}")
            elif c == "\n":
                self.rows.append([])
                self.x = 0
            elif c == "\r":
                self.x = 0
            elif c >= " ":
                if self.x >= self.width:
                    self.full.add(len(self.rows) - 1)
                    self.rows.append([])
                    row, self.x = self.rows[-1], 0
                row += [(" ", "")] * (self.x + 1 - len(row))
                row[self.x] = (c, self.colour)
                self.x += 1

    def lines(self):
        out, more = [], False
        for i, row in enumerate(self.rows):
            text = "".join(c for c, _ in row)
            if more:
                out[-1] += text
            else:
                out.append(text)
            more = i in self.full
        return out

    def last(self):
        return self.lines()[-1]

    def take(self, seconds):
        if select.select([self.fd], [], [], seconds)[0]:
            try:
                self.feed(os.read(self.fd, 65536))
                return True
            except OSError:
                time.sleep(0.05)
        return False

    def until(self, what, seconds=20):
        """Wait until `what` is so."""
        end = time.time() + seconds
        while not what():
            if time.time() > end:
                return False
            self.take(0.05)
        # (What comes with it.)
        while self.take(0.1):
            pass
        return True

    def shows(self, pattern, seconds=20):
        return self.until(lambda: any(re.search(pattern, l) for l in self.lines()), seconds)

    def keys(self, text):
        os.write(self.fd, text.encode())

    def resize(self, height, width):
        self.width = width
        fcntl.ioctl(self.fd, termios.TIOCSWINSZ, struct.pack("HHHH", height, width, 0, 0))

    def mode(self):
        return termios.tcgetattr(self.fd)[3] & (termios.ECHO | termios.ICANON)

    def ends(self, seconds=20):
        end = time.time() + seconds
        while time.time() < end:
            pid, status = os.waitpid(self.pid, os.WNOHANG)
            self.take(0.05)
            if pid:
                while self.take(0.1):
                    pass
                return os.waitstatus_to_exitcode(status)
        os.kill(self.pid, signal.SIGKILL)
        return "still there"


COOKED = termios.ECHO | termios.ICANON
READY = r"Flint ready in"


def says(t, pattern, what, seconds=20):
    check(t.shows(pattern, seconds), what, t.lines()[-6:])


def bottom(t, text, what, seconds=5):
    ok = t.until(lambda: t.last() == text, seconds)
    check(ok, what, t.lines()[-4:])


# ---------- a terminal ----------
config()
t = Term([exe])
says(t, READY, "the server starts in a terminal", 120)
bottom(t, "> ", "there is a line to type in")
warned = [r for r in t.rows if "WARN] " in "".join(c for c, _ in r)]
check(warned and all(c == "33" for r in warned for _, c in r), "warnings are yellow", warned[:1])
for c in "say hello":
    t.keys(c)
bottom(t, "> say hello", "what is typed is shown")
check(t.x == 11, "the cursor stands after it", t.x)
t.keys("\x1b[D\x1b[D\x7fL\x1b[C")
bottom(t, "> say heLlo", "the arrow keys and Backspace change it")
check(t.x == 10, "the cursor stands before the last letter", t.x)
t.keys("\r")
says(t, r"INFO\] .*\[Server\] heLlo$", "Enter runs it")
check("> say heLlo" in t.lines(), "and it stays above the answer", t.lines()[-4:])
bottom(t, "> ", "the line is empty again")
t.keys("say one\rsay two\rhalf a li")
says(t, r"\[Server\] two$", "several lines at once run one after the other")
bottom(t, "> half a li", "the log leaves alone what is being typed")
t.keys("\x15\x1b[A")
bottom(t, "> say two", "Up brings the last line back")
t.keys("\x1b[A\x1b[A")
bottom(t, "> say heLlo", "and the ones before")
t.keys("\x1b[B\x1b[B\x1b[B")
bottom(t, "> ", "Down goes back to the empty line")
t.keys("gamem\t")
bottom(t, "> gamemode ", "Tab completes a command")
t.keys("\t")
says(t, r"^adventure +creative +spectator +survival$", "Tab lists what can follow")
bottom(t, "> gamemode ", "below the line stays")
t.keys("\t\t")
bottom(t, "> gamemode creative", "more of Tab goes through the list")
t.keys("\x1b[Z")
bottom(t, "> gamemode adventure", "Shift+Tab goes back")
t.keys("\x15/give @s minecraft:diamond_sw\t")
bottom(t, "> /give @s minecraft:diamond_sword ", "Tab completes items, with a / too")
t.keys("\x15setblock ~ ~ ~ sandstone_s\t")
says(t, r"^minecraft:sandstone_slab +minecraft:smooth_sandstone_stairs$", "and lists blocks")
bottom(t, "> setblock ~ ~ ~ sandstone_s", "where there is more than one")
t.keys("\x15upgr\t")
bottom(t, "> upgrade ", "Tab knows Flint's own command")
t.keys("\x15" + "say " + "0123456789" * 9)
t.until(lambda: t.last().endswith("789"), 5)
check(len(t.last()) == 78 and t.x == 78, "a long line moves along", (t.last(), t.x))
t.resize(24, 40)
t.until(lambda: len(t.last()) == 38, 5)
check(t.last() == "> " + ("say " + "0123456789" * 9)[-36:], "a narrower window shows less of it", t.last())
t.resize(24, 80)
t.keys("\x01")
check(t.until(lambda: t.last().startswith("> say 0123") and t.x == 2, 5), "Ctrl+A goes to its beginning", (t.last(), t.x))
t.keys("\x0bsay äöü 石 \x1b")
bottom(t, "> say äöü 石 ", "letters of other languages; Esc does nothing")
t.keys("\x0c")
check(t.until(lambda: t.lines()[-20:-1] == [""] * 19 and t.last() == "> say äöü 石 ", 5), "Ctrl+L clears the screen", t.lines()[-4:])
t.keys("\x15 say not remembered\rplugins settings a b c0de\r")
says(t, "not remembered$", "a line that begins with a blank runs")
says(t, r"INFO\] There is no plugin a$", "the game's colour codes are not shown")
check(any(c == "0;91" for r in t.rows for _, c in r), "but its colours")

# ---------- Ctrl+Z ----------
t.keys("wait for me")
bottom(t, "> wait for me", "something is typed")
check(t.mode() == 0, "keys come one by one", t.mode())


def state(pid):
    with open(f"/proc/{pid}/stat") as f:
        return f.read().rsplit(")", 1)[1].split()[0]


t.keys("\x1a")
check(t.until(lambda: state(t.pid) == "T", 5), "Ctrl+Z stops the server for now", state(t.pid))
check(t.mode() == COOKED and t.last() == "", "the shell gets its terminal", (t.mode(), t.last()))
os.kill(t.pid, signal.SIGCONT)
bottom(t, "> wait for me", "afterwards the line is back")
check(t.mode() == 0, "and the keys", t.mode())

# ---------- a live update ----------
before = len(t.rows)
t.keys("\x15upgrade\r")
time.sleep(0.3)
t.keys("say from the")
says(t, "Flint took over in", "a live update", 120)
bottom(t, "> say from the", "takes along what is being typed")
t.keys(" new one\r")
says(t, r"\[Server\] from the new one$", "the new process runs it")
bottom(t, "> ", "the line is empty again")
shown = [l for l in t.lines()[before:] if l and not re.match(r"\[\d\d:\d\d:\d\d [A-Z]+\] ", l) and not l.startswith("> ")]
check(not shown, "the lines of both processes stay whole", shown)
t.keys("\x1b[A\x1b[A")
bottom(t, "> upgrade", "it knows what the old process was told")
t.keys("\x15stop\r")
code = t.ends()
check(code == 0, "`stop` ends both", code)
check(t.mode() == COOKED and t.last() == "", "the terminal is as it was", (t.mode(), t.last()))
history = os.path.join(folder, ".console_history")
with open(history) as f:
    kept = f.read().split("\n")
check(kept[:4] == ["say heLlo", "say one", "say two", "upgrade"][:4], "the lines are kept", kept)
check(not any("remembered" in l or "c0de" in l for l in kept), "but not the blank one's, nor a plugin's secret", kept)
check(os.stat(history).st_mode & 0o777 == 0o600, "for nobody else to read", oct(os.stat(history).st_mode))

# ---------- Ctrl+C, and an update that fails ----------
t = Term([exe], NO_COLOR="1", FLINT_TEST_UPGRADE_FAIL="1")
says(t, READY, "the server starts again", 60)
bottom(t, "> ", "with a line")
check("WARN] " in "".join(t.lines()) and b"\x1b[33m" not in t.raw, "NO_COLOR: no colours")
t.keys("\x1b[A\x1b[A")
bottom(t, "> say from the new one", "Up brings back what was typed before the start")
t.keys("\x15upgrade\r")
time.sleep(0.2)
t.keys("say still")
says(t, "ERROR.*pdate", "an update that fails", 60)
bottom(t, "> say still", "leaves the line where it was")
t.keys(" here\r")
says(t, r"\[Server\] still here$", "and the old process goes on")
t.keys("half")
bottom(t, "> half", "something is typed")
t.keys("\x03")
code = t.ends()
check(code == 0, "Ctrl+C stops the server", code)
check(t.mode() == COOKED and t.last() == "" and b"^C" not in t.raw, "the terminal is as it was", (t.mode(), t.last()))

# ---------- a shell ----------
t = Term(["bash", "--norc", "--noprofile", "-i"], PS1="shell: ", HISTFILE="")
t.keys("./flint &\r")
says(t, READY, "the server starts behind a shell", 60)
check(b"\x1b[K> " not in t.raw, "and leaves it the terminal", t.lines()[-3:])
t.keys("echo a$((40+2))b\r")
says(t, "^a42b$", "which goes on")
t.keys("fg\r")
bottom(t, "> ", "in front it has its line")
t.keys("say in front\r")
says(t, r"\[Server\] in front$", "which works")
t.keys("\x1a")
says(t, "Stopped", "Ctrl+Z goes back to the shell")
t.keys("bg\recho a$((40+3))b\r")
says(t, "^a43b$", "which has the terminal while the server runs behind it")
t.keys("fg\r")
bottom(t, "> ", "in front again it has its line")
t.keys("stop\r")
says(t, "^shell: $", "`stop` brings the shell back")
t.keys("exit\r")
t.ends()

# ---------- no terminal ----------
for what, size, env, more in [("a terminal without a size, as hosting panels have", (0, 0), {}, ""), ("TERM=dumb", (24, 80), {"TERM": "dumb"}, ""), ("console_editing = false", (24, 80), {}, "console_editing = false")]:
    config(more)
    t = Term([exe], size, **env)
    t.shows(READY, 60)
    t.keys("say plainly\n")
    says(t, r"INFO\] .*\[Server\] plainly$", f"{what}: a line runs")
    check(b"\x1b" not in t.raw and t.mode() == COOKED, "nothing but lines", t.raw[-200:])
    t.keys("stop\n")
    code = t.ends()
    check(code == 0, "it stops", code)
p = subprocess.run([exe], cwd=folder, input=b"say piped\nstop\n", stderr=subprocess.PIPE, timeout=60)
check(p.returncode == 0 and b"[Server] piped" in p.stderr and b"\x1b" not in p.stderr, "lines from a pipe run", p.stderr[-300:])
p = subprocess.Popen([exe], cwd=folder, stdin=subprocess.DEVNULL, stderr=subprocess.PIPE)
time.sleep(3)
check(p.poll() is None, "without any input it runs on", p.returncode)
p.terminate()
check(p.wait(20) == 0, "until it is told to stop", p.returncode)

print("all fine" if not bad else f"{bad} wrong")
sys.exit(bad > 0)
