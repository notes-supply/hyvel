package supply.notes.hyvel;

/** Something that Blood draws, on a `Surface`: a keyboard, or the settings app. */
abstract class Drawn {
    /** Its state in Blood; 0 once it has ended. */
    long core;
    Surface surface;
    /** Blood wants to hear of the next frame before it draws it. */
    boolean due;

    /** The typing log wants to know how fingers touch. */
    boolean feels;

    /** True if the finger was on a key until now. */
    boolean touch(int finger, int phase, float x, float y, long ms) { return Core.touch(core, finger, phase, x, y, ms); }
    /** Asks the app for its text, if that is still wanted: before a finger does something of its own. */
    void read() {}
    /** A wheel turned here: so far down, in dp. False if that means nothing. */
    boolean wheel(float x, float y, float down) { return false; }
    /** A frame that began at `ms` is about to be drawn. */
    abstract void tick(long ms);
    /** Does everything Blood ordered. */
    abstract void obey();
    /** It has come into sight, or gone out of it. */
    void seen(boolean yes) {}

    // For a screen reader.

    /** What it is called as a whole. */
    abstract String name();
    /** Uses one of them; `hold` as a finger does that stays. */
    abstract void press(int id, boolean hold);
    /** It is looked at now, or -1. */
    abstract void look(int id);
    /** Goes on by a screenful, or back; or only this one goes on by a step. */
    abstract void leaf(int id, boolean on);
    void back() {}
}
