//! `flint --new-plugin <folder> java` and `kotlin`: what the folder of a plugin in one of these has.

use super::{PAGES, SDK, text, type_name};
use crate::plugin::runtime::API;

/// The files of `plugin-sdk/java`, by their names there.
macro_rules! files {
    ($($name:literal)*) => { &[$(($name, include_str!(concat!("../../../plugin-sdk/java/", $name)))),*] };
}

const FILES: &[(&str, &str)] = files! {
    ".gitignore"
    "build.gradle.kts"
    "gradle-plugin/build.gradle.kts"
    "gradle-plugin/src/main/java/flint/gradle/FlintExtension.java"
    "gradle-plugin/src/main/java/flint/gradle/FlintPlugin.java"
    "gradle-plugin/src/main/java/flint/gradle/PluginFileTask.java"
    "sdk/build.gradle.kts"
    "sdk/more/BlockPos.java"
    "sdk/more/CommandSender.java"
    "sdk/more/DbRows.java"
    "sdk/more/Dimension.java"
    "sdk/more/Direction.java"
    "sdk/more/HttpRequest.java"
    "sdk/more/HttpResponse.java"
    "sdk/more/ItemStack.java"
    "sdk/more/Location.java"
    "sdk/more/README.md"
    "sdk/more/Vec3.java"
    "sdk/src/main/java/flint/About.java"
    "sdk/src/main/java/flint/Command.java"
    "sdk/src/main/java/flint/CommandCall.java"
    "sdk/src/main/java/flint/Db.java"
    "sdk/src/main/java/flint/Disk.java"
    "sdk/src/main/java/flint/Files.java"
    "sdk/src/main/java/flint/Forms.java"
    "sdk/src/main/java/flint/HasId.java"
    "sdk/src/main/java/flint/Http.java"
    "sdk/src/main/java/flint/Inner.java"
    "sdk/src/main/java/flint/Jobs.java"
    "sdk/src/main/java/flint/Log.java"
    "sdk/src/main/java/flint/Memory.java"
    "sdk/src/main/java/flint/Pair.java"
    "sdk/src/main/java/flint/Part.java"
    "sdk/src/main/java/flint/Places.java"
    "sdk/src/main/java/flint/Plugin.java"
    "sdk/src/main/java/flint/Resources.java"
    "sdk/src/main/java/flint/Result.java"
    "sdk/src/main/java/flint/ServerError.java"
    "sdk/src/main/java/flint/Settings.java"
    "sdk/src/main/java/flint/Storage.java"
    "sdk/src/main/java/flint/Timers.java"
    "sdk/src/main/java/flint/Trace.java"
    "sdk/src/main/java/flint/Triple.java"
    "sdk/src/main/java/flint/Variant.java"
    "sdk/src/main/java/flint/Waiting.java"
    "sdk/src/main/java/flint/Words.java"
    "settings.gradle.kts"
    "tools/build.gradle.kts"
    "tools/src/main/java/flint/tools/Abi.java"
    "tools/src/main/java/flint/tools/Api.java"
    "tools/src/main/java/flint/tools/ForFlint.java"
    "tools/src/main/java/flint/tools/Generate.java"
    "tools/src/main/java/flint/tools/Json.java"
    "tools/src/main/java/flint/tools/Names.java"
    "tools/src/main/resources/META-INF/services/org.teavm.classlib.ResourceSupplier"
    "tools/src/main/resources/META-INF/services/org.teavm.vm.spi.TeaVMPlugin"
};
const DEFAULTS: &str = include_str!("../../../plugin-sdk/defaults.json");
const GUIDE: &str = include_str!("../../../plugin-sdk/java/README.md");

/// The examples the first code is taken from. (They are built with every change of Flint, so this cannot grow stale.)
const JAVA: [&str; 3] = [
    include_str!("../../../plugin-sdk/java/examples/hello-java/settings.gradle.kts"),
    include_str!("../../../plugin-sdk/java/examples/hello-java/build.gradle.kts"),
    include_str!("../../../plugin-sdk/java/examples/hello-java/src/main/java/hello/HelloPlugin.java"),
];
const KOTLIN: [&str; 3] = [
    include_str!("../../../plugin-sdk/java/examples/hello-kotlin/settings.gradle.kts"),
    include_str!("../../../plugin-sdk/java/examples/hello-kotlin/build.gradle.kts"),
    include_str!("../../../plugin-sdk/java/examples/hello-kotlin/src/main/kotlin/hello/HelloPlugin.kt"),
];
/// The Gradle that editors fetch by themselves, and `gradle wrapper` for everybody else.
const WRAPPER: &str = "\
distributionBase=GRADLE_USER_HOME
distributionPath=wrapper/dists
distributionUrl=https\\://services.gradle.org/distributions/gradle-9.9.4-bin.zip
zipStoreBase=GRADLE_USER_HOME
zipStorePath=wrapper/dists
";

