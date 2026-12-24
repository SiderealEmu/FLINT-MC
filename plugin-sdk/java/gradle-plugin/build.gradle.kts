plugins { `java-gradle-plugin` }

dependencies { implementation("org.teavm:teavm-gradle-plugin:0.17.1") }

gradlePlugin {
    plugins.create("flint") {
        id = "flint.plugin"
        implementationClass = "flint.gradle.FlintPlugin"
    }
}

// Every plugin carries the description of the API it was built for.
tasks.processResources {
    from(rootProject.file("wit/flint.wit").takeIf { it.exists() } ?: rootProject.file("../wit/flint.wit"))
}
