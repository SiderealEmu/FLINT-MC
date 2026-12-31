# Third-party notices

Flint's own code is under the GNU Affero General Public License, version 3, and parts of it under
MIT or Apache-2.0: see [LICENSING.md](LICENSING.md). Some generated data files are derived from the
projects below, which are under the MIT license.

The servers on the Releases page also contain the Rust libraries Flint is built with. The copy
of this file next to them lists every one with its license text
(made by `.github/scripts/library_licenses.py`).

Mojang's own game files (structure templates, the vanilla data pack, language files) are not
part of this repository: Flint reads them from Mojang's official server jar at first start.
The same goes for the pictures, sounds and Bedrock pack definitions its resource packs are made
from, which come from Mojang's own servers and https://github.com/Mojang/bedrock-samples.
Minecraft is a trademark of Mojang Studios; Flint is not affiliated with Mojang or Microsoft.

## GeyserMC/mappings

Java-to-Bedrock item ids (`src/data/items_gen.rs`), https://github.com/GeyserMC/mappings

```
The MIT License

Copyright (c) 2019-2026 GeyserMC. http://geysermc.org

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## GeyserMC/Geyser and GeyserMC/global_api

The standard Bedrock player models Java skins are shown with
(`src/assets/bedrock_player_geometry.json`, after Geyser's `geo.json`), and the approach to
flattening Bedrock skin models onto the Java layout (`src/skin/flatten.rs`, written for Flint
after reading global_api's skin converter). https://github.com/GeyserMC/Geyser and
https://github.com/GeyserMC/global_api, both under the MIT license above (copyright GeyserMC).

## df-mc/dragonfly

The Bedrock item table (`src/assets/bedrock_item_registry.bin`), the Bedrock creative
inventory layout (`src/assets/bedrock_creative.bin`) and the Bedrock block collision shapes
(`src/assets/bedrock_voxel_shapes.bin`), https://github.com/df-mc/dragonfly

```
MIT License

Copyright (c) 2019 Dragonfly Tech

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## PrismarineJS/minecraft-data

Bedrock block states and the Java-to-Bedrock block map (`src/assets/java_to_bedrock_blocks.bin`),
https://github.com/PrismarineJS/minecraft-data. Its package metadata declares the MIT license;
copyright the PrismarineJS contributors. The MIT license text:

```
MIT License

Copyright (c) PrismarineJS contributors

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

## What runs scripts

Servers contain what runs plugins that are one file of JavaScript or TypeScript (`src/plugin/scripts.rs`), which is made from these. None
of their files are in this repository.

- QuickJS-ng, the engine, https://github.com/quickjs-ng/quickjs, with rquickjs around it, https://github.com/DelSkayn/rquickjs
- acorn, which reads scripts, https://github.com/acornjs/acorn
- sucrase, which takes the types out of TypeScript, https://github.com/alangpierce/sucrase, and what it needs: lines-and-columns,
  https://github.com/eventualbuddha/lines-and-columns, gen-mapping, trace-mapping, sourcemap-codec and resolve-uri,
  https://github.com/jridgewell/sourcemaps, and ts-interface-checker, https://github.com/gristlabs/ts-interface-checker, the
  last one under the Apache License, version 2.0 ([its text](../plugin-sdk/LICENSE-APACHE))
- componentize-qjs, which makes a WebAssembly component of all that, https://github.com/andreiltd/componentize-qjs, under
  the Apache License, version 2.0 ([its text](../plugin-sdk/LICENSE-APACHE))

```
The MIT License (MIT)

Copyright (c) 2017-2026 Fabrice Bellard
Copyright (c) 2017-2024 Charlie Gordon
Copyright (c) 2023-2026 Ben Noordhuis
Copyright (c) 2023-2026 Saúl Ibarra Corretgé
(QuickJS-ng)

Copyright (c) 2020 Mees Delzenne
Copyright (c) 2025 Rquickjs Contributors
(rquickjs)

Copyright (C) 2012-2022 by various contributors (see AUTHORS)
(acorn)

Copyright (c) 2012-2018 various contributors (see AUTHORS)
(sucrase)

Copyright (c) 2015 Brian Donovan
(lines-and-columns)

Copyright 2019-2024 Justin Ridgewell
(gen-mapping, trace-mapping, sourcemap-codec, resolve-uri)

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in
all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN
THE SOFTWARE.
```

## What plugins in C# run on

Servers contain .NET's runtime for WebAssembly, which `flint --new-plugin <folder> csharp` puts beside the plugin, and every
plugin that is built there contains it, too. None of its files are in this repository.

- .NET with Mono, https://github.com/dotnet/runtime. What is in it of others, and under which terms, is in
  [.NET's own list](https://github.com/dotnet/runtime/blob/v10.0.16/THIRD-PARTY-NOTICES.TXT).

```
The MIT License (MIT)

Copyright (c) .NET Foundation and Contributors

All rights reserved.

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```
