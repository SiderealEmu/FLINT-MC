subprojects {
    group = "flint"
    // (It goes with the Flint it came from: everything here is built together.)
    version = "1"
    repositories { mavenCentral() }
    tasks.withType<JavaCompile>().configureEach {
        options.release = 21
        options.encoding = "UTF-8"
        // (Whoever builds a plugin can do nothing about notes on this code.)
        options.compilerArgs.addAll(listOf("-XDsuppressNotes", "-proc:none"))
    }
}
