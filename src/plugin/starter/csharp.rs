//! `flint --new-plugin <folder> csharp`: what the folder of a plugin in C# has.

use super::{SDK, pages, text, type_name};
use std::io::Read;

/// The files of `plugin-sdk/csharp`, by their names there.
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../plugin-sdk/csharp/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files! {
    ".gitignore"
    "Flint.Plugin.targets"
    "dotnet.txt"
    "sdk/Building.cs"
    "sdk/Command.cs"
    "sdk/Data.cs"
    "sdk/Entry.cs"
    "sdk/Event.cs"
    "sdk/Flint.Plugin.csproj"
    "sdk/Host.cs"
    "sdk/ILLink.Descriptors.xml"
    "sdk/Land.cs"
    "sdk/Plugin.cs"
    "sdk/Settings.cs"
    "sdk/Waiting.cs"
    "sdk/World.cs"
    "tool/Abi.cs"
    "tool/Api.cs"
    "tool/Fit.cs"
    "tool/Flint.Plugin.Tool.csproj"
    "tool/Generate.cs"
    "tool/Module.cs"
    "tool/Names.cs"
    "tool/Program.cs"
};
const PAGE: &str = include_str!("../../../plugin-sdk/csharp/README.md");

/// .NET's runtime with what is between it and a server, packed: what `plugin-sdk/csharp/runner/build.sh` makes before Flint is
/// built (build.rs). Every plugin in C# is a copy of it. Empty in a Flint that was built without it.
static RUNNER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/runner.wasm.gz"));

/// The example the first code is taken from. (It is built with every change of Flint, so this cannot grow stale.)
const HELLO: &str = include_str!("../../../plugin-sdk/csharp/examples/hello-csharp/HelloPlugin.cs");
const HELLO_PROJECT: &str = include_str!("../../../plugin-sdk/csharp/examples/hello-csharp/hello-csharp.csproj");
const HELLO_TESTS: &str = include_str!("../../../plugin-sdk/csharp/examples/hello-csharp/tests/hello.test");

/// The files of the SDK's copy.
pub fn sdk() -> Vec<(String, String)> {
    let mut all = pages("csharp", PAGE);
    all.extend(FILES.iter().map(|&(name, t)| (name.to_string(), text(t))));
    all.into_iter().map(|(name, text)| (format!("{SDK}/{name}"), text)).collect()
}

/// The runtime, which goes there too.
pub fn runner() -> Result<(String, Vec<u8>), String> {
    if RUNNER.is_empty() {
        return Err("this Flint was built without what plugins in C# need (`bash plugin-sdk/csharp/runner/build.sh` makes it, before Flint is built)".into());
    }
    let mut wasm = Vec::new();
    flate2::read::GzDecoder::new(RUNNER).read_to_end(&mut wasm).map_err(|e| format!("what plugins in C# need is damaged: {e}"))?;
    Ok((format!("{SDK}/runner.wasm"), wasm))
}

/// The plugin's own files.
pub fn plugin(id: &str) -> Vec<(String, String)> {
    let class = type_name(id);
    let title: Vec<String> = id.split(['-', '_']).filter(|w| !w.is_empty()).map(|w| w[..1].to_uppercase() + &w[1..]).collect();
    let project = text(HELLO_PROJECT).replace("../../Flint.Plugin.targets", &format!("{SDK}/Flint.Plugin.targets")).replace("Hello C#", &title.join(" "));
    [
        (format!("{class}.cs"), text(HELLO).replace("HelloPlugin", &class)),
        (format!("{id}.csproj"), project),
        ("tests/hello.test".into(), text(HELLO_TESTS)),
        (".gitignore".into(), "bin/\nobj/\n".into()),
    ]
    .into()
}
