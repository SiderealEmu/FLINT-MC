# Cross-save: one save on Java and Bedrock

If you play Minecraft on both editions, you can have one save on a Flint server instead of
two. Link your Java and your Bedrock account once, and whichever game you join with, you are the
same player.

## Linking your accounts

1. Join the server with one of your accounts, Java or Bedrock, and type `/link`. You get a
   code, good for 10 minutes. You may leave the game now.
2. Join with the other account and type `/link <code>`.
3. Flint shows which account you are about to link, and asks which save you want to keep. Type
   `/link <code> java` or `/link <code> bedrock` (on Java you can click on it).

If your save is one that has to move, you are asked to join again. That's all: you never have to
do it again on this server.

> [!IMPORTANT]
> Never give your code to anyone, and never type in a code somebody else gave you. Linked
> accounts are one player, so the other person would have your things and your rights.

## What is shared

Everything the server keeps about a player:

- inventory, armour, ender chest, experience, health, hunger and effects
- where you are, and where you respawn
- statistics, advancements and unlocked recipes
- operator rights, the whitelist, plugin permissions and what plugins remember about you
- scores and teams
- pets: animals you tamed on Bedrock before you linked follow your Java account from then on

On Bedrock you play under your Java name, with your Bedrock skin.

You can be in the game on one edition at a time. Joining on the other takes over, as when you
log in twice with one account.

## What happens to the other save

It is put away, not deleted, and comes back if you unlink. Scores and teams under your old
Bedrock name stay with that name. If you were an operator on Bedrock only, your Java account
has to be made one: `/op` with either name does that. `/deop`, `/ban`, `/pardon` and
`/whitelist` take either name, too.

## Unlinking

Type `/unlink`, then `/unlink confirm`. The shared save stays with your Java account. Your
Bedrock account goes back to the save that was put away.

## For server owners

Cross-save is on by default and changes nothing for players who don't link. It is one line in
`flint.toml`:

```toml
cross_save = true
```

Operators (level 3 and up) and the console can also switch it while the server runs. Flint saves
the choice in `flint.toml`:

| Command | What it does |
|---|---|
| `/crosssave` | Says whether it is on, and how many players are linked |
| `/crosssave on`, `/crosssave off` | Turns it on or off |
| `/crosssave list` | Lists the linked accounts |
| `/crosssave unlink <player>` | Separates a player's accounts |

While it is off, linked players who join on Bedrock have the save that was put away. The links
are kept, and count again once it is on.

A ban on one of two linked accounts keeps out both.

The links are in `linked-accounts.json`, next to `ops.json`. Keep it with your backups.

If a plugin has its own `/link` or `/unlink`, that one goes first. Players can then use
`/crosssave link` and `/crosssave unlink`.

## Why players have to link at all

A server can't tell by itself that two accounts belong to one person. Java accounts have an ID
from Mojang and Bedrock accounts one from Xbox Live, and neither login says anything about the
other, even when both belong to the same Microsoft account. Names are no proof: anybody can
have your Java name as their gamertag. By typing a code that was given to one account into the
other, you show that both are yours.

With `online_mode = false` the server doesn't check accounts at all, so there a link is only as
safe as everything else.
