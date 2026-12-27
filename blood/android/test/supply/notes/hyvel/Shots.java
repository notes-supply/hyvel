package supply.notes.hyvel;

import static org.junit.Assert.assertTrue;

import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;

import org.junit.Test;
import org.junit.runner.RunWith;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.annotation.Config;

import java.io.File;
import java.io.FileOutputStream;
import java.nio.ByteBuffer;
import java.nio.file.Files;

/** Paints what `tools/shot.sh` had Blood draw, as the phone does: twice as large. A picture that Android would load is a plain ground. */
@RunWith(RobolectricTestRunner.class)
@Config(sdk = 35)
public final class Shots {
    @Test public void draw() throws Exception {
        Paint ground = new Paint();
        ground.setColor(0xFF7B5A99);
        for (String name : System.getenv("LOOK").split(" ")) {
            File out = new File(System.getenv("LOOK_OUT")), list = new File(out, name + ".list");
            byte[] all = Files.readAllBytes(list.toPath());
            ByteBuffer marks = Surface.room(all.length - 8), size = Surface.room(8).put(all, 0, 8).flip();
            marks.put(all, 8, all.length - 8).flip();
            Bitmap b = Bitmap.createBitmap(Math.round(2 * size.getFloat()), Math.round(2 * size.getFloat()), Bitmap.Config.ARGB_8888);
            Canvas c = new Canvas(b);
            c.scale(2, 2);
            new Player((on, number, x, y, w, h, r) -> on.drawRoundRect(x, y, x + w, y + h, r, r, ground)).play(c, marks);
            try (var to = new FileOutputStream(new File(out, name + ".png"))) { assertTrue(name, b.compress(Bitmap.CompressFormat.PNG, 100, to)); }
        }
    }
}
