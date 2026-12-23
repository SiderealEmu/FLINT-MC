# Joining from a console

Minecraft on Xbox, PlayStation and Nintendo Switch has no button to add a server by its address.
There are still two ways to join a Flint server from one.

- **On the same network as the server:** open Minecraft and look for the server under LAN games.
  There is nothing to install.
- **From anywhere else:** use a small helper on your home network. It shows the server to the
  console as a LAN game. When you join, it sends the console on to the real server, and you play
  with your own account.

You need the online subscription your console asks for in multiplayer games.

## Helpers for players

These are made by other people, not by the Flint project.

### BedrockTogether (phone app)

The easiest choice for most players. [BedrockTogether](https://bedrocktogether.net/) runs on
iPhone, iPad and Android, and lists Xbox, PlayStation and Switch. It is free with ads, or a
one-time payment without them.

1. Connect the phone and the console to the same Wi-Fi, and turn off any VPN on the phone.
2. Enter the server's address and port (19132 unless the server's owner says otherwise), and
   start it.
3. Open Minecraft on the console, and join the server under LAN games.
4. Keep the app open on the phone's screen until you are in the server.

> [!WARNING]
> Use the app's LAN way, not its "Friends" way on Android. That one signs in to Xbox Live with a
> Microsoft account in place of the game, and the app's makers warn that the account can be
> banned.

### NetherNetProxy (computer or Raspberry Pi)

For a machine at home that is always on. [NetherNetProxy](https://github.com/FlowLabsWorks/NetherNetProxy)
is free, open source and has no ads, but it is used from the command line. Its makers tested it
with an Xbox, not with PlayStation or Switch.

Put this in its `config.json`:

```json
{
  "worlds": [
    { "name": "flint", "host": "play.example.com", "port": 19132, "https": true }
  ]
}
```

`nethernet-proxy -check` then tells you whether it can reach the server. It uses UDP port 7551, as
Flint's own LAN list does, so run it on another machine than a Flint server.

## For server owners

### Open the port

Forward port 19132 for **both TCP and UDP**. The console talks to the server directly, the
helper only shows it the way.

### Get a certificate

Give the server a domain name and a certificate for it. An Xbox on Bedrock 26.70 was reported to
join servers on the internet over HTTPS only, and other consoles try HTTPS first. A free
certificate from [Let's Encrypt](https://letsencrypt.org/) will do. One you signed yourself will not.

1. Point a domain name, like `play.example.com`, at the server.
2. Get a certificate for that name, for example with
   [certbot](https://certbot.eff.org/): `certbot certonly --standalone -d play.example.com`
   (this needs port 80 to be reachable while it runs).
3. Put its two files in `flint.toml` and restart Flint:

   ```toml
   [bedrock]
   tls_cert = "/etc/letsencrypt/live/play.example.com/fullchain.pem"
   tls_key = "/etc/letsencrypt/live/play.example.com/privkey.pem"
   ```

4. Check it: `https://play.example.com:19132/v1/join` in a web browser should show the server's
   name and version, without a warning.

Flint must be allowed to read both files; certbot lets only the administrator read them at
first. When the certificate is renewed, Flint notices within a minute and uses the new one,
without a restart. Players who join by address on a phone or PC can go on as before.

Players have to type the domain name, not the IP address, or the certificate does not count.

### Keep port 443 out of the way

Consoles also try port 443 of the same name. If a website answers there, or a firewall
swallows the request without an answer, the console can give up. Use a name of its own for the
server, and let port 443 refuse connections.

## If it does not work

| What you see | What to check |
| --- | --- |
| The server is not in the list | The phone or computer and the console must be on the same network. Guest Wi-Fi and "AP isolation" in the router keep them apart. Only one program on a machine can use UDP port 7551. |
| It is in the list, but joining fails | The certificate (see the check above), port 19132 for both TCP and UDP, and port 443. |
| A message about versions | The console and the server must be on the same Minecraft version. After an update, servers can need a few days. |

## What was tested

Joining Flint over HTTPS with a certificate was tested with a scripted Bedrock client, not
with a real console, and not together with these helpers. If something here does not work for
you, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues).
