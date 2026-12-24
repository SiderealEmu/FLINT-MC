"""A quiz in the chat. Whoever knows the answer first gets a trophy, and the plugin remembers who
knew how many.

  /quiz         asks a question
  /quiz land    how high is the highest place around? The closest guess wins
  /quiz top     who knew the most
  /quiz add     a form for a question of your own (operators)

The server's owner says how long there is for an answer, and what whoever wins gets
(`/plugins settings quiz`).
"""

import asyncio
import math
import random
import re
from typing import Literal

from flint_plugin import CustomItem, InputForm, ItemTraits, TextField, ask, command, content, db, file, job, on, server, settings, storage

settings.time("time", "20s", "How long there is for an answer.")
settings.texts("prizes", ["quiz:trophy"], "The items that whoever wins gets.")

known = [[part.strip() for part in line.split("|")] for line in file("questions.txt").decode().splitlines()]

content(
    items=[
        CustomItem(
            "trophy",
            display_name="Quiz Trophy",
            texture=file("trophy.png"),
            max_stack=16,
            glint=True,
            traits=ItemTraits(description=["For somebody who knew"], rarity="rare"),
        )
    ]
)

# What players say while a question is open; None while there is none.
heard: asyncio.Queue | None = None


@on.enable
def start():
    db.batch("CREATE TABLE IF NOT EXISTS scores (uuid TEXT PRIMARY KEY, name TEXT, points INTEGER)")
    print(f"{len(known) + len(storage.get('added', []))} questions are ready")


@on.chat
def listen(player, message):
    if heard:
        heard.put_nowait((player, message.strip().lower()))


async def first_to_know(heard, answers):
    """Whoever says it first."""
    while True:
        player, said = await heard.get()
        if said in answers:
            return player


async def guesses(heard, found):
    """Collects the numbers that players say, each player's first one."""
    while True:
        player, said = await heard.get()
        if re.fullmatch(r"-?\d+", said):
            found.setdefault(player.name, (player, int(said)))


def won(player, how):
    db.run(
        "INSERT INTO scores VALUES (?, ?, 1) ON CONFLICT (uuid) DO UPDATE SET name = excluded.name, points = points + 1",
        player.uuid,
        player.name,
    )
    server.broadcast(f"§6{player.name}§r {how}")
    for prize in settings["prizes"]:
        server.give_item(player, prize)


async def knowledge(heard):
    question, *answers = random.choice(known + storage.get("added", []))
    server.broadcast(f"§eQuiz: {question}")
    try:
        async with asyncio.timeout(settings["time"] / 20):
            player = await first_to_know(heard, answers)
    except TimeoutError:
        server.broadcast(f"§7Nobody knew it: {answers[0]}")
    else:
        won(player, f"knew it: {answers[0]}")


@job
def highest(dimension, x, z):
    """The highest block in the 81 chunks around one. That is a lot to read: a job for another core."""
    chunks = [server.read_chunk((x + dx, z + dz, dimension)) for dx in range(-4, 5) for dz in range(-4, 5)]
    return max((max(chunk.surface) for chunk in chunks if chunk), default=None)


async def land(heard, player):
    at = player.location
    height = await highest(at.dimension, math.floor(at.x / 16), math.floor(at.z / 16))
    if height is None:
        return server.broadcast("§7There is no land here.")
    seconds = settings["time"] / 20
    server.broadcast(f"§eQuiz: how high is the highest place around {player.name}? You have {seconds:g} seconds to guess")
    found: dict = {}
    try:
        async with asyncio.timeout(seconds):
            await guesses(heard, found)
    except TimeoutError:
        pass
    if not found:
        return server.broadcast(f"§7Nobody guessed. It is {height}")
    winner, guess = min(found.values(), key=lambda one: abs(one[1] - height))
    won(winner, f"came closest with {guess}: it is {height}")


async def add(player):
    form = InputForm("A new question", [TextField("What do you ask?", max_length=100), TextField("The answer", placeholder="or several: 4, four")])
    question, answers = await ask(player, form) or ("", "")
    answers = [answer.strip().lower() for answer in answers.split(",") if answer.strip()]
    if not question or not answers:
        return server.send_message(player, "§7Then not.")
    storage["added"] = [*storage.get("added", []), [question, *answers]]
    server.send_message(player, "§aIt will be asked.")


@command
async def quiz(call, what: Literal["land", "top", "add"] | None = None):
    """A question for everybody: who knows it first?"""
    global heard
    if what == "top":
        best = db.all("SELECT name, points FROM scores ORDER BY points DESC, name LIMIT 5")
        return call.reply("\n".join(f"§6{row['name']}§r knew {row['points']}" for row in best) or "Nobody has won yet.")
    if what == "add":
        if not call.player or call.player.op_level < 2:
            return call.reply("§cOnly operators in the game write questions.")
        return await add(call.player)
    if heard:
        return call.reply("§cOne question at a time.")
    if what == "land" and not call.player:
        return call.reply("§cAround whom? Only players can ask that.")
    heard = asyncio.Queue()
    try:
        await (land(heard, call.player) if what else knowledge(heard))
    finally:
        heard = None
