# Skins across editions

Java and Bedrock players see each other's skins on Flint. The two games handle skins in
opposite ways, so each direction works differently.

## What players see

| Who looks | At whom | What they see |
|---|---|---|
| Bedrock | Java player | Their Java skin (classic or slim arms) and their cape, without the parts they have turned off in their skin settings |
| Bedrock | Java player without a skin | The one of Minecraft's own skins (Steve, Alex, Zuri...) that Java shows on them |
| Java | Bedrock player with a classic skin | That skin |
| Java | Bedrock player with a character-creator or marketplace skin | The skin flattened onto the standard player model |
| Bedrock | Bedrock player | Their skin as it is, 3D model, animations and character-creator pieces included |
| Bedrock | Themselves | The skin their own game has equipped, untouched by the server |
| Java | Java player | Their skin, as on any server |
| Bedrock | A player's head on the floor or on a wall | The skin it has, as on Java: the head of a friend, or one of the many small globes, lamps and sandwiches that people decorate with. The nearest 128 within 32 blocks |

A Bedrock player who changes skin while playing is updated for everyone. Bedrock capes are
not shown to Java players: the Java game only draws capes Mojang has issued to an account.

## Setting it up

Java skins reach Bedrock players with no setup.

Bedrock skins need one step, because **the Java game only shows skins that Mojang has
signed**. A Bedrock skin therefore has to be uploaded once to a service that hands it to
Mojang and returns the signature. Flint uses [MineSkin](https://mineskin.org) for that:

1. Make a free MineSkin account and create an API key at
   <https://account.mineskin.org/keys>.
2. Put it in `flint.toml`:

```toml
[skins]
mineskin_key = "your key"
```

Each skin is uploaded once. The signed result is stored in `cache/skins` and reused for
every later join, for other players wearing the same skin, and after a restart. Flint only
uploads while a Java player is online to see the skin, one upload at a time, and follows
the waiting times MineSkin asks for (a key may sign only so many skins per minute). A
Bedrock player appears with the default skin for the few seconds their first upload takes,
then switches.

Skins that [plugins](../plugin-sdk/guide/players.md#skins-for-players) bring along for players are signed
the same way, with the same key. Without one, other Java players see a person with that skin in
the player's place, and the player sees no change.

All settings:

```toml
[skins]
java_to_bedrock = true    # Bedrock players see Java skins and capes
bedrock_to_java = true    # Java players see Bedrock skins
mineskin_key = ""         # MineSkin API key; empty = nothing is uploaded
geyser_lookup = true      # fallback: ask Geyser's public API for a signed skin
offline_lookup = false    # offline mode: look Java skins up by player name
cache = "cache/skins"     # downloaded and signed skins
```

### Without a key

With `geyser_lookup` on (the default) and the server in online mode, Flint asks Geyser's
public API whether it already holds a signed skin for the player. It does for players who
have joined a Geyser server before, and the skin may be an older one. This sends the
player's Xbox id (a public account number) to `api.geysermc.org`; set
`geyser_lookup = false` to never do that. Players Geyser doesn't know keep the default
skin for Java players.

### Offline mode

On a server with `online_mode = false` Java players have no skin, since nothing was
checked with Mojang. `offline_lookup = true` looks each Java player up by name at Mojang
and gives them the skin of the account with that name, for both Java and Bedrock viewers.

## What leaves the server

- Java skins and capes are downloaded from Mojang's texture server
  (`textures.minecraft.net`), once each.
- Minecraft's own skins are read from the client jar on Mojang's file server
  (`piston-data.mojang.com`), once each. Nothing about players is sent.
- With a MineSkin key, Bedrock players' skins are uploaded to MineSkin as *unlisted* (not
  shown in its public gallery). No player name or id is sent with them.
- With `geyser_lookup`, Bedrock players' Xbox ids are sent to Geyser's API as described
  above.
- With `offline_lookup`, Java player names are sent to Mojang's API.

## How it works

**Java to Bedrock.** A Java player's profile carries a `textures` property with the
addresses of their skin and cape. Flint downloads the PNG files (only from Mojang's texture
host), brings old 64x32 skins into today's 64x64 layout the way the Java game does, and
sends the pixels to Bedrock players in the player list with the standard player model.
The download happens off the game thread; if it isn't there when the player joins, they
appear with the built-in skin and switch as soon as it arrives.

**Bedrock to Java.** A Bedrock client sends its skin as raw pixels plus a 3D model at
login. A skin on the standard model is used as it is. Any other (character creator,
marketplace, custom geometry) is flattened: for each standard body part Flint finds the
matching bone in the model and paints its faces into the place the Java layout expects,
then picks slim arms when the model's arms are 3 pixels wide. An animated face is drawn
with its first frame. The result is hashed; a signed copy from the cache is used right
away, otherwise it is uploaded and the player's tab-list entry and body are re-sent to
Java players when the signature arrives (the Java game reads a skin only at that moment).

**Bedrock to Bedrock.** The skin a Bedrock client logs in with is passed on to other
Bedrock players whole: picture, model, animations, and for a character creator skin its
pieces and their colours. A skin sent to a Bedrock client carries a mark that says whether
it replaces what that game would draw. It is set for every other player, and cleared on the
copy a player gets of their own skin: their game has the full skin equipped and draws that,
where the copy that went through the server can be less than the original.

The code is in `src/skin` (service, PNG handling, flattening) and `src/bedrock/skin.rs`
(Bedrock's skin format).

## How it is checked

- Unit tests cover the PNG reader and writer, the legacy 64x32 conversion, flattening of
  box, per-face and mesh models in both geometry formats, the Bedrock skin wire format
  (character creator pieces and the own-skin mark included), and the signed-skin cache.
- `tools/skin_bot.py` runs Java and Bedrock bots against a server whose skin services
  (Mojang's name and profile lookups, the texture host, MineSkin) are replaced by a local
  stand-in. It checks both directions pixel by pixel, late skins, skin changes while
  playing, that each skin is downloaded or uploaded exactly once, that a Bedrock player's
  own skin comes back unforced while others are told to draw it, and, in a second phase
  after a restart, that everything comes from the cache.

The real MineSkin, Geyser and Mojang services and how skins look in the real games are not
part of the automated checks.
