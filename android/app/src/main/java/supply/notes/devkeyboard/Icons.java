package supply.notes.devkeyboard;

import android.graphics.Canvas;
import android.graphics.ColorFilter;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.PixelFormat;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The one icon catalog: outline glyphs drawn from semantic tokens (the
 * core's `icon` tokens for keys and toolbar items, plus the settings app's
 * own). Original line art on a 24-unit grid, written in a small SVG path
 * subset (M L H V C Q A Z, absolute and relative) plus `O cx cy r`
 * (circle) and `R x y w h r` (rounded rectangle); a leading `!` fills the
 * subpath instead of stroking it. No icon fonts, no raster assets, no emoji.
 */
final class Icons {
    private Icons() {}

    private static final Map<String, String[]> DEFS = new HashMap<>();

    private static void def(String token, String... subpaths) { DEFS.put(token, subpaths); }

    static {
        def("clipboard", "R5 4 14 17 2", "R9 2.5 6 3.5 1");
        def("copy", "R9 9 11 11 2", "M5.5 15 H5 A2 2 0 0 1 3 13 V5 A2 2 0 0 1 5 3 H13 A2 2 0 0 1 15 5 V5.5");
        def("share", "O6 12 2.5", "O18 5 2.5", "O18 19 2.5", "M8.2 10.7 L15.8 6.3", "M8.2 13.3 L15.8 17.7");
        def("cut", "O6 18 3", "O18 18 3", "M8.2 16 L18 3.5", "M15.8 16 L6 3.5");
        def("paste", "R5 4 14 17 2", "R9 2.5 6 3.5 1", "M12 9 V16", "M9 13 L12 16 L15 13");
        def("select_all", "M4 8 V5 A1 1 0 0 1 5 4 H8", "M16 4 H19 A1 1 0 0 1 20 5 V8",
                "M20 16 V19 A1 1 0 0 1 19 20 H16", "M8 20 H5 A1 1 0 0 1 4 19 V16", "R9 9 6 6 1");
        def("undo", "M9 14 L4 9 L9 4", "M4 9 H14.5 A5.5 5.5 0 0 1 14.5 20 H11");
        def("redo", "M15 14 L20 9 L15 4", "M20 9 H9.5 A5.5 5.5 0 0 0 9.5 20 H13");
        def("globe", "O12 12 9", "M12 3 C8.3 7 8.3 17 12 21", "M12 3 C15.7 7 15.7 17 12 21", "M3.6 9 H20.4",
                "M3.6 15 H20.4");
        def("edit", "M4 20 H8 L19.3 8.7 A2.1 2.1 0 0 0 15.3 4.7 L4 16 Z", "M13.5 6.5 L17.5 10.5");
        def("mic", "R9 3 6 11 3", "M5.5 11 A6.5 6.5 0 0 0 18.5 11", "M12 17.5 V21", "M9 21 H15");
        def("gif", "R2 4.5 20 15 3", "M9 9 H6 Q5 9 5 10 V14 Q5 15 6 15 H9 V12 H8", "M12 9 V15",
                "M15.5 15 V9 H19", "M15.5 12 H18");
        def("emoji", "O12 12 9", "M8.5 14.5 A4.5 4.5 0 0 0 15.5 14.5", "!O9 9.8 1.2", "!O15 9.8 1.2");
        def("key", "O8 15 4.5", "M11.2 11.8 L20 3", "M17 6 L20 9", "M14.5 8.5 L16.5 10.5");
        def("pin", "M9 3 H15", "M10 3 V9 L7 14 H17 L14 9 V3", "M12 14 V21");
        def("shield", "M12 3 L19 6 V11.5 C19 16 16 19.5 12 21 C8 19.5 5 16 5 11.5 V6 Z");
        def("code", "M8 8 L4 12 L8 16", "M16 8 L20 12 L16 16", "M13.5 5.5 L10.5 18.5");
        def("keyboard", "R2 6 20 12 2", "!O6 10 1", "!O10 10 1", "!O14 10 1", "!O18 10 1", "M8 14.5 H16");
        def("shift", "M12 4 L4 12.5 H8.5 V20 H15.5 V12.5 H20 Z");
        def("shift_locked", "!M12 4 L4 12.5 H8.5 V17 H15.5 V12.5 H20 Z", "M8.5 20.5 H15.5");
        def("backspace", "M9 5 H19 A2 2 0 0 1 21 7 V17 A2 2 0 0 1 19 19 H9 L3 12 Z", "M12 9 L17 15",
                "M17 9 L12 15");
        def("enter", "M19 5 V11 A3 3 0 0 1 16 14 H5", "M9 10 L5 14 L9 18");
        def("arrow_left", "M19 12 H5", "M11 6 L5 12 L11 18");
        def("arrow_right", "M5 12 H19", "M13 6 L19 12 L13 18");
        def("arrow_up", "M12 19 V5", "M6 11 L12 5 L18 11");
        def("arrow_down", "M12 5 V19", "M6 13 L12 19 L18 13");
        def("stop", "!R7 7 10 10 2");
        def("close", "M6 6 L18 18", "M18 6 L6 18");
        def("more", "!O12 5 1.8", "!O12 12 1.8", "!O12 19 1.8");
        def("chevron_down", "M6 9 L12 15 L18 9");
        def("chevron_up", "M6 15 L12 9 L18 15");
        def("chevron_right", "M9 6 L15 12 L9 18");
        def("back", "M19 12 H5", "M11 18 L5 12 L11 6");
        def("check", "M5 12.5 L10 17.5 L19.5 7");
        def("plus", "M12 5 V19", "M5 12 H19");
        def("width", "M4 6 V18", "M20 6 V18", "M5 12 H19", "M8 9 L5 12 L8 15", "M16 9 L19 12 L16 15");
        def("clock", "O12 12 9", "M12 7 V12 L15.5 14");
        def("search", "O10.5 10.5 6.5", "M15.2 15.2 L21 21");
        def("grid", "R4 4 7 7 1.5", "R13 4 7 7 1.5", "R4 13 7 7 1.5", "R13 13 7 7 1.5");
        def("document", "M7 3 H14 L19 8 V19 A2 2 0 0 1 17 21 H7 A2 2 0 0 1 5 19 V5 A2 2 0 0 1 7 3 Z",
                "M14 3 V8 H19", "M8.5 12.5 H15.5", "M8.5 16 H13.5");
        def("backup", "M7 3 H14 L19 8 V19 A2 2 0 0 1 17 21 H7 A2 2 0 0 1 5 19 V5 A2 2 0 0 1 7 3 Z",
                "M14 3 V8 H19", "M12 17.5 V11", "M9 14 L12 11 L15 14");
        def("list", "M9 6 H20", "M9 12 H20", "M9 18 H20", "!O4.8 6 1.2", "!O4.8 12 1.2", "!O4.8 18 1.2");
        def("info", "O12 12 9", "M12 11 V16.5", "!O12 7.8 1.1");
        def("book", "M5 4.5 A1.5 1.5 0 0 1 6.5 3 H19 V18 H6.5 A1.5 1.5 0 0 0 5 19.5 Z",
                "M5 19.5 A1.5 1.5 0 0 0 6.5 21 H19 V18");
        def("trash", "M4 7 H20", "M9 7 V4.5 H15 V7", "M6.5 7 L7.5 20 H16.5 L17.5 7");
        def("height", "R4 8 16 12 2", "M12 2.5 V6", "M9.5 4.5 L12 2 L14.5 4.5");
        def("pause", "!R7 5 3.5 14 1.2", "!R13.5 5 3.5 14 1.2");
        def("record", "O12 12 8.5", "!O12 12 4");
        def("settings", gear(), "O12 12 3");
    }

