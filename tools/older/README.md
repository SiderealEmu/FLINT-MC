# Tools for older Java versions

How players on older versions join is in [older-java.md](../../docs/older-java.md), and the code
in `src/java/older/`. What each version numbers and names in its own way is in `src/assets/older.z`,
which `gen.py` makes from what vanilla says of itself. Mojang's files stay outside the
repository.

```sh
python3 tools/older/fetch.py /tmp/v                 # jars and names of all versions, 1.5 GB
for v in 1.20.1 ... 26.4.1; do TOOLS=/tmp/t bash tools/older/prepare.sh /tmp/v $v; done
python3 tools/older/gen.py /tmp/v                   # writes src/assets/older.z
```

`gen.py` prints what a version has nothing for. What stands in for a block, an item, a mob or a
sound is in `stand_ins.py`.

## When a new Minecraft version comes out

The version that was the newest becomes one of the older ones:

1. Move Flint to the new version, and add the old one to `VERSIONS` in `gen.py` and in
   `src/java/older/mod.rs`; set `NOW`.
2. Fetch and prepare the new version, then compare its `src/` with the last one's: every
   `STREAM_CODEC`, `write` and `read` of a packet that differs needs a step in
   `src/java/older/` (outgoing in `play.rs` and its neighbours, incoming in `said.rs`).
3. Add stand-ins for what is new, run `gen.py`, and check as below.
4. Look through the new client's uses of `getDeltaMovement` for what it does with the motion of
   mobs, and bring `by_kind` in `src/game/mob/felt.rs` up to date. (A kind that is not listed
   there is told everything, so a new mob is right without it.)

## Checking

- `tour.py` is a bot that shows itself everything in the game: all blocks, items, mobs, sounds,
  particles, screens, texts. The recording has every kind of packet.
- `cargo test turn_recordings -- --ignored` turns the recording into the packets of every
  version (its comment tells the settings).
- `Decode.java` reads those with the old game's own code (its client jar), and says which packets
  it refuses:

  ```sh
  libs=/tmp/v/26.2/client.jar:$(ls /tmp/v/26.2/lib/*.jar | tr '\n' ':')
  javac -d /tmp/dec -cp "$libs" tools/older/Decode.java
  java -Xmx2g -cp "/tmp/dec:$libs" Decode /tmp/turned/776.bin
  ```

  `DecodeOld.java` does the same for the versions before 1.20.5, and also asks every item for
  its tooltip. The clients before 26.1 have no names of their own: give theirs back to
  `client.jar` first, the way `prepare.sh` does it for the server (with `client_mappings`).
- A packet whose numbers changed places or meaning, and not its length, reads well and is wrong
  all the same. `values.py` finds those: with the word `values` both decoders print the plain
  values of every packet (compile `Values.java` with them), and it holds those of an old game
  against those of the newest, which reads the recording as it is:

  ```sh
  java -cp "/tmp/dec:$libs" Decode /tmp/turned/776.bin values > /tmp/turned/776.txt
  python3 -I tools/older/values.py /tmp/turned 779 776
  ```

  Each kind of difference comes once. Most are right (a field that is new, an angle in fewer
  steps); look at each that you cannot explain.
- `tools/java_client/` runs the real game of any version without a screen, joins a server with
  it and plays with mouse and keys (`play.sh`).
