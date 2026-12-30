# Joining From a Console

Xbox, PlayStation, and Nintendo Switch don't include a built-in "Add Server" button for custom IP addresses. There are two ways to connect to a Flint server from a console:

- **Same local network (LAN):** Open Minecraft and select the server under **LAN Games** — nothing extra required.
- **Over the internet:** Run a lightweight LAN-broadcast helper on a phone or computer on your home network. It advertises your remote Flint server as a local LAN game, then hands the console directly off to the real server using your normal console account.

*(Standard console multiplayer subscriptions — Xbox Game Pass / PS Plus / Nintendo Switch Online — are still required by the console.)*

## Player Helper Apps (Third-Party)

### BedrockTogether (Phone / Tablet)

Simplest option for most players. [BedrockTogether](https://bedrocktogether.net/) runs on iOS and Android and supports Xbox, PlayStation, and Switch (free with ads, or one-time ad removal).

1. Connect your phone and console to the same Wi-Fi (disable any VPN on the phone).
2. Enter the server's domain/address and port (`19132` by default) and start the relay.
3. Open Minecraft on your console and join under **LAN Games** (keep the app open until you load in).

> [!WARNING]
> Always use the app's **LAN** mode, not the Android "Friends" mode (which signs into Xbox Live on your behalf and carries a Microsoft account ban risk).

### NetherNetProxy (Always-On PC / Raspberry Pi)

[NetherNetProxy](https://github.com/FlowLabsWorks/NetherNetProxy) is a free, open-source CLI tool tested on Xbox. Create a `config.json`:

```json
{
  "worlds": [
    { "name": "flint", "host": "play.example.com", "port": 19132, "https": true }
  ]
}
```

Verify connectivity with `nethernet-proxy -check`. Because it binds UDP port `7551` (same as Bedrock LAN discovery), run it on a different machine than a local Flint server.

## Server Owner Setup (For Internet Consoles)

1. **Port forwarding:** Forward port `19132` for **both TCP and UDP**. The console talks directly to your server once redirected.
2. **Domain + trusted TLS certificate:** Xbox (Bedrock 1.26.70+) requires HTTPS for internet servers, and other consoles try HTTPS first. Self-signed certs won't work — use a free [Let's Encrypt](https://letsencrypt.org/) certificate:
   - Point a domain (e.g., `play.example.com`) at your server.
   - Issue a certificate (e.g., `certbot certonly --standalone -d play.example.com`, requiring port 80 briefly).
   - Configure `flint.toml` and restart:

     ```toml
     [bedrock]
     tls_cert = "/etc/letsencrypt/live/play.example.com/fullchain.pem"
     tls_key = "/etc/letsencrypt/live/play.example.com/privkey.pem"
     ```

   - Ensure Flint's user can read both files. Flint checks for renewed certificates automatically every minute without restarting.
   - Test in a browser: `https://play.example.com:19132/v1/join` should return server info with no TLS warning. Players must enter the **domain name**, not the raw IP.
3. **Leave port 443 closed on that hostname:** Consoles also probe port 443; if an unrelated website responds or a firewall silently drops packets on 443, the console may fail. Use a dedicated subdomain and let port 443 refuse connections cleanly.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| Server doesn't appear under LAN Games | Phone/PC and console must be on the same subnet (disable guest Wi-Fi / AP isolation). Only one process can bind UDP `7551`. |
| Appears in list, fails to join | Verify TLS cert (`https://...:19132/v1/join`), TCP+UDP `19132` forwarding, and port `443` refusal. |
| Version mismatch | Console and Flint must run the same Bedrock version. |

## Testing Status

HTTPS NetherNet signaling has been verified with automated Bedrock clients, not yet end-to-end with a real console through BedrockTogether or NetherNetProxy. If you run into trouble, please [open an issue](https://github.com/SiderealEmu/FLINT-MC/issues).
