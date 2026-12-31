# Licensing

Flint is free and open source software. Copyright (c) 2026 SiderealEmu and the Flint contributors.

| Part | License |
| --- | --- |
| The server and everything else that is not named below | [GNU Affero General Public License, version 3 only](../LICENSE) (`AGPL-3.0-only`), with the additional permission below |
| [`plugin-sdk/`](../plugin-sdk): the plugin interface (`wit/`), the SDKs and the example plugins | [MIT](../plugin-sdk/LICENSE-MIT) or [Apache 2.0](../plugin-sdk/LICENSE-APACHE), at your choice |
| [`companion/`](../companion): the optional mod for Java players | [MIT](../companion/LICENSE-MIT) or [Apache 2.0](../companion/LICENSE-APACHE), at your choice |
| [`vendor/sctp-proto/`](../vendor/sctp-proto), Flint's changes to it included | [MIT](../vendor/sctp-proto/LICENSE-MIT) or [Apache 2.0](../vendor/sctp-proto/LICENSE-APACHE), at your choice |
| Data made from other projects | Theirs: see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) |

Versions of Flint published before this file was added were under MIT or Apache 2.0 as a whole,
and those versions stay so.

## In short

This is a summary. The license texts are what counts.

- **Running a server:** use Flint for anything, also to earn money. If you run it as it is
  published, there is nothing you have to do.
- **Changing Flint:** if players can join a server that runs your changed version, offer them its
  source code, free of charge (section 13 of the license).
- **Passing Flint on,** changed or not: do it under the same license, with the source code.
- **Writing a plugin:** use any license you like, open or closed, and sell it if you want.

## Additional permission for plugins and for what Flint makes

This is an additional permission under section 7 of the GNU Affero General Public License,
version 3. It applies to all parts of Flint that are under that license.

1. A "plugin" is a program that Flint loads and that works together with Flint through any version
   of the plugin interface in `plugin-sdk/wit`. You may combine Flint with plugins, run the
   combination, let others use it over a network and convey it, whatever license each plugin is
   under. The license of Flint does not extend to a plugin because of that, and a plugin's source
   code is not part of Flint's Corresponding Source.
2. The files Flint writes when it runs, such as worlds, settings, resource packs and the folder
   for a new plugin, are not covered by Flint's license because they contain parts that Flint put
   there. You may use, change and share those parts in any way.

Flint itself, with any changes made to it, stays under the GNU Affero General Public License. This
permission gives no rights to the work of others, such as Mojang's game files or the assets in
somebody's plugin.

## Offering the source of a changed version

Everybody on a Flint server can type `/source`, on Java and on Bedrock. It names Flint, its license
and the address of its source code. The address is `repository` in [`Cargo.toml`](../Cargo.toml).

If you change Flint and let others play on it, publish your source code where players can get it
for free, and put that address there before you build. Keep it up to date with what the server runs.

## Contributing

See [CONTRIBUTING.md](../CONTRIBUTING.md).
