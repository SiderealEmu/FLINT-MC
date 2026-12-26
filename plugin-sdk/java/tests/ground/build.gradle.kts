plugins { id("flint.plugin") }

version = "0.1.0"
description = "What Flint's own tests ask of the SDK: land, areas of blocks, buildings"

repositories { mavenCentral() }

flint {
    main = "ground.GroundPlugin"
}