    private static final Map<String, List<Sub>> CACHE = new HashMap<>();

    private record Sub(Path path, boolean fill) {}

    static boolean has(String token) { return token != null && DEFS.containsKey(token); }

    private static List<Sub> subs(String token) {
        List<Sub> s = CACHE.get(token);
        if (s != null) return s;
        String[] d = DEFS.get(token);
        if (d == null) return null;
        s = new ArrayList<>();
        for (String p : d) {
            boolean fill = p.startsWith("!");
            s.add(new Sub(parse(fill ? p.substring(1) : p), fill));
        }
        CACHE.put(token, s);
        return s;
    }

    /** Eight-tooth gear outline around (12,12), as a path (each float exact). */
    private static String gear() {
        StringBuilder d = new StringBuilder();
        int teeth = 8;
        double outer = 9.5, inner = 7.2;
        for (int i = 0; i < teeth * 4; i++) {
            double a = Math.PI * 2 * i / (teeth * 4) - Math.PI / 2;
            double r = (i % 4 == 1 || i % 4 == 2) ? outer : inner;
            float x = (float) (12 + r * Math.cos(a)), y = (float) (12 + r * Math.sin(a));
            d.append(i == 0 ? "M" : " L").append(x).append(' ').append(y);
        }
        return d.append(" Z").toString();
    }

