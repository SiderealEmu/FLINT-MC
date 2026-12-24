#!/usr/bin/env python3
"""A player types random commands on vanilla and on Flint; compares what both players are told.

    typed_fuzz.py <vanilla rcon port> <flint rcon port> <vanilla game port> <flint game port> REPORTS
                  [-n BATCHES] [-s SEED] [-c COMMAND,...] [-k LENGTH] [-m SHARE] [-b BATCH,...]

The servers, their data pack and the commands are command_fuzz.py's; REPORTS is the folder with
packets.json and registries.json of vanilla's data generator. command_fuzz.py reads the plain
English text RCON answers with. Here Ann (an operator) types the commands and Bob stands by, and
all that is said to either of them after a command is compared packet by packet and in order:
texts as components (keys, colours, clicks, hovers), titles, sounds, boss bars, scores, teams,
borders, particles, dialogs, recipes, effects, teleports. What is only sent when the tick ends (what
entities look like, blocks, slots, attributes) is compared once, after the batch: its last word.
"""
import argparse
import json
import os
import re
import struct
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [HERE, os.path.join(HERE, "..")]
import command_fuzz as cf
import java_diff
import javabot
from java_diff import text
from javabot import rvi, st, vi

# Said at once. The rest is said when the tick ends, or later.
SAID = set("""system_chat disguised_chat player_chat custom_chat_completions clear_titles set_title_text
set_subtitle_text set_titles_animation set_action_bar_text stop_sound tab_list boss_event set_objective
set_score reset_score set_display_objective set_player_team change_difficulty player_abilities
set_default_spawn_position ticking_state ticking_step initialize_border set_border_center
set_border_lerp_size set_border_size set_border_warning_delay set_border_warning_distance level_particles
recipe_book_add recipe_book_remove recipe_book_settings show_dialog clear_dialog player_look_at
player_position player_rotation update_mob_effect remove_mob_effect game_event sound
set_camera set_held_slot select_advancements_tab open_book store_cookie server_links set_cursor_item
player_info_update player_info_remove game_rule_values""".split())
# Of no interest here: how often clients are told the time, their own answers.
QUIET = set("""block_changed_ack ping pong_response award_stats cooldown map_item_data move_vehicle
player_combat_end player_combat_enter low_disk_space_warning set_chunk_cache_radius""".split())
KNOWN = set(cf.UUIDS.values())
java_diff.LAST["set_passengers"] = "[^:]*"


def ours(m):
    """UUIDs that are drawn differ from server to server."""
    u = m[0]
    if u[0] != "{":
        return u if u in KNOWN or u[14] == "3" else "(a uuid)"
    u = "".join(x.zfill(8) for x in (m[4], m[1], m[2], m[3]))
    u = "-".join((u[:8], u[8:12], u[12:16], u[16:20], u[20:]))
    return json.dumps(u if u in KNOWN or u[14] == "3" else "(a uuid)")


