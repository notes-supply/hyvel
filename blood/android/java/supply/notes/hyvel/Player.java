package supply.notes.hyvel;

import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.LinearGradient;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Shader;
import android.graphics.Typeface;
import android.text.TextPaint;
import android.text.TextUtils;
import android.util.SparseArray;

import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.util.Locale;

/** Plays back what Blood drew (`paint.Pen`), in dp. Once it has seen what it draws, it makes no objects. */
final class Player {
    private final Paint fill = new Paint(Paint.ANTI_ALIAS_FLAG), line = new Paint(Paint.ANTI_ALIAS_FLAG), strip = new Paint();
    /** The canvas makes everything larger. Without the last two, letters would stand where they do in the small size, on whole pixels. */
    private final TextPaint words = new TextPaint(Paint.ANTI_ALIAS_FLAG | Paint.SUBPIXEL_TEXT_FLAG | Paint.LINEAR_TEXT_FLAG);
    private final Path path = new Path();
    private final float[] corners = new float[8];
    private float[] points = new float[2048];
    private int[] colours = new int[1024];
    private ByteBuffer list;
    private FloatBuffer floats;
    private IntBuffer ints;
    private final Pictures pictures;

    /** Whoever has the pictures that Blood names by number. */
    interface Pictures { void draw(Canvas on, int number, float x, float y, float w, float h, float radius); }

    Player(Pictures pictures) {
        this.pictures = pictures;
        fill.setStrokeCap(Paint.Cap.ROUND);
        line.setStyle(Paint.Style.STROKE);
        line.setStrokeCap(Paint.Cap.ROUND);
        line.setStrokeJoin(Paint.Join.ROUND);
        strip.setColor(Color.WHITE);
    }

    /** All that is in it, from the beginning to its limit. */
    void play(Canvas c, ByteBuffer from) {
        if (list != from) {
            list = from;
            // Of all that it can hold: there may be more in it the next time.
            int end = from.limit();
            from.clear();
            floats = from.asFloatBuffer();
            ints = from.asIntBuffer();
            from.limit(end);
        }
        while (list.hasRemaining()) mark(c, list.getInt());
    }

    private void mark(Canvas c, int kind) {
        switch (kind) {
            case 1 -> {
                fill.setColor(list.getInt());
                float x = f(), y = f(), w = f(), h = f(), r = f();
                c.drawRoundRect(x, y, x + w, y + h, r, r, fill);
            }
            case 2 -> words(c);
            case 3 -> {
                fill.setColor(list.getInt());
                fill.setStrokeWidth(2 * f());
                // This may make another array, so it goes first.
                int n = points();
                c.drawPoints(points, 0, n, fill);
            }
            case 4 -> {
                line.setColor(list.getInt());
                line.setStrokeWidth(f());
                trace();
                c.drawPath(path, line);
            }
            case 5 -> {
                float x = f(), y = f(), w = f(), h = f(), r = f();
                c.save();
                path.rewind();
                path.addRoundRect(x, y, x + w, y + h, r, r, Path.Direction.CW);
                c.clipPath(path);
            }
            case 6 -> c.restore();
            case 7 -> {
                line.setColor(list.getInt());
                float x = f(), y = f(), w = f(), h = f(), r = f();
                line.setStrokeWidth(f());
                c.drawRoundRect(x, y, x + w, y + h, r, r, line);
            }
            case 8 -> {
                fill.setColor(list.getInt());
                trace();
                path.close();
                c.drawPath(path, fill);
            }
            case 9 -> {
                int number = list.getInt();
                float x = f(), y = f(), w = f(), h = f(), r = f();
                if (pictures != null) pictures.draw(c, number, x, y, w, h, r);
            }
            case 10 -> {
                int n = points();
                if (n / 2 > colours.length) colours = new int[n / 2];
                ints.position(list.position() / 4);
                ints.get(colours, 0, n / 2);
                list.position(list.position() + 2 * n);
                c.drawVertices(Canvas.VertexMode.TRIANGLE_STRIP, n, points, 0, null, 0, colours, 0, null, 0, 0, strip);
            }
            case 12 -> flowing(c);
            case 11 -> {
                fill.setColor(list.getInt());
                float x = f(), y = f(), w = f(), h = f(), top = f(), bottom = f();
                for (int i = 0; i < 8; i++) corners[i] = i < 4 ? top : bottom;
                path.rewind();
                path.addRoundRect(x, y, x + w, y + h, corners, Path.Direction.CW);
                c.drawPath(path, fill);
            }
            default -> throw new IllegalStateException("mark " + kind);
        }
    }

