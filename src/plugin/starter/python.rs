//! `flint --new-plugin <folder> python`: what the folder of a plugin in Python has.

use super::{SDK, pages, text};

/// The files of `plugin-sdk/python`, by their names there.
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../plugin-sdk/python/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files! {
    ".gitignore"
    "flint_plugin/__init__.py"
    "flint_plugin/_about.py"
    "flint_plugin/_area.py"
    "flint_plugin/_building.py"
    "flint_plugin/_commands.py"
    "flint_plugin/_convert.py"
    "flint_plugin/_cooldown.py"
    "flint_plugin/_data.py"
    "flint_plugin/_jobs.py"
    "flint_plugin/_keep.py"
    "flint_plugin/_land.py"
    "flint_plugin/_lines.py"
    "flint_plugin/_loop.py"
    "flint_plugin/_meant.py"
    "flint_plugin/_menus.py"
    "flint_plugin/_run.py"
    "flint_plugin/_spots.py"
    "flint_plugin/_settings.py"
    "flint_plugin/_own.py"
    "flint_plugin/_parts.py"
    "flint_plugin/_people.py"
    "flint_plugin/_shapes.py"
    "flint_plugin/_standing.py"
    "flint_plugin/_time.py"
    "flint_plugin/_words.py"
    "flint_plugin/on.py"
    "flint_plugin/py.typed"
    "flint_plugin/server.py"
    "flint_plugin/types.py"
    "flint_plugin_build/__init__.py"
    "flint_plugin_build/__main__.py"
    "flint_plugin_build/build.py"
    "flint_plugin_build/generate.py"
    "flint_plugin_build/reads.py"
    "flint_plugin_build/starter/hello.test"
    "flint_plugin_build/starter/plugin.py"
    "flint_plugin_build/starter/pyproject.toml"
    "flint_plugin_build/wit.py"
    "pyproject.toml"
    "setup.py"
};
const PAGE: &str = include_str!("../../../plugin-sdk/python/README.md");

/// The files of the SDK's copy.
pub fn sdk() -> Vec<(String, String)> {
    let mut all = pages("python", PAGE);
    all.extend(FILES.iter().map(|&(name, t)| (name.to_string(), text(t))));
    all.into_iter().map(|(name, text)| (format!("{SDK}/{name}"), text)).collect()
}

/// The plugin's own files.
pub fn plugin(id: &str) -> Vec<(String, String)> {
    let starter = |name: &str| FILES.iter().find(|f| f.0.ends_with(&format!("/starter/{name}"))).map(|f| text(f.1)).unwrap_or_default();
    [
        ("plugin.py", starter("plugin.py")),
        ("pyproject.toml", starter("pyproject.toml").replace("my-plugin", id)),
        ("tests/hello.test", starter("hello.test")),
        (".gitignore", "__pycache__/\n.venv/\n*.wasm\n".into()),
    ]
    .map(|(name, text)| (name.to_string(), text))
    .into()
}
