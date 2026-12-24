plugins { `java-library` }

val teavm = "0.17.1"
val generator = configurations.create("generator")
// (In a plugin's folder they are here; in Flint's repository the SDKs share them.)
val api = rootProject.projectDir.let { if (it.resolve("wit").exists()) it else it.parentFile }

dependencies {
    generator(project(":tools"))
    implementation("org.teavm:teavm-interop:$teavm")
    compileOnly("org.teavm:teavm-core:$teavm")
}

// The types, the server's functions and the events come from the description of the API.
val generate = tasks.register<JavaExec>("generate") {
    val given = listOf(api.resolve("wit/flint.wit"), api.resolve("defaults.json"), file("more"))
    val out = layout.buildDirectory.dir("generated/sources/flint")
    classpath = generator
    mainClass = "flint.tools.Generate"
    inputs.files(given)
    outputs.dir(out)
    argumentProviders.add { (given + out.get().asFile).map { it.path } }
}
sourceSets.main { java.srcDir(generate) }

tasks.withType<JavaCompile>().configureEach { options.compilerArgs.add("-Xlint:-unchecked") }
tasks.withType<Javadoc>().configureEach { (options as StandardJavadocDocletOptions).addStringOption("Xdoclint:none", "-quiet") }