    // Words. How they fit is worked out once: a place in these for each text and the way it is asked for.

    private static final int KNOWN = 1024;
    private final long[] key = new long[KNOWN];
    /** Their size, how far below the middle they stand, and how many characters are left before "…", or -1 for all. */
    private final float[] fits = new float[KNOWN], stands = new float[KNOWN];
    private final int[] cut = new int[KNOWN];
    private final SparseArray<Typeface> faces = new SparseArray<>();
    private char[] letters = new char[256];

    /** Stands for letters of one width, where a weight would be. */
    static final int MONO = 0;

    private Typeface face(int weight) {
        Typeface face = faces.get(weight);
        if (face == null) faces.put(weight, face = weight == MONO ? Typeface.MONOSPACE : Typeface.create(Typeface.DEFAULT, weight, false));
        return face;
    }

    /** How wide a word is in this weight, in its own size: what Blood lays text out with. */
    float measure(int weight, String word) {
        words.setTypeface(face(weight));
        words.setTextSize(100);
        return words.measureText(word) / 100;
    }

    private void words(Canvas c) {
        int argb = list.getInt(), from = list.position();
        float size = f(), room = f(), least = f(), x = f(), y = f();
        int weight = list.getInt(), align = list.getInt();
        int how = list.getInt();
        boolean whole = (how & 1) == 1;
        int bytes = list.getInt(), text = list.position(), n = decode(bytes);
        list.position(text + bytes + 3 & ~3);

        long own = 17;
        for (int at = from; at < list.position(); at += 4) if (at != from + 12 && at != from + 16 && at != from + 24) own = (own ^ list.getInt(at)) * 0x9E3779B97F4A7C15L ^ own >>> 29;
        int i = (int) (own >>> 32) & KNOWN - 1;
        words.setTypeface(face((how & 2) == 2 ? MONO : weight));
        if (key[i] != own) {
            key[i] = own;
            fit(i, new String(letters, 0, n), size, room, least, whole);
        }
        words.setColor(argb);
        words.setTextSize(fits[i]);
        words.setTextAlign(align == 0 ? Paint.Align.LEFT : align == 1 ? Paint.Align.CENTER : Paint.Align.RIGHT);
        if (cut[i] >= 0) letters[n = cut[i]] = '\u2026';
        c.drawText(letters, 0, cut[i] < 0 ? n : n + 1, x, y + stands[i], words);
    }

    private void fit(int i, String text, float size, float room, float least, boolean whole) {
        words.setTextSize(size);
        cut[i] = -1;
        if (room > 0) {
            float wide = words.measureText(text);
            // A label keeps its size when Shift changes its case, and is never cut.
            if (whole) wide = Math.max(wide, Math.max(words.measureText(text.toUpperCase(Locale.ROOT)), words.measureText(text.toLowerCase(Locale.ROOT))));
            if (wide > room && least > 0) words.setTextSize(Math.max(least, size * room / wide));
            if (wide > room && !whole) {
                CharSequence left = TextUtils.ellipsize(text, words, room, TextUtils.TruncateAt.END);
                if (left.length() != text.length() || !text.contentEquals(left)) cut[i] = Math.max(0, left.length() - 1);
            }
        }
        fits[i] = words.getTextSize();
        stands[i] = -(words.ascent() + words.descent()) / 2;
    }

