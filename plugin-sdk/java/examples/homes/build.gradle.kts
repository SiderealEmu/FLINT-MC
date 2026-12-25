plugins {
    kotlin("jvm") version "2.5.0"
    id("flint.plugin")
}

version = "0.1.0"
description = "Homes to go back to"

repositories { mavenCentral() }

flint {
    main = "homes.HomesPlugin"
    name = "Homes"
    impact = 1
}
