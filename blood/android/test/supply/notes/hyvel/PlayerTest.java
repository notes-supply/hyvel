package supply.notes.hyvel;

import static org.junit.Assert.assertEquals;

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
}
