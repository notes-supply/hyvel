package supply.notes.hyvel;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/** A page of the settings app as Blood has it now (`settings.Page.write`), and nothing Android. */
record Page(int page, int card, int rule, int words, int quiet, int danger, int control, int track, int tint, String arrow,
        boolean dark, boolean back, boolean keys, boolean real, String sample, String lit, String key, String title,
        List<Row> index, List<Row> bar, List<Row> rows, Sheet sheet) {

    enum Kind { Card, Open, Heading, Note, Sample, Words, Switch, Radio, Check, Link, Action, Button, Slider, Field, Progress, Tile, Chip, Cap, Picture }

    /** `settings.Row`, and its picture, so many dp `across` and `high` and `shown` that wide, as a draw list: one character for a byte, so that equal rows are equal. */
    record Row(Kind kind, String id, String title, String about, String value, String wrong, String name,
            int flags, int now, int least, int most, int step, int fill, int ink, int across, int high, int shown, String picture) {
        private boolean has(int bit) { return (flags >> bit & 1) == 1; }
        boolean on() { return has(0); }
        boolean live() { return has(1); }
        boolean beside() { return has(2); }
        boolean under() { return has(3); }
        boolean wide() { return has(4); }
        boolean news() { return has(5); }
        boolean rich() { return has(6); }
        boolean mono() { return has(7); }
    }

    /** In front of the page, with at most three buttons, the main one last. */
    record Sheet(String title, List<Row> rows, List<Row> buttons) {}

    static Page read(ByteBuffer from) {
        from.position(0);
        int[] c = new int[9];
        for (int i = 0; i < c.length; i++) c[i] = from.getInt();
        String arrow = bytes(from);
        boolean dark = from.getInt() == 1, back = from.getInt() == 1, keys = from.getInt() == 1, real = from.getInt() == 1, sample = from.getInt() == 1, sheet = from.getInt() == 1;
        String lit = text(from), key = text(from), title = text(from), words = text(from);
        List<Row> index = rows(from), bar = rows(from), rows = rows(from);
        return new Page(c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], c[8], arrow, dark, back, keys, real, sample ? words : null, lit, key, title,
                index, bar, rows, sheet ? new Sheet(text(from), rows(from), rows(from)) : null);
    }

    private static List<Row> rows(ByteBuffer from) {
        List<Row> all = new ArrayList<>();
        for (int n = from.getInt(); n > 0; n--) {
            all.add(new Row(Kind.valueOf(text(from)), text(from), text(from), text(from), text(from), text(from), text(from),
                    from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), from.getInt(), bytes(from)));
        }
        return all;
    }

    private static String text(ByteBuffer from) { return Surface.text(from); }

    private static String bytes(ByteBuffer from) {
        byte[] all = new byte[from.getInt()];
        from.get(all);
        return new String(all, StandardCharsets.ISO_8859_1);
    }
}
