//! `flint --new-plugin <name>.js` (or `.ts`): a script, a plugin that needs no building (see `scripts.rs`), and what
//! editors go by, beside it.

use super::{API_VERSION, text};
use crate::plugin::scripts;
use std::path::Path;

const CODE: &str = include_str!("../../../plugin-sdk/js/scripts/starter.js");
const TESTS: &str = include_str!("../../../plugin-sdk/js/starter/hello.test");
const CONFIG: &str = include_str!("../../../plugin-sdk/js/scripts/jsconfig.json");
/// What stands in a config from before there were scripts in TypeScript.
const ONLY_JS: &str = r#""include": ["*.js", "*/**/*.js", "flint-plugin.d.ts"]"#;
/// The types of what scripts can use. (What was there of an older Flint is renewed.)
const TYPES: &str = "flint-plugin.d.ts";

/// Make the script in this file, or only renew what is beside it if it is there. Says what was done.
pub fn make(file: &Path) -> Result<String, String> {
    let id = scripts::id_of(file)?;
    let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
    let own = folder.join(&id);
    let write = |path: &Path, text: String| {
        let made = path.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(path, text));
        made.map_err(|e| format!("cannot write {}: {e}", path.display()))
    };
    let new = !file.exists();
    if new {
        let ending = file.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
        write(file, text(CODE).replace("my-plugin.js", &format!("my-plugin.{ending}")).replace("my-plugin", &id))?;
        if !own.exists() {
            write(&own.join(format!("tests/{id}.test")), text(TESTS))?;
        }
    }
    let types = scripts::types();
    if let Some(types) = &types {
        write(&folder.join(TYPES), types.clone())?;
        let config = folder.join("jsconfig.json");
        let before = std::fs::read_to_string(&config).ok();
        if before.as_ref().is_none_or(|c| c.contains(ONLY_JS)) {
            write(&config, text(CONFIG))?;
        }
    }
    let (shown, tests) = (file.display(), own.join("tests"));
    let editors = types.map_or(String::new(), |_| format!(" Editors such as VS Code complete what it can use, by {TYPES} (plugin API {API_VERSION})."));
    Ok(match new {
        true => format!(
            "{shown} is a plugin now. It says hello. In the server's plugins folder it runs as it is: type /plugins reload changed\n\
             after every change.{editors} Its tests are in {}, and this plays them:\n  flint --test-plugin {shown}",
            tests.display()
        ),
        false => format!("{shown} is there already and was not changed.{editors}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_script_is_begun_and_its_types_renewed() {
        let dir = std::env::temp_dir().join(format!("flint-tests-starter-script-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap_or_default();
        let shop = dir.join("my-shop.js");
        let said = make(&shop).unwrap();
        assert!(said.contains("--test-plugin") && read("my-shop.js").contains("my-shop/tests") && read("my-shop/tests/my-shop.test").contains("/hello"));
        // Once more: the script stays as it is.
        std::fs::write(&shop, "mine").unwrap();
        std::fs::write(dir.join(TYPES), "old").unwrap();
        assert!(make(&shop).unwrap().contains("not changed"));
        assert_eq!(read("my-shop.js"), "mine");
        if crate::plugin::scripts_run_here() {
            let types = read(TYPES);
            assert!(types.contains("declare const server: typeof") && types.contains("declare module '*.png'") && read("jsconfig.json").contains("checkJs"));
        }
        // In TypeScript just as well, also beside one that was begun before that was possible.
        std::fs::write(dir.join("jsconfig.json"), format!("{{ {ONLY_JS} }}")).unwrap();
        make(&dir.join("typed.ts")).unwrap();
        assert!(read("typed.ts").contains("--test-plugin typed.ts`") && read("typed/tests/typed.test").contains("/hello"));
        assert_eq!(read("jsconfig.json").contains("\"*.ts\""), crate::plugin::scripts_run_here());
        assert!(make(&dir.join("My Shop.js")).unwrap_err().contains("lowercase"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