/// The files of the SDK's copy.
pub fn sdk() -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = FILES.iter().map(|&(name, t)| (name.to_string(), text(t))).collect();
    // (The page about Java and the guide for all languages are in one folder there.)
    let page = text(GUIDE)
        .replace("](../README.md", "](GUIDE.md")
        .replace("](../wit/", "](wit/")
        .replace("](../guide/", "](guide/")
        .replace("](../", &format!("]({PAGES}/plugin-sdk/"));
    all.push(("README.md".into(), page.replace("](examples/", &format!("]({PAGES}/plugin-sdk/java/examples/"))));
    all.push(("GUIDE.md".into(), super::guide().replace(&format!("]({PAGES}/plugin-sdk/java/README.md"), "](README.md")));
    let ours = format!("]({PAGES}/plugin-sdk/java/README.md");
    all.extend(super::chapters().map(|(name, chapter)| (name, chapter.replace("](../README.md", "](../GUIDE.md").replace(&ours, "](../README.md"))));
    all.push(("defaults.json".into(), text(DEFAULTS)));
    all.push(("wit/flint.wit".into(), text(API)));
    all.push(("LICENSE-MIT".into(), text(super::SDK_MIT)));
    all.push(("LICENSE-APACHE".into(), text(super::SDK_APACHE)));
    all.into_iter().map(|(name, text)| (format!("{SDK}/{name}"), text)).collect()
}

/// The package of the plugin's classes: its id without what a package's name cannot have.
fn package(id: &str) -> String {
    // (Words of Java and Kotlin, and what begins the names of others' classes.)
    const TAKEN: &str = "abstract as assert boolean break byte case catch char class const continue default do double else enum extends false \
        final finally float flint for fun goto if implements import in instanceof int interface is java javax kotlin long native new null object \
        package private protected public return short static strictfp super switch synchronized this throw throws transient true try typealias \
        typeof val var void volatile when while";
    let name = id.replace(['-', '_'], "");
    if TAKEN.split_whitespace().any(|w| w == name) { name + "plugin" } else { name }
}

/// The plugin's own files.
pub fn plugin(id: &str, kotlin: bool) -> Vec<(String, String)> {
    let (package, class) = (package(id), type_name(id));
    let [settings, build, code] = if kotlin { KOTLIN } else { JAVA }.map(text);
    let named = |t: &str| {
        t.replace("hello.HelloPlugin", &format!("{package}.{class}")).replace("package hello", &format!("package {package}")).replace("HelloPlugin", &class)
    };
    let settings: String = settings
        .replace("includeBuild(\"../..\")", &format!("includeBuild(\"{SDK}\")"))
        .lines()
        .map(|l| {
            if l.starts_with("rootProject.name") {
                format!("// The plugin's id: its commands are also /{id}:<command>, its items {id}:<item>\nrootProject.name = \"{id}\"\n")
            } else {
                format!("{l}\n")
            }
        })
        .collect();
    let build = format!(
        "// A plugin for Flint. `gradle build` makes `build/{id}.wasm`: put that file into the server's\n\
         // `plugins` folder and type `/plugins reload changed`. `flint --test-plugin` in this folder plays the tests in `tests`.\n\
         // All that a plugin can do: `{SDK}/README.md`.\n{}",
        named(&build)
    );
    let (folder, end) = if kotlin { ("kotlin", "kt") } else { ("java", "java") };
    vec![
        ("settings.gradle.kts".into(), settings),
        ("build.gradle.kts".into(), build),
        (format!("src/main/{folder}/{package}/{class}.{end}"), named(&code)),
        ("tests/hello.test".into(), text(super::HELLO_TESTS)),
        ("gradle/wrapper/gradle-wrapper.properties".into(), WRAPPER.into()),
        (".gitignore".into(), "/build/\n.gradle/\n.kotlin/\n".into()),
    ]
}
