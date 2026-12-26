import java.awt.*;
import java.awt.geom.*;
import java.awt.image.BufferedImage;
import java.io.File;
import java.nio.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;

/** Paints a draw list as `Surface.java` does, near enough to judge a layout. Fonts and hinting are the computer's. */
public class Shot {
    static ByteBuffer list;
    static float f() { return list.getFloat(); }
    static Color colour() { return new Color(list.getInt(), true); }

    public static void main(String[] a) throws Exception {
        float scale = 2;
        list = ByteBuffer.wrap(Files.readAllBytes(Path.of(a[0]))).order(ByteOrder.LITTLE_ENDIAN);
        int w = Math.round(f() * scale), h = Math.round(f() * scale);
        BufferedImage image = new BufferedImage(w, h, BufferedImage.TYPE_INT_RGB);
        Graphics2D g = image.createGraphics();
        g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
        g.setRenderingHint(RenderingHints.KEY_STROKE_CONTROL, RenderingHints.VALUE_STROKE_PURE);
        g.setRenderingHint(RenderingHints.KEY_FRACTIONALMETRICS, RenderingHints.VALUE_FRACTIONALMETRICS_ON);
        g.scale(scale, scale);
        java.util.ArrayDeque<Shape> clips = new java.util.ArrayDeque<>();
        while (list.hasRemaining()) switch (list.getInt()) {
            case 1 -> { g.setColor(colour()); g.fill(round()); }
            case 11 -> {
                g.setColor(colour());
                float x = f(), y = f(), w1 = f(), h1 = f(), top = f(), bottom = f();
                Area over = new Area(new RoundRectangle2D.Float(x, y, w1, h1, 2 * top, 2 * top));
                Area under = new Area(new RoundRectangle2D.Float(x, y, w1, h1, 2 * bottom, 2 * bottom));
                over.intersect(new Area(new Rectangle2D.Float(x, y, w1, h1 / 2)));
                under.intersect(new Area(new Rectangle2D.Float(x, y + h1 / 2, w1, h1 / 2)));
                over.add(under);
                g.fill(over);
            }
            case 2 -> words(g);
            case 3 -> { g.setColor(colour()); float r = f(); for (int n = list.getInt(); n > 0; n -= 2) g.fill(new Ellipse2D.Float(f() - r, f() - r, 2 * r, 2 * r)); }
            case 4 -> {
                g.setColor(colour());
                g.setStroke(new BasicStroke(f(), BasicStroke.CAP_ROUND, BasicStroke.JOIN_ROUND));
                Path2D p = new Path2D.Float();
                for (int n = list.getInt(), i = 0; i < n; i += 2) if (i == 0) p.moveTo(f(), f()); else p.lineTo(f(), f());
                g.draw(p);
            }
            case 5 -> { Shape old = g.getClip(); clips.push(old == null ? new Rectangle(-1, -1, w, h) : old); g.clip(round()); }
            case 6 -> g.setClip(clips.pop());
            case 7 -> { g.setColor(colour()); Shape box = round(); g.setStroke(new BasicStroke(f())); g.draw(box); }
            case 8 -> {
                g.setColor(colour());
                Path2D p = new Path2D.Float();
                for (int n = list.getInt(), i = 0; i < n; i += 2) if (i == 0) p.moveTo(f(), f()); else p.lineTo(f(), f());
                g.fill(p);
            }
            case 10 -> {
                float[] at = new float[list.getInt()];
                for (int i = 0; i < at.length; i++) at[i] = f();
                Color[] of = new Color[at.length / 2];
                for (int i = 0; i < of.length; i++) of[i] = colour();
                // The strip's middle in one colour each: near enough to see where it runs.
                g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_OFF);
                for (int i = 2; i < of.length; i++) {
                    Path2D p = new Path2D.Float();
                    for (int k = i - 2; k <= i; k++) if (k == i - 2) p.moveTo(at[2 * k], at[2 * k + 1]); else p.lineTo(at[2 * k], at[2 * k + 1]);
                    g.setColor(new Color(of[i].getRed(), of[i].getGreen(), of[i].getBlue(), (of[i].getAlpha() + of[i - 1].getAlpha() + of[i - 2].getAlpha()) / 3));
                    g.fill(p);
                }
                g.setRenderingHint(RenderingHints.KEY_ANTIALIASING, RenderingHints.VALUE_ANTIALIAS_ON);
            }
            // Android has the picture; here its number shows where it goes.
            case 9 -> {
                int number = list.getInt();
                Shape box = round();
                g.setPaint(new GradientPaint(0, 0, new Color(0x5566AA), 0, h / scale, new Color(0xAA5588)));
                g.fill(box);
                g.setColor(Color.WHITE);
                g.setFont(new Font("Inter", Font.PLAIN, 1).deriveFont(11f));
                g.drawString("#" + number, (float) box.getBounds2D().getCenterX() - 8, (float) box.getBounds2D().getCenterY() + 4);
            }
            default -> throw new IllegalStateException("mark at " + list.position());
        }
        ImageIO(image, a[1]);
    }

    static void ImageIO(BufferedImage image, String to) throws Exception { javax.imageio.ImageIO.write(image, "png", new File(to)); }

    static Shape round() { float x = f(), y = f(), w = f(), h = f(), r = f(); return new RoundRectangle2D.Float(x, y, w, h, 2 * r, 2 * r); }

    static void words(Graphics2D g) {
        g.setColor(colour());
        float size = f(), room = f(), least = f(), x = f(), y = f();
        int weight = list.getInt(), align = list.getInt();
        int how = list.getInt();
        boolean label = (how & 1) == 1;
        byte[] b = new byte[list.getInt()];
        list.get(b);
        list.position(list.position() + 3 & ~3);
        String s = new String(b, StandardCharsets.UTF_8);
        Font font = new Font((how & 2) == 2 ? "Liberation Mono" : "Inter", weight >= 600 ? Font.BOLD : Font.PLAIN, 1).deriveFont(size);
        double wide = font.getStringBounds(s, g.getFontRenderContext()).getWidth(), widest = wide;
        if (label) for (String c : new String[] {s.toUpperCase(), s.toLowerCase()}) widest = Math.max(widest, font.getStringBounds(c, g.getFontRenderContext()).getWidth());
        if (room > 0 && widest > room && least > 0) { font = font.deriveFont((float) Math.max(least, size * room / widest)); wide = font.getStringBounds(s, g.getFontRenderContext()).getWidth(); }
        while (!label && room > 0 && wide > room + .01 && s.length() > 1) { s = s.substring(0, s.length() - (s.endsWith("…") ? 2 : 1)) + "…"; wide = font.getStringBounds(s, g.getFontRenderContext()).getWidth(); }
        var m = font.getLineMetrics(s, g.getFontRenderContext());
        g.setFont(font);
        g.drawString(s, (float) (x - (align == 0 ? 0 : align == 1 ? wide / 2 : wide)), y + (m.getAscent() - m.getDescent()) / 2);
    }
}