    private static final Paint PAINT = new Paint(Paint.ANTI_ALIAS_FLAG);

    /** Draw `token` centred on (cx, cy) in a `size` px square. False if unknown. */
    static boolean draw(Canvas c, String token, float cx, float cy, float size, int color) {
        if (token == null) return false;
        List<Sub> subs = subs(token);
        if (subs == null) return false;
        float scale = size / 24f;
        c.save();
        c.translate(cx - size / 2, cy - size / 2);
        c.scale(scale, scale);
        PAINT.setColor(color);
        PAINT.setStrokeWidth(1.8f);
        PAINT.setStrokeCap(Paint.Cap.ROUND);
        PAINT.setStrokeJoin(Paint.Join.ROUND);
        for (int i = 0; i < subs.size(); i++) { // no iterator: drawn every frame
            Sub s = subs.get(i);
            PAINT.setStyle(s.fill ? Paint.Style.FILL : Paint.Style.STROKE);
            c.drawPath(s.path, PAINT);
        }
        c.restore();
        return true;
    }

    /** A drawable for standard views (settings rows, strip buttons). */
    static final class IconDrawable extends Drawable {
        private final String token;
        private final int color;

        IconDrawable(String token, int color) {
            this.token = token;
            this.color = color;
        }

        @Override
        public void draw(Canvas canvas) {
            Rect b = getBounds();
            Icons.draw(canvas, token, b.exactCenterX(), b.exactCenterY(), Math.min(b.width(), b.height()), color);
        }

        /** 24 dp, like the grid: an ImageView without explicit size still shows the icon. */
        @Override
        public int getIntrinsicWidth() {
            return Math.round(24 * android.content.res.Resources.getSystem().getDisplayMetrics().density);
        }

        @Override public int getIntrinsicHeight() { return getIntrinsicWidth(); }

        @Override public void setAlpha(int alpha) {}
        @Override public void setColorFilter(ColorFilter cf) {}
        @Override public int getOpacity() { return PixelFormat.TRANSLUCENT; }
    }

    // ---- path parsing -----------------------------------------------------

