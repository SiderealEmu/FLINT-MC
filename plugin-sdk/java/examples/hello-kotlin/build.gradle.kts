plugins {
    kotlin("jvm") version "2.5.0"
    id("flint.plugin")
}

version = "0.1.0"
description = "What it does"

repositories { mavenCentral() }

flint {
    main = "hello.HelloPlugin"
}
