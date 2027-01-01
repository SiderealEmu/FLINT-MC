# Behind Velocity or WaterdogPE

Flint can be one of several servers behind a proxy: [Velocity](https://papermc.io/software/velocity) for Java players, [WaterdogPE](https://github.com/WaterdogPE/WaterdogPE) for Bedrock players. Players arrive with their own account, skin and address, and change servers without reconnecting. Both are off until you turn them on.

## Do you need one? <a id="both-editions"></a>

**If your server is for Java and Bedrock players, we recommend that they join Flint directly.** One Flint server takes both editions on the same world, and nothing below is needed for that. [Updates](live-updates.md) don't disconnect anyone either.

A proxy is for a network of several servers, and each of these two knows one edition only. You can run both in front of the same Flint servers. On each server Java and Bedrock players then still play together, and see each other's skins and chat. But it stays two networks side by side:

- Players join at two addresses, one for each edition.
- Each proxy counts and lists only its own players: the number in the server list, `/glist` or `/wdlist`, and messages or parties across servers leave out the other edition.
- Each has its own list of servers, permissions and plugins. A plugin written for one doesn't run on the other.
- A Java player who changes servers can't take Bedrock friends along, unless something on the Flint servers moves each of them.

With players of one edition only, none of this matters.

## Velocity (Java) <a id="velocity"></a>

In `velocity.toml`:

```toml
online-mode = true
player-info-forwarding-mode = "modern"

[servers]
lobby = "10.0.0.11:25565"
games = "10.0.0.12:25565"
try = ["lobby"]
```

Velocity writes a file `forwarding.secret` at its first start. Put its text into `flint.toml` on every server:

```toml
[proxy]
velocity_secret = "the text of forwarding.secret"
```

Restart Flint. Java players can now only join through Velocity; anyone else is told that the server is part of a network. Every Java version that Flint takes (1.20 and newer) works.

- **Keep `online_mode = true` in `flint.toml`**, the same as Velocity's `online-mode`. Velocity checks the accounts, Flint then doesn't ask Mojang a second time.
- Only `modern` forwarding works. `legacy` and `bungeeguard` don't sign who a player is.
- **Resource packs:** the game downloads the packs of plugins and [looks](java-and-bedrock.md) from Flint itself, which Velocity doesn't pass on. Set `java_pack_address` to an address and port where players reach this server's Java port. Without it only players on the server's own network are offered them. That port may be open to everyone: without the secret nobody can join there.

Coming from Paper: if `config/paper-global.yml` has Velocity turned on, Flint uses its secret the first time it starts in that folder.

## WaterdogPE (Bedrock) <a id="waterdogpe"></a>

In WaterdogPE's `config.yml`:

```yaml
online_mode: true
use_login_extras: true
enable_packs: false
servers:
  lobby:
    address: 10.0.0.11:19132
  games:
    address: 10.0.0.12:19132
```

In `flint.toml` on every server, the address that WaterdogPE connects from:

```toml
[proxy]
waterdog_addresses = "10.0.0.5"
```

Restart Flint. Bedrock players can now only join from that address. Several addresses are separated by commas, and a whole network is written like `10.0.0.0/24`.

- **Keep `online_mode: true` in WaterdogPE.** It alone checks the Xbox accounts. Turned off, anybody can join under any name, operators' names included, and Flint can't tell.
- **`use_login_extras: true`** tells Flint each player's address and that they are signed in. Without it Flint lets nobody in and says so in the log.
- **`enable_packs: false`** lets Flint's resource packs through to the game.
- Run **the same Flint version with the same plugins** on all servers. The game learns of packs, blocks and items once, at the first server it joins.
- A second player on a split screen can't join through the proxy, and the server no longer shows up by itself in the games on your home network.
- If `random_downstream_loopback_address` is on, list `127.0.0.0/8`.

## Keep the servers closed <a id="security"></a>

A server behind a proxy believes what the proxy says about its players, whoever is an operator included. So make sure that nobody else can say it:

- **Velocity** signs every login with the secret. Treat it like a password: don't share it, and make a new one if it got out. Keep the line between Velocity and Flint private too (one machine, a private network or a VPN), because what passes there isn't encrypted.
- **WaterdogPE has no secret.** Flint goes by the address alone, and takes logins only over a connection that proves it. List only the proxy's own address, never a network that others are in, and block the Bedrock port for everyone else in the firewall.
- **Docker and port forwarding** can make every connection look as if it came from one local address, such as `172.17.0.1`. Never list such an address. Check it once: join Flint directly, without the proxy. You should be refused, and the log names the address that you came from.

## Changing servers

Use the proxies' own `/server`, or Flint's `/transfer` with the name that the proxy has for a server in place of an address. The player then changes servers without reconnecting, on both editions:

```text
/transfer games 25565 Alex
```

Give the servers the same names in both proxies and one command does for everybody. Each server has its own world, inventories and operators; changing servers doesn't carry items along.

All settings are in the [configuration reference](technical.md).