def named(x):
    # (Nothing, where a key of printed data would be indented.)
    x = x.replace('"{", "", ', '"{", ').replace('",", " ", "", ', '",", " ", ')
    # (The reader of texts takes the four numbers of one for a list of texts.)
    x = re.sub(r'\{"extra": \["([0-9a-f]+)", "([0-9a-f]+)", "([0-9a-f]+)"\], "text": "([0-9a-f]+)"\}', ours, x)
    x = re.sub(r"\b[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}\b", ours, x)
    if "waypoint.list.success" in x:  # (In the order of a set keyed by entity ids.)
        x = f"{x[:x.index('with')]} {sorted(re.findall(r'"click_event".*?"insertion": "[^"]*"', x))}"
    x = re.sub(r'(time\.query\.gametime", "with": \[)[0-9.]*', r"\1", x)
    return re.sub(r'(version\.build_time", "with": \[)"[^"]*"', r"\1", x)


def late(line):
    return line.startswith("wait")


REBORN = "somebody was reborn"
ANEW = {"add_entity", "remove_entities", "set_entity_data", "set_equipment", "set_passengers", "update_attributes"}


def left(v, f):
    """What only one of the two said when the ticks were over, but for what clients know."""
    v, f = (set(x.split("\n")) for x in (v, f))
    # (Vanilla takes everything away from who is reborn, and shows it again.)
    reborn = REBORN in v | f
    v, f = v - f - {REBORN}, f - v - {REBORN}

    def about(x):
        return re.split("=", x, maxsplit=1)[0]

    def counts(x, others):
        _, n, x = (y.rstrip() for y in (x + "  ").split(" ", 2))
        if n == "set_entity_data" and x.startswith("pig 20="):
            return False  # (Which sounds it makes, by chance.)
        if reborn and n in ANEW or n == "set_entity_data" and x.endswith("_display 8=0"):
            return False
        if n == "teleport_entity" or n == "set_passengers" and x.endswith(": "):
            # (Said another way by Flint; who got on and off again within a tick.)
            return False
        if java_diff.harmless(n, x.strip()):
            # (One value of an attribute against another does count.)
            return n == "update_attributes" and any(about(o).endswith(about(x)) for o in others)
        return True

    return sorted(x for x in v if counts(x, f)), sorted(x for x in f if counts(x, v))


SIDE = '_text": {"color": "black", "has_glowing_text": 0.0, "messages": ["", "", "", ""]}, '
BLANK = f'{{"back{SIDE}"front{SIDE}"is_waxed": 0.0}}'
# In the order of a map keyed by addresses.
SHUFFLED = ("players.list.entity.entry", "commands.team.list.members", "bossbar.get.players", "bossbar.list.bars")


def in_order(x):
    """What vanilla says in any order, sorted."""
    # The rules in /help.
    x = re.sub(r'(?<="/gamerule \()[^)]*', lambda m: "|".join(sorted(m[0].split("|"))), x)
    x = x.split("\n")
    # (A new game mode: vanilla tells what a player can do before and after it.)
    if any("player_info_update" in line and "game mode" in line for line in x):
        mode = ("player_info_update", "game_event", "player_abilities")
        x = sorted({line for line in x if any(m in line for m in mode)}) + [line for line in x if not any(m in line for m in mode)]
    # A new team with a name to show: vanilla tells it without, and then with.
    x = re.sub(r"((?:Ann|Bob) set_player_team b'[^\n]*' )0 is [^\n]*\n([^\n]*\n)?\s*\1(2 is [^\n]*) b''", r"\g<1>0 is\3 b'\\x00'", "\n".join(x)).replace("0 is2 is", "0 is").split("\n")
    # Recipes come in packets of any size.
    for who in ("Ann", "Bob"):
        key = f"{who} recipe_book_add "
        new = [line.split(key)[1] for line in x if key in line]
        if new:
            new = bytes.fromhex("".join(new))
            x = [line for line in x if key not in line] + [f"   {key}{len(new)} bytes, sum {sum(new)}"]
    for key in SHUFFLED:
        at = [i for i, line in enumerate(x) if key in line]
        for i, line in zip(at, sorted(x[i] for i in at)):
            x[i] = line
    return "\n".join(x)


def same(a, b, line=""):
    return left(a, b) == ([], []) if late(line) else in_order(a) == in_order(b)


def apart(v, f, line="", there=cf.apart):
    return tuple("\n    ".join(x) for x in left(v, f)) if late(line) else there(in_order(v), in_order(f))


class Bot(java_diff.Bot):
    gone = None  # why the server threw them out

    def __init__(self, name):
        self.died, self.told, self.lock, self.ways, self.blocks = False, set(), threading.Condition(), {}, {}
        self.teams, self.left, self.mark = {}, ("", "", 0), 0
        super().__init__(name)

    def back(self):
        self.died = False
        self.send(12, vi(0))

    def on_packet(self, pid, data):
        if self.state != "play" or pid in (12, 46, 51, 74):
            super().on_packet(pid, data)
        elif pid == 107:
            self.died = struct.unpack(">f", data[:4])[0] <= 0

    def bound(self, d, j):
        """How a chat line is dressed (`ChatType.Bound`)."""
        k, j = rvi(d, j)
        name, j = text(d, j)
        to = text(d, j + 1)[0] if d[j] else "-"
        return f"{self.one_of('chat_type', k - 1)} from {name} to {to}"

    def entity_data(self, d):
        """The reader of java_diff stops at the first text or place in it."""
        e, j = rvi(d, 0)
        out = []
        while d[j] != 255:
            key = d[j]
            t, j = rvi(d, j + 1)
            if t in (4, 5, 6, 9, 10, 11):
                there = True
                if t in (6, 11):
                    there, j = d[j], j + 1
                if not there:
                    v = "-"
                elif t == 4:
                    n, j = rvi(d, j)
                    v, j = d[j:j + n].decode(), j + n
                elif t in (5, 6):
                    v, j = text(d, j)
                else:
                    size = 12 if t == 9 else 8
                    v, j = d[j:j + size].hex(), j + size
                out.append(f"{self.ent(e)} {key}={v}")
            else:
                # (One at a time.)
                one = vi(e) + bytes([key]) + vi(t)
                n = self.size(t, d, j)
                out += super().entity_data(one + d[j:n] + b"\xff")
                if n == len(d) - 1:
                    break
                j = n
        return out

    @staticmethod
    def size(t, d, j):
        """Where a value of type `t` ends."""
        if t in (0, 8):
            return j + 1
        if t == 3:
            return j + 4
        if t in (1, 2, 12, 14, 15, 19, 20) or 21 <= t <= 32 or 34 <= t <= 38:
            return rvi(d, j)[1]
        return len(d) - 1

    def norm(self, name, d):
        if name == "set_equipment":
            try:
                return super().norm(name, d)
            except (IndexError, ValueError):
                # An item that cannot be read to its end, and empty places after it.
                e, j = rvi(d, 0)
                x = re.sub("(8[0-7]00)*0[0-7]00$", "", d[j:].hex())
                return f"{self.ent(e)} slot {int(x[:2], 16) & 127}: {x[2:]}"
        if name == "set_player_team":
            # (Vanilla tells a new team twice.)
            n, j = rvi(d, 0)
            team, how = d[j:j + n], d[j + n]
            if how == 4:
                self.left = (team, d[j + n + 1:], len(self.log))
            elif how == 3 and self.left[:2] == (team, d[j + n + 1:]):
                # (Who joins the team it is on leaves it first on vanilla. Flint says nothing.)
                at, self.left = self.left[2], ("", "", 0)
                if self.log[at:at + 1] and self.log[at][1] == name:
                    del self.log[at]
                    self.mark -= at < self.mark
                    return []
            if how in (0, 2):
                rest, j = [], j + n + 1
                for _ in range(3):
                    t, j = text(d, j)
                    rest.append(t)
                rest = f"{rest} {d[j:j + 4].hex()}"
                if how == 2 and self.teams.get(team) == rest:
                    return []
                self.teams[team] = rest
                return f"{team} {how} is {rest} {d[j + 4:]}"
        if name == "waypoint":
            # (How it looks does not count when one moves: `TrackedWaypoint.update`. Vanilla starts
            # anew when one moves far.)
            who, look = d[2:18].hex(), None
            if d[0] == 0:
                n, j = rvi(d, 18)
                look = f"{d[j:j + n].decode().removeprefix('minecraft:')} {d[j + n:j + n + 4 if d[j + n] else j + n + 1].hex()}"
            if d[0] != 2:
                self.ways[who] = look
            return []
        if name == "disguised_chat":
            t, j = text(d)
            x = f"{t} {self.bound(d, j)}"
        elif name == "player_chat":
            _, j = rvi(d, 0)
            j += 16
            _, j = rvi(d, j)
            j += 257 if d[j] else 1
            n, j = rvi(d, j)
            line = d[j:j + n].decode()
            n, j = rvi(d, j + n + 16)
            for _ in range(n):
                k, j = rvi(d, j)
                j += 0 if k else 256
            other = "-"
            j += 1
            if d[j - 1]:
                other, j = text(d, j)
            k, j = rvi(d, j)
            if k == 2:
                n, j = rvi(d, j)
                j += 8 * n
            x = f"{line!r} shown {other} {self.bound(d, j)}"
        elif name == "player_look_at":
            # (From, to, and maybe an entity and which part of it.)
            n = rvi(d, 0)[1] + 24
            x = d[:n].hex() + (f" {self.ent(rvi(d, n + 1)[0])} {d[-1]}" if d[n] else "")
        elif name == "update_advancements":
            # (Vanilla draws the tree in the order of a set keyed by addresses.)
            x = super().norm(name, d).split(",")[0]
        elif name == "block_entity_data":
            # (An empty sign or banner says so at length.)
            x = super().norm(name, d).replace('"components": {}, ', "").replace('{"components": {}}', "{}").replace(BLANK, "{}")
        elif name == "sound":
            x = super().norm(name, d)
            if "item.pickup" not in x:  # (By chance.)
                x += f" pitch {struct.unpack('>f', d[-12:-8])[0]:.4f}"
        else:
            x = super().norm(name, d)
            if x == d.hex():
                x = repr(d)[2:-1]
        if name == "update_attributes":
            # (Told again when an item changes in the hand.)
            new = dict(y.split("=", 1) for y in ([x] if isinstance(x, str) else x))
            x = [f"{k}={v}" for k, v in new.items() if not k.startswith(("me ", "player ")) or self.blocks.get(k) != v]
            self.blocks |= new
        if name in ("block_update", "section_blocks_update"):
            # (A block that is what it was: `Level.sendBlockUpdated` after a change of its data.)
            new = dict(y.rsplit(" ", 1) for y in ([x] if isinstance(x, str) else x))
            x = [f"{at} {to}" for at, to in new.items() if self.blocks.get(at) != to]
            self.blocks |= new
        if isinstance(x, list):
            return [named(y) for y in x]
        m = re.search(r"~(\d+)~", x) if "chat" in name else None
        if m:
            with self.lock:
                self.told.add(int(m[1]))
                self.mark = len(self.log)
                self.lock.notify_all()
        return named(x)

    def wait_for(self, n):
        with self.lock:
            return self.lock.wait_for(lambda: n in self.told, 5)


class Side(cf.Side):
    turn = 0
    died = False

    def run(self, lines):
        for c in ("op Ann", "deop Bob"):
            self.rcon.cmd(c)
        return super().run(lines)

    def begin(self):
        self.died = False
        self.start = [(len(b.log), dict(b.ways)) for b in self.bots]

    def say(self, c):
        if late(c):
            # What the ticks said by now. (Vanilla looks anew at who sees whom when players move.)
            for b in self.bots:
                b.send(33, b"\x01")
            self.cmd(c)
            out = []
            for who, b, (i, ways) in zip(("Ann", "Bob"), self.bots, self.start):
                log = [("", n, x) for _, n, x in b.log[i:] if n not in SAID and n not in QUIET]
                log += [("", "waypoint", f"{k} looks like {v}") for k, v in b.ways.items() if ways.get(k) != v]
                out += sorted(f"{who} {n} {x}" for n, x in java_diff.heard(log, ""))
            return "\n".join(out + [REBORN] * self.died)
        Side.turn += 1
        n, at = Side.turn * 2 + (self.name == "flint"), [len(b.log) for b in self.bots]
        ann = self.bots[0]
        if "deop" in c:
            c = "list"  # (Who is no operator is soon thrown out for so many commands.)
        # (Who types a paragraph sign is thrown out.)
        ann.send(7, st("".join(x if x >= " " and x not in "\xa7\x7f" else "$" for x in c)))
        ann.send(7, st(f"msg Bob ~{n}~"))
        out = []
        for who, b, i in zip(("Ann", "Bob"), self.bots, at):
            if not b.wait_for(n):
                out.append(f"{who} hears nothing more")
                continue
            out += [f"{who} {k} {x}" for _, k, x in b.log[i:b.mark] if k in SAID]
        if any(b.died for b in self.bots) or cf.DEADLY.search(c):
            time.sleep(0.12)
        for b in self.bots:
            if b.died:
                self.died = True
                b.back()
                time.sleep(0.2)
        return "\n".join(out)


def join(port, names=("Ann", "Bob"), kind=Bot):
    """Ann and Bob on one server, who read all the time."""
    crowd = []
    for name in names:
        javabot.PORT = port
        b = kind(name)
        for _ in range(200):
            b.pump(0.05)
            if b.pos and b.id:
                break
        b.send(44)
        crowd.append(b)

    def read(b):
        try:
            while True:
                b.pump(1)
        except (EOFError, OSError):
            b.gone = next((x for _, n, x in b.log[::-1] if n == "disconnect"), "hung up")
            raise

    for b in crowd:
        threading.Thread(target=read, args=(b,), daemon=True).start()
    return crowd


def main():
    p = argparse.ArgumentParser()
    p.add_argument("ports", nargs=4, type=int)
    p.add_argument("reports")
    p.add_argument("-n", type=int, default=20)
    p.add_argument("-s", type=int, default=1)
    p.add_argument("-c", default="")
    p.add_argument("-k", type=int, default=40)
    p.add_argument("-m", type=float, default=0.1)
    p.add_argument("-b", default="", help="only these batches: 3,8")
    p.add_argument("-v", action="store_true")
    a = p.parse_args()
    packets = json.load(open(f"{a.reports}/packets.json"))
    Bot.names = {v["protocol_id"]: k.removeprefix("minecraft:") for k, v in packets["play"]["clientbound"].items()}
    for r, v in json.load(open(f"{a.reports}/registries.json")).items():
        Bot.kinds[r.removeprefix("minecraft:")] = {e["protocol_id"]: n for n, e in v["entries"].items()}
    javabot.HOST = "127.0.0.1"
    for port in a.ports[:2]:
        cf.Rcon(port).cmd("whitelist off")
    sides = [Side(a.ports[i], a.ports[i + 2], name, join(a.ports[i + 2])) for i, name in enumerate(("vanilla", "flint"))]
    cf.same, cf.apart = same, apart
    cf.batches(a, sides, ["wait 4"])


if __name__ == "__main__":
    main()
