
    /** How the names of such files end: {@code schem}. */
    public String ending() {
        return switch (this) {
            case STRUCTURE -> "nbt";
            case SCHEMATIC -> "schem";
            case LITEMATIC -> "litematic";
            case BEDROCK -> "mcstructure";
        };
    }

    /** By how the name of a file ends: {@code house.schem}, {@code .litematic}, {@code .nbt} or {@code .mcstructure}; null: none of them. */
    public static BuildingFormat of(String name) {
        for (BuildingFormat format : ALL) {
            if (name.toLowerCase(java.util.Locale.ROOT).endsWith("." + format.ending())) return format;
        }
        return null;
    }
