package flint;

/** A click on a slot of an item menu ({@link OpenMenu#onClick}). Slots count from 0 at the top left. */
public record SlotClick(int slot, MenuClick click) {}
