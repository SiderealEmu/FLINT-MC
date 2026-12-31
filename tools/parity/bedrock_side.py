"""Ann as a Bedrock player, for the checks that know her as a Java one (pack_play.py's `Side`): what a Java client
sends for a click, a blow or a meal is done here by tools/bedrock_tests/bhand.js, which sends what the Bedrock game does.
Needs node and `npm install` in tools/bedrock_tests. Bob stays on Java."""
import json
import os
import subprocess
import threading
import time

import pack_play as pp

HAND = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "bedrock_tests", "bhand.js")


class Hand:
    """The client, line by line."""

    def __init__(self, port, name):
        self.name, self.died, self.gone, self.log, self.done, self.n, self.errors, self.word = name, False, None, [], {}, 0, [], 0
        self.p = subprocess.Popen(["node", HAND, str(port), name], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
        self.up, self.news = threading.Event(), threading.Condition()
        threading.Thread(target=self.read, daemon=True).start()
        if not self.up.wait(20):
            raise SystemExit(f"{name} does not get in: {self.gone or self.errors}")

    def read(self):
        for line in self.p.stdout:
            if not line.startswith("{"):
                continue
            said = json.loads(line)
            with self.news:
                self.died |= "died" in said
                self.gone = said.get("gone", self.gone)
                self.errors += [said["error"]] if "error" in said else []
                self.word = said.get("heard", self.word)
                if "done" in said:
                    self.done[said["done"]] = said.get("said")
                self.news.notify_all()
            if "ready" in said:
                self.up.set()
        self.gone = self.gone or "ended"

    def do(self, what, **more):
        if self.gone:
            return None
        self.n += 1
        self.p.stdin.write(json.dumps({"do": what, "n": self.n, **more}) + "\n")
        self.p.stdin.flush()
        with self.news:
            self.news.wait_for(lambda: self.n in self.done or self.gone, 5)
        return self.done.pop(self.n, None)

    def back(self):
        self.died = False
        self.do("back")

    def hears(self, word):
        """Everything up to that word."""
        with self.news:
            self.news.wait_for(lambda: self.word >= word or self.gone, 5)

    def heard(self):
        return []


class BedrockSide(pp.Side):
    def __init__(self, name, rcon, game, bedrock, pack, names=("Ann",)):
        self.bedrock, self.words, self.told = bedrock, 0, False
        super().__init__(name, rcon, game, pack, names)

    def all_told(self):
        """What the server had to tell has come (news go to a Bedrock player in larger parcels)."""
        if self.told:
            return
        self.told = True
        self.words += 1
        self.r.cmd(f'tellraw {self.names[0]} "hand {self.words}"')
        self.bot.hears(self.words)

    def back(self):
        if self.bot.died:
            super().back()
            self.all_told()
        else:
            super().back()

    def step(self, n):
        super().step(n)
        self.told = False

    def join(self):
        self.bot = Hand(self.bedrock, self.names[0])
        self.bots = [self.bot, *(pp.tf.join(self.game, self.names[1:], pp.Watcher) if self.names[1:] else ())]
        self.seen = [0] * len(self.bots)

    def do(self, act):
        if isinstance(act, str):
            return super().do(act)
        what, *more = act
        b = self.bot
        if what == "rest":
            time.sleep(more[0])
            return ""
        if what == "hold":
            b.do("hold", slot=more[0])
        elif what in ("click", "dig"):
            b.do(what, at=more[0], face=more[1] if what == "click" else 1)
        elif what in ("sneak", "sprint"):
            b.do(what, on=bool(more[0]))
        elif what in ("hit", "touch"):
            self.all_told()
            if b.do(what, kind=more[0]) == "nobody" and "frame" in more[0]:
                # (A frame is a block there.)
                b.do("click" if what == "touch" else "dig", at=(0, -60, 2), face=1)
        elif what == "menu":
            self.all_told()
            said = b.do("stack", requests=more[1])
            if said and set(said.split(",")) != {"ok"}:
                print("menu:", more[1], said, b.errors[-1:])
        elif what == "walk":
            b.do("walk", at=more)
        else:
            b.do(what)
        time.sleep(0.07)  # (The game sends once a tick.)
        return ""