    private void flowing(Canvas c) {
        int tail = list.getInt();
        float size = f(), room = f(), x = f(), y = f(), tall = f();
        int weight = list.getInt(), stops = list.getInt(), bytes = list.getInt(), from = list.position();
        list.position(from + 8 * stops);
        int text = list.position(), n = decode(bytes);
        list.position(text + bytes + 3 & ~3);
        words.setTypeface(face(weight));
        words.setTextSize(size);
        words.setTextAlign(Paint.Align.LEFT);
        float wide = words.measureText(letters, 0, n), way = leftward(n) ? -1 : 1;
        if (room > 0 && wide > room) { words.setTextSize(size * room / wide); wide = room; }
        float stands = -(words.ascent() + words.descent()) / 2, start = way > 0 ? x : x + Math.max(room, wide), end = start + way * reach(n, n);
        int first = stops == 0 ? 0 : list.getInt(from + 4);
        if (stops > 1) {
            float[] along = new float[stops];
            int[] argb = new int[stops];
            float at = start + way * reach(n, list.getFloat(from));
            end = start + way * reach(n, list.getFloat(from + 8 * stops - 8));
            for (int i = 0; i < stops; i++) {
                along[i] = end == at ? i / (stops - 1f) : (start + way * reach(n, list.getFloat(from + 8 * i)) - at) / (end - at);
                argb[i] = list.getInt(from + 8 * i + 4);
            }
            words.setShader(new LinearGradient(at, 0, Math.abs(end - at) < .01f ? at + way * .01f : end, 0, argb, along, Shader.TileMode.CLAMP));
            first = Color.BLACK;
        }
        words.setColor(first);
        c.drawText(letters, 0, n, way > 0 ? start : start - wide, y + stands, words);
        words.setShader(null);
        if (tail == 0) return;
        fill.setColor(tail);
        c.drawRoundRect(end + 3 * way - 1, y - tall / 2, end + 3 * way + 1, y + tall / 2, 1, 1, fill);
    }

    private boolean leftward(int n) {
        for (int i = 0; i < n; i++) switch (Character.getDirectionality(letters[i])) {
            case Character.DIRECTIONALITY_LEFT_TO_RIGHT: return false;
            case Character.DIRECTIONALITY_RIGHT_TO_LEFT, Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC: return true;
            default:
        }
        return false;
    }

    private float reach(int n, float at) {
        int whole = Math.max(0, Math.min(n, (int) at));
        float to = words.measureText(letters, 0, whole);
        return whole == n || at <= whole ? to : to + (at - whole) * (words.measureText(letters, 0, whole + 1) - to);
    }

    /** UTF-8 into `letters`. Says how many there are. */
    private int decode(int bytes) {
        if (bytes >= letters.length) letters = new char[2 * bytes];
        int n = 0;
        for (int end = list.position() + bytes; list.position() < end; ) {
            int b = list.get();
            if (b >= 0) { letters[n++] = (char) b; continue; }
            int more = b >= (byte) 0xF0 ? 3 : b >= (byte) 0xE0 ? 2 : 1, c = b & 0x3F >> more;
            while (more-- > 0) c = c << 6 | list.get() & 0x3F;
            n += Character.toChars(c, letters, n);
        }
        return n;
    }

    private float f() { return list.getFloat(); }

    private void trace() {
        int n = points();
        path.rewind();
        for (int i = 0; i < n; i += 2) {
            if (i == 0) path.moveTo(points[0], points[1]);
            else path.lineTo(points[i], points[i + 1]);
        }
    }

    private int points() {
        int n = list.getInt();
        if (n > points.length) points = new float[2 * n];
        floats.position(list.position() / 4);
        floats.get(points, 0, n);
        list.position(list.position() + 4 * n);
        return n;
    }
}
