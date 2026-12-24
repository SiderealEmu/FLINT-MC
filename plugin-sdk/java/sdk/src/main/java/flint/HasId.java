package flint;

/** A player or another entity: where the server asks for one by its number, either will do. */
public interface HasId {
    /** Names it while it is there. */
    int id();
}
