package supply.notes.hyvel;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.PixelFormat;
import android.graphics.drawable.Drawable;
import android.view.View;

import java.nio.ByteBuffer;
import java.nio.ByteOrder;
import java.nio.charset.StandardCharsets;

/** A draw list so many dp wide and high, shown `as` wide: an icon, a theme in miniature, or a whole keyboard. */
final class Picture extends Drawable {
    private static final Player PLAYER = new Player(null);
    private final ByteBuffer list;
    private final float scale;
    private final int wide, high;
    private boolean mirrors;

    Picture(Context c, String list, int wide, int high, int as) {
        this.list = ByteBuffer.wrap(list.getBytes(StandardCharsets.ISO_8859_1)).order(ByteOrder.LITTLE_ENDIAN);
        scale = c.getResources().getDisplayMetrics().density * as / wide;
        this.wide = Math.round(wide * scale);
        this.high = Math.round(high * scale);
        setBounds(0, 0, this.wide, this.high);
    }

    /** It points somewhere: the other way where people read from right to left. */
    Picture pointing() { mirrors = true; return this; }

    @Override public void draw(Canvas c) {
        c.save();
        c.translate(getBounds().left, getBounds().top);
        if (mirrors && getLayoutDirection() == View.LAYOUT_DIRECTION_RTL) { c.translate(wide, 0); c.scale(-1, 1); }
        c.scale(scale, scale);
        PLAYER.play(c, list, list.capacity());
        c.restore();
    }

    @Override public int getIntrinsicWidth() { return wide; }
    @Override public int getIntrinsicHeight() { return high; }
    @Override public void setAlpha(int alpha) {}
    @Override public void setColorFilter(ColorFilter f) {}
    @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
}
