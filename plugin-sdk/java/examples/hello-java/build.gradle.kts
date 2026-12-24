plugins { id("flint.plugin") }

version = "0.1.0"
description = "What it does"

repositories { mavenCentral() }

flint {
    main = "hello.HelloPlugin"
}
