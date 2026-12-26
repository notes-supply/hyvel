package supply.notes.hyvel;

import java.nio.ByteBuffer;
import java.util.List;

/** Something that Blood draws, on a `Surface`: a keyboard, or the settings app. */
abstract class Drawn {
    /** Its state in Blood; 0 once it has ended. */
    long core;
    Surface surface;
    /** Blood wants to hear of the next frame before it draws it. */
    boolean due;

    /** How tall it is where there is this much room, in dp. */
    abstract float fit(float width, float height);
    /** Draws a frame that began at `ms`. `Surface.frame` reads what it says of each layer. */
    abstract int draw(long ms, ByteBuffer out);
    /** The marks of one of them, for `Player`. */
    abstract int marks(int layer, ByteBuffer out);
    /** True if the finger was on a key until now. */
    abstract boolean touch(int finger, int phase, float x, float y, long ms);
    /** A finger did something of its own, and before it does. */
    void touches() {}
    /** A wheel turned here: so far down, in dp. False if that means nothing. */
    boolean wheel(float x, float y, float down) { return false; }
    /** How it touches, if anyone wants to know. */
    boolean feels() { return false; }
    /** A frame that began at `ms` is about to be drawn. */
    abstract void tick(long ms);
    /** Does everything Blood ordered. */
    abstract void obey();
    /** It has come into sight, or gone out of it. */
    void seen(boolean yes) {}

    // For a screen reader.

    /** What it is called as a whole. */
    abstract String name();
    abstract List<Reader.Node> nodes(Surface on);
    /** Uses one of them; `hold` as a finger does that stays. */
    abstract void press(int id, boolean hold);
    /** It is looked at now, or -1. */
    abstract void look(int id);
    /** Goes on by a screenful, or back; or only this one goes on by a step. */
    abstract void leaf(int id, boolean on);
    void back() {}
}
