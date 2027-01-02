# Flint's copy of sctp-proto

This is [sctp-proto](https://github.com/algesten/sctp-proto) 0.10.9 (MIT or Apache-2.0, see the
license files here, which go for Flint's changes too) with another way of sending. Bedrock's NetherNet carries all game traffic
over one SCTP connection, so what SCTP does with a lost packet is what a player on Wi-Fi feels.
`[patch.crates-io]` in Flint's `Cargo.toml` puts it in the place of the published one.

## What is different

The bytes on the wire are ordinary SCTP; only when what is sent has changed.

- **How fast to send** (`src/association/path.rs`). The original follows RFC 9260: every lost
  packet halves the window, which then grows by a packet a round trip. A line that loses 1% without
  being full gets a few percent of its speed that way. Here the sender measures how fast data
  arrives and how long an empty line takes (the model of BBR), and only heavy loss (over 10% of
  a round trip) slows it down.
- **Pacing.** Packets go out evenly, in groups worth 4 ms, not a whole window at once.
- **What counts as lost** (`Association::detect_losses`). A packet is lost when one sent
  sufficiently later has arrived (RACK, RFC 8985). The original waits for three later packets, and
  can find a packet lost a second time only by a timeout of a second or more.
- **After a timeout** the window opens again as soon as acknowledgements come, and packets
  that were not lost after all are not sent twice.
- **Timeouts.** At least 400 ms (was 1 s), and 1 s before anything was measured (was 3 s), as
  in Chrome's dcSCTP.
- **Few packets under way.** Lost packets are found by later ones that arrive; where there are none, only
  the timeout is left, and the original doubles it each time. With less than four packets' worth under way
  the first six timeouts are equally long here (Linux's `tcp_thin_linear_timeouts`), and so are the first two of the
  setup (INIT and COOKIE ECHO), which wait half a second. The cookie's way there and back is
  the first measured round trip, so that the first data does not wait a whole second. Twelve questions and
  answers over a line that loses 10% in pairs (`lost_words_are_soon_said_again`): 2.2 s on average
  instead of 3.1, 7.0 s instead of 18.9 in the slowest hundredth.
- **Acknowledgements** travel in the packet of the next message (RFC 9260 asks for it, dcSCTP does
  it; the original sends each in a packet of its own). Up to one packet's worth of small messages
  waits for that, at most 200 ms; the original answers every second message, however small.
  Between two who talk 20 times a second, a third of the packets is gone.
- **`Stream::buffered_amount`** is what has not been sent yet, as WebRTC defines it. The original
  adds what is under way.

- **A quiet line** says nothing about its speed: what was sent when there was little to send never
  lowers the measured speed (`Path::limited`). Otherwise a lone message, acknowledged after 200 ms,
  makes a good line look like one of a few hundred bytes a second.

- **The start.** 32 packets go out before anything is known of the line, as in Chrome's QUIC (the
  original and dcSCTP: 10), evenly over the first third of a round trip. The first windowful always
  doubles the window: when its first packets are acknowledged, the measured speed is still that of
  the few small messages before it (a login), and that held the window back for a whole round trip.

- **Coming back** (`src/association/known.rs`, `Path::resume`; Careful Resume, RFC 9959). An association that
  begins inside `with_known(..)` is told what the line to its peer carried the last time, and keeps that up to date.
  Once a few words have been there and back, and took between half and ten times as long as then, the window opens
  to half of what the line held (at most 1 MB), sent no faster than it carried. Heavy loss ends that like any start. What is
  known is taken away while it is relied on, so that two who come at once along one line do not both do it, and it is
  put back when all of it has arrived. A short visit never fills a far line: it counts how closely the packets
  of a round trip came one after the other (`Path::measure_stretch`).

- **How the line is now** (`Known::round_trip`): the shortest round trip of the last five seconds, for
  whoever wants to tell a slow line from a game that answers late.

- **Queues that ran empty** give back the room they grew to (`ROOM_KEPT`). The original keeps it
  for the life of the connection: after a join some 400 KB for each player.

The first 2 MB over 50 Mbit/s and 250 ms take 1.5 s on the first visit and 0.9 s on the next, with 2% lost 2.0 and 1.4. If
the line has become ten or a hundred times slower since, up to 0.1 s is lost, if it is another one nothing.

`tests/bad_lines.rs` sends 6 MB over simulated lines. Seconds, the original and this one:

| line | original | here |
|---|---:|---:|
| 50 Mbit/s, 30 ms | 1.2 | 1.1 |
| 4 Mbit/s, 50 ms | 13.3 | 13.4 |
| 50 Mbit/s, 250 ms | 7.0 | 2.5 |
| 50 Mbit/s, 40 ms, 1% lost | 14.7 | 1.2 |
| 20 Mbit/s, 80 ms, 2% lost in pairs | 30.6 | 2.8 |
| 20 Mbit/s, 80 ms, 8% lost | over 120 | 3.2 |
| 50 Mbit/s, 30 ms, nothing gets through for 1.5 s | 5.8 | 4.1 |

Changed files: `association/{known,mod,path,stream,timer}.rs`, `chunk/chunk_payload_data.rs`,
`config.rs`, `queue/{outbound,payload,pending}_queue.rs`, and the tests that expected the old window,
timeouts, acknowledgements or buffered amount
(`tests/partial_reliability.rs` sends 60,000 bytes where it sent 24,000: more than the first window).
`doc/`, `deny.toml` and `.github/` are left out.

## Tests

    cargo test --locked --manifest-path vendor/sctp-proto/Cargo.toml
    cargo test --release --manifest-path vendor/sctp-proto/Cargo.toml --test bad_lines -- --nocapture

CI runs the first one. `tools/link_bench.py` measures the whole server over such lines.

## Taking a newer version

`str0m` decides which version is needed. Diff this folder against the published 0.10.9 (cargo
keeps it in `~/.cargo/registry/src`), copy the new version here and apply that diff. When `str0m`
asks for a version that this copy does not satisfy, cargo warns that the patch is unused and
takes the published one.
