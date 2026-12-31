//! `flint --new-plugin <folder> js` and `ts`: what the folder of a plugin in JavaScript or TypeScript has.

use super::{SDK, pages, text};

/// The files of `plugin-sdk/js`, by their names there.
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../plugin-sdk/js/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files! {
    "files.d.ts"
    "flint-plugin.mjs"
    "lib/build.mjs"
    "lib/generate.mjs"
    "lib/wit.mjs"
    "package.json"
    "sdk/area.js"
    "sdk/ask.js"
    "sdk/asked.js"
    "sdk/building.js"
    "sdk/commands.js"
    "sdk/convert.js"
    "sdk/cooldown.js"
    "sdk/data.js"
    "sdk/forms.js"
    "sdk/globals.js"
    "sdk/index.js"
    "sdk/jobs.js"
    "sdk/land.js"
    "sdk/lines.js"
    "sdk/menus.js"
    "sdk/names.js"
    "sdk/own.js"
    "sdk/parts.js"
    "sdk/people.js"
    "sdk/places.js"
    "sdk/promise.js"
    "sdk/recipes.js"
    "sdk/run.js"
    "sdk/server.js"
    "sdk/settings.js"
    "sdk/shapes.js"
    "sdk/spots.js"
    "sdk/standing.js"
    "sdk/table.js"
    "sdk/text.js"
    "sdk/time.js"
    "sdk/types.d.ts"
    "sdk/waiting.js"
    "sdk/web.js"
    "sdk/whole.js"
    "sdk/words.js"
    "starter/hello.test"
    "starter/jsconfig.json"
    "starter/package.json"
    "starter/plugin.js"
};
const PAGE: &str = include_str!("../../../plugin-sdk/js/README.md");

/// The files of the SDK's copy.
pub fn sdk() -> Vec<(String, String)> {
    let mut all = pages("js", PAGE);
    all.extend(FILES.iter().map(|&(name, t)| (name.to_string(), text(t))));
    all.push((".gitignore".into(), "node_modules/\n/flint-plugin.d.ts\n".into()));
    all.into_iter().map(|(name, text)| (format!("{SDK}/{name}"), text)).collect()
}

/// The plugin's own files.
pub fn plugin(id: &str, typescript: bool) -> Vec<(String, String)> {
    let starter = |name: &str| FILES.iter().find(|f| f.0.strip_prefix("starter/") == Some(name)).map(|f| text(f.1)).unwrap_or_default();
    let project = starter("package.json").replace("my-plugin", id);
    let config = starter("jsconfig.json");
    let (code, project, config_name, config) = if typescript {
        (
            "plugin.ts",
            project.replace("plugin.js", "plugin.ts"),
            "tsconfig.json",
            config.replace("    \"checkJs\": true,\n", "").replace("\"*.js\"", "\"*.ts\""),
        )
    } else {
        ("plugin.js", project, "jsconfig.json", config)
    };
    [
        (code, starter("plugin.js")),
        ("package.json", project),
        (config_name, config),
        ("tests/hello.test", starter("hello.test")),
        (".gitignore", "node_modules/\n*.wasm\n".into()),
    ]
    .map(|(name, text)| (name.to_string(), text))
    .into()
}
