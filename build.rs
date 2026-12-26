//! Takes what Flint runs scripts with into it: plugins that are one file of JavaScript (see
//! src/plugin/scripts.rs). `npm run scripts` in plugin-sdk/js makes it. A Flint that is built
//! without it does everything else, and says what is missing when it finds a script.

use std::path::Path;

fn main() {
    let folder = Path::new("plugin-sdk/js/build");
    // (The folder is always there, so nothing is built again while the file is not.)
    println!("cargo::rerun-if-changed={}", folder.display());
    let out = std::env::var_os("OUT_DIR").expect("cargo says where to write");
    for file in ["scripts.wasm.gz", "scripts.d.ts.gz"] {
        let made = std::fs::read(folder.join(file)).unwrap_or_default();
        std::fs::write(Path::new(&out).join(file), made).expect("what runs scripts cannot be written");
    }
}