    static Path parse(String d) {
        Path p = new Path();
        Tok t = new Tok(d);
        float x = 0, y = 0, sx = 0, sy = 0;
        char cmd = 0;
        while (t.more()) {
            if (t.isCommand()) cmd = t.command();
            boolean rel = Character.isLowerCase(cmd);
            float ox = rel ? x : 0, oy = rel ? y : 0;
            switch (Character.toUpperCase(cmd)) {
                case 'M' -> {
                    x = sx = ox + t.num();
                    y = sy = oy + t.num();
                    p.moveTo(x, y);
                    cmd = rel ? 'l' : 'L'; // implicit lineto after the first pair
                }
                case 'L' -> {
                    x = ox + t.num();
                    y = oy + t.num();
                    p.lineTo(x, y);
                }
                case 'H' -> {
                    x = ox + t.num();
                    p.lineTo(x, y);
                }
                case 'V' -> {
                    y = oy + t.num();
                    p.lineTo(x, y);
                }
                case 'C' -> {
                    float x1 = ox + t.num(), y1 = oy + t.num(), x2 = ox + t.num(), y2 = oy + t.num();
                    x = ox + t.num();
                    y = oy + t.num();
                    p.cubicTo(x1, y1, x2, y2, x, y);
                }
                case 'Q' -> {
                    float x1 = ox + t.num(), y1 = oy + t.num();
                    x = ox + t.num();
                    y = oy + t.num();
                    p.quadTo(x1, y1, x, y);
                }
                case 'A' -> {
                    float rx = t.num(), ry = t.num(), rot = t.num();
                    boolean large = t.num() != 0, sweep = t.num() != 0;
                    float nx = ox + t.num(), ny = oy + t.num();
                    arc(p, x, y, rx, ry, large, sweep, nx, ny);
                    x = nx;
                    y = ny;
                }
                case 'Z' -> {
                    p.close();
                    x = sx;
                    y = sy;
                }
                case 'O' -> p.addCircle(t.num(), t.num(), t.num(), Path.Direction.CW);
                case 'R' -> {
                    float rx0 = t.num(), ry0 = t.num(), w = t.num(), h = t.num(), r = t.num();
                    p.addRoundRect(new RectF(rx0, ry0, rx0 + w, ry0 + h), r, r, Path.Direction.CW);
                }
                default -> throw new IllegalArgumentException("unsupported path command " + cmd + " in " + d);
            }
        }
        return p;
    }

    /** SVG elliptical arc (no rotation) from (x0,y0) to (x,y). */
    private static void arc(Path p, float x0, float y0, float rx, float ry, boolean large, boolean sweep, float x,
            float y) {
        if (rx == 0 || ry == 0) {
            p.lineTo(x, y);
            return;
        }
        double dx2 = (x0 - x) / 2.0, dy2 = (y0 - y) / 2.0;
        rx = Math.abs(rx);
        ry = Math.abs(ry);
        double lambda = dx2 * dx2 / (rx * rx) + dy2 * dy2 / (ry * ry);
        if (lambda > 1) {
            rx *= Math.sqrt(lambda);
            ry *= Math.sqrt(lambda);
        }
        double num = rx * rx * ry * ry - rx * rx * dy2 * dy2 - ry * ry * dx2 * dx2;
        double den = rx * rx * dy2 * dy2 + ry * ry * dx2 * dx2;
        double coef = (large == sweep ? -1 : 1) * Math.sqrt(Math.max(0, num / den));
        double cxp = coef * rx * dy2 / ry, cyp = coef * -ry * dx2 / rx;
        double cx = cxp + (x0 + x) / 2.0, cy = cyp + (y0 + y) / 2.0;
        double t1 = Math.atan2((dy2 - cyp) / ry, (dx2 - cxp) / rx);
        double t2 = Math.atan2((-dy2 - cyp) / ry, (-dx2 - cxp) / rx);
        double dt = t2 - t1;
        if (sweep && dt < 0) dt += 2 * Math.PI;
        if (!sweep && dt > 0) dt -= 2 * Math.PI;
        RectF oval = new RectF((float) (cx - rx), (float) (cy - ry), (float) (cx + rx), (float) (cy + ry));
        p.arcTo(oval, (float) Math.toDegrees(t1), (float) Math.toDegrees(dt), false);
    }

    /** Command letters (any but `e`) and numbers like `-1.5`, `.5.5`, `1e-3`; spaces and commas separate. */
    private static final Pattern TOKEN = Pattern.compile("[a-df-zA-Z]|[-+]?(\\d+\\.?\\d*|\\.\\d+)([eE][-+]?\\d+)?|[^ ,]");

    private static final class Tok {
        private final List<String> parts = new ArrayList<>();
        private int i;

        Tok(String d) {
            Matcher m = TOKEN.matcher(d);
            while (m.find()) parts.add(m.group());
        }

        boolean more() { return i < parts.size(); }
        boolean isCommand() { return Character.isLetter(parts.get(i).charAt(0)); }
        char command() { return parts.get(i++).charAt(0); }
        /** The next number; NumberFormatException (an IllegalArgumentException) when there is none. */
        float num() { return Float.parseFloat(more() ? parts.get(i++) : ""); }
    }
}
