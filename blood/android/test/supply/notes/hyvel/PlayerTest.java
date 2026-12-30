package supply.notes.hyvel;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;

import java.nio.ByteBuffer;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class PlayerTest {
    /** Where the ink of a word ends that is drawn in this size on a canvas this much larger, for a size of 1. */
    private static float ends(String word, float size, float scale) {
        ByteBuffer mark = Surface.room(256);
        mark.putInt(2).putInt(Color.BLACK).putFloat(size).putFloat(0).putFloat(0).putFloat(0).putFloat(40).putInt(500).putInt(0).putInt(0).putInt(word.length()).put(word.getBytes());
        while (mark.position() % 4 != 0) mark.put((byte) 0);
        mark.flip();
        Bitmap b = Bitmap.createBitmap(1200, 240, Bitmap.Config.ARGB_8888);
        Canvas c = new Canvas(b);
        c.scale(scale, scale);
        new Player(null).play(c, mark);
        int[] pixels = new int[b.getWidth() * b.getHeight()];
        b.getPixels(pixels, 0, b.getWidth(), 0, 0, b.getWidth(), b.getHeight());
        for (int x = b.getWidth() - 1; x >= 0; x--) for (int i = x; i < pixels.length; i += b.getWidth())
            if (Color.alpha(pixels[i]) > 127) return (x + 1) / size / scale;
        throw new AssertionError("nothing was drawn");
    }

    @Test public void lettersStandWhereTheyShouldInEverySize() {
        for (String word : new String[] {"Languages", "Switch to Hyvel", "Sound and touch"}) {
            float whole = ends(word, 42, 2.625f);
            for (float size = 11; size < 24; size += 0.7f) assertEquals(word + " in " + size + ", in pixels", 0, (ends(word, size, 2.625f) - whole) * size * 2.625f, 1.5);
        }
    }

    private static Bitmap flowing(String text, int tail, float... stops) {
        ByteBuffer mark = Surface.room(1024);
        mark.putInt(12).putInt(tail).putFloat(20).putFloat(400).putFloat(10).putFloat(40).putFloat(16).putInt(450).putInt(stops.length / 2).putInt(text.getBytes().length);
        for (int i = 0; i < stops.length; i += 2) mark.putFloat(stops[i]).putInt((int) (long) stops[i + 1]);
        mark.put(text.getBytes());
        while (mark.position() % 4 != 0) mark.put((byte) 0);
        mark.flip();
        Bitmap b = Bitmap.createBitmap(420, 80, Bitmap.Config.ARGB_8888);
        new Player(null).play(new Canvas(b), mark);
        assertEquals("all of it was read", 0, mark.remaining());
        return b;
    }

    private static int[] reaches(Bitmap b, int argb) {
        int left = b.getWidth(), right = -1;
        for (int x = 0; x < b.getWidth(); x++) for (int y = 0; y < b.getHeight(); y++) {
            int c = b.getPixel(x, y);
            if (Color.alpha(c) > 200 && Math.abs(Color.red(c) - Color.red(argb)) + Math.abs(Color.green(c) - Color.green(argb)) + Math.abs(Color.blue(c) - Color.blue(argb)) < 40) { left = Math.min(left, x); right = x; }
        }
        return new int[] {left, right};
    }

    @Test public void coloursRunThroughALineAndTheCursorStandsWhereThePenIs() {
        float whole = new Player(null).measure(450, "Hello there") * 20, half = new Player(null).measure(450, "Hello") * 20;
        Bitmap plain = flowing("Hello there", Color.RED, 0, Color.BLACK);
        assertEquals("behind the last letter", 10 + whole + 2, reaches(plain, Color.RED)[0], 1.5);
        assertTrue("in its own ink", reaches(plain, Color.BLACK)[1] <= 10 + whole + 1);
        Bitmap two = flowing("Hello there", 0, 0, Color.BLACK, 5, Color.BLACK, 6, Color.BLUE, 11, Color.BLUE);
        assertTrue(reaches(two, Color.BLACK)[1] <= 10 + half + 1);
        assertTrue(reaches(two, Color.BLUE)[0] >= 10 + half);
        Bitmap some = flowing("Hello there", Color.RED, 0, Color.BLACK, 5, Color.BLACK, 5.01f, Color.TRANSPARENT);
        assertTrue("nothing beyond the pen", reaches(some, Color.BLACK)[1] <= 10 + half + 1);
        assertEquals("the cursor is at the pen", 10 + half + 2, reaches(some, Color.RED)[0], 1.5);
        assertEquals(-1, reaches(flowing("", 0), Color.BLACK)[1]);
        assertEquals(-1, reaches(flowing("👋🏽", 0, 0, Color.TRANSPARENT, 9, Color.TRANSPARENT), Color.BLACK)[1]);
    }

    @Test public void aLineOfArabicRunsFromTheRight() {
        Bitmap two = flowing("سلام عليكم", Color.RED, 0, Color.BLACK, 4, Color.BLACK, 5, Color.BLUE, 10, Color.BLUE);
        assertTrue(reaches(two, Color.BLUE)[1] <= reaches(two, Color.BLACK)[0]);
        assertTrue(reaches(two, Color.BLACK)[1] <= 410 && reaches(two, Color.BLACK)[1] > 380);
        assertTrue("the cursor is behind the last word", reaches(two, Color.RED)[1] < reaches(two, Color.BLUE)[0]);
        Bitmap some = flowing("سلام عليكم", 0, 0, Color.BLACK, 4, Color.BLACK, 4.01f, Color.TRANSPARENT);
        assertEquals("nothing beyond the pen", reaches(two, Color.BLACK)[0], reaches(some, Color.BLACK)[0], 1.5);
    }
}
