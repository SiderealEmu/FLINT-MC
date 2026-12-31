//! Takes into Flint what is made of other languages before it is built. A Flint that is built without
//! one of them does everything else, and says what is missing when it would need it.
//!
//! - What runs scripts, plugins that are one file of JavaScript (see src/plugin/scripts.rs):
//!   `npm run scripts` in plugin-sdk/js makes it.
//! - .NET's runtime for `flint --new-plugin <folder> csharp` (see src/plugin/starter/csharp.rs):
//!   `bash plugin-sdk/csharp/runner/build.sh` makes it.

use std::path::Path;

const MADE: [(&str, &[&str]); 2] = [("plugin-sdk/js/build", &["scripts.wasm.gz", "scripts.d.ts.gz"]), ("plugin-sdk/csharp/build", &["runner.wasm.gz"])];

fn main() {
    let out = std::env::var_os("OUT_DIR").expect("cargo says where to write");
    for (folder, files) in MADE {
        // (The folder is always there, so nothing is built again while the files are not.)
        println!("cargo::rerun-if-changed={folder}");
        for file in files {
            let made = std::fs::read(Path::new(folder).join(file)).unwrap_or_default();
            std::fs::write(Path::new(&out).join(file), made).unwrap_or_else(|e| panic!("{file} cannot be written: {e}"));
        }
    }
}
