plugins { id("flint.plugin") }

version = "0.1.0"
description = "Digging contests, with medals to win"

repositories { mavenCentral() }

flint {
    main = "contest.ContestPlugin"
    name = "Contest"
}
