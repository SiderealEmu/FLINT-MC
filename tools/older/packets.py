#!/usr/bin/env python3
"""Writes DIR/VERSION/packets.txt for versions up to 1.20.6, whose reports do not list the
packets, from their decompiled classes: packets.py DIR VERSION"""

import pathlib
import re
import sys

STATES = {"handshake": "handshake/HandshakeProtocols", "status": "status/StatusProtocols", "login": "login/LoginProtocols", "configuration": "configuration/ConfigurationProtocols", "play": "game/GameProtocols"}
OTHER = {"bundle": "bundle_delimiter", "client_intention": "intention"}


def snake(cls):
    s = re.sub(r"(Clientbound|Serverbound)", "", cls).replace("Packet", "").replace("$", ".").replace(".", "_")
    s = re.sub(r"(?<!^)(?=[A-Z])", "_", s).lower().replace("__", "_")
    return OTHER.get(s, s)


src = pathlib.Path(sys.argv[1]) / sys.argv[2] / "src/net/minecraft/network"
out = []
if (src / "protocol/game/GameProtocols.java").exists():
    for state, file in STATES.items():
        for m in re.finditer(r"(?:addPacket|withBundlePacket)\(\s*\w+\.(CLIENTBOUND|SERVERBOUND|CLIENT)_(\w+)", (src / f"protocol/{file}.java").read_text()):
            name = m[2].lower()
            out.append((state, "serverbound" if m[1] == "CLIENT" else m[1].lower(), OTHER.get(name, name)))
else:
    s = (src / "ConnectionProtocol.java").read_text()
    s = s[s.index("enum ConnectionProtocol"):]
    states = [(m.start(), m[1].lower()) for m in re.finditer(r"^   (HANDSHAKING|PLAY|STATUS|LOGIN|CONFIGURATION)\(", s, re.M)]
    for m in re.finditer(r"(addPacket|withBundlePacket)\(\s*([\w.]*(?:bound|Intention)[\w.]*)\.class|PacketFlow\.(CLIENTBOUND|SERVERBOUND)", s):
        if m[3]:
            side = m[3].lower()
        else:
            out.append(([n for at, n in states if at < m.start()][-1].replace("handshaking", "handshake"), side, snake(m[2])))
(src.parents[3] / "packets.txt").write_text("".join(" ".join(p) + "\n" for p in out))
