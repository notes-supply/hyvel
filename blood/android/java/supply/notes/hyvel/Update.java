package supply.notes.hyvel;

import static supply.notes.hyvel.Errands.*;

import android.content.Context;

import java.io.File;
import java.io.IOException;
import java.net.HttpURLConnection;
import java.util.concurrent.atomic.AtomicBoolean;

final class Update extends AtomicBoolean {
    volatile HttpURLConnection line;

    void cancel() {
        synchronized (this) { if (getAndSet(true)) return; notifyAll(); }
        HttpURLConnection pending = line;
        if (pending != null) new Thread(pending::disconnect).start();
    }

    private int download(String folder, String[] offer, int index, File part, Told told) {
        long size = Long.parseLong(offer[index + 1]);
        String digest = offer[index + 2].substring(7);
        int attempts = index == 3 || part.exists() ? 2 : 1;
        while (attempts-- > 0 && !get()) {
            told.by(12, Math.min(100, part.length() * 100 / size), Long.toString(size));
            int how = Errands.get(folder + offer[index], part, size, digest, true, this, n -> {
                if (!get()) told.by(12, n * 100 / size, Long.toString(size));
            }, index == 3);
            if (how != BROKEN) return how;
        }
        return BROKEN;
    }

    private int rebuild(Context c, File patch, String[] offer, File file) {
        File output = new File(file + ".making");
        long size = Long.parseLong(offer[1]);
        if (output.exists() && !output.delete()) return FULL;
        if (file.getParentFile().getUsableSpace() < size) return FULL;
        try {
            Patch.apply(offer[3].equals("full.patch") ? null : c.getApplicationInfo().sourceDir, patch, output, size, this);
            if (output.length() != size || !offer[2].equals("sha256:" + sum(map(output)))) return BROKEN;
            return !get() && output.renameTo(file) ? WORKS : FULL;
        } catch (IOException | SecurityException e) {
            // What was made so far still takes its room.
            return file.getParentFile().getUsableSpace() < 1 << 20 ? FULL : BROKEN;
        } finally {
            output.delete();
        }
    }

    void fetch(Context c, File dir, String folder, String[] offer, Told told) {
        dir.mkdirs();
        File file = new File(dir, offer[0]), part = new File(file + ".part"), patch = new File(file + ".patch.part");
        int how = MISSING;
        if (offer.length == 6) {
            how = download(folder, offer, 3, patch, told);
            if (how == WORKS && !get()) how = rebuild(c, patch, offer, file);
        }
        if (!get() && (how == MISSING || how == BROKEN)) {
            if (offer.length == 6) {
                patch.delete();
                Watch.whole(c, offer);
            }
            how = download(folder, offer, 0, part, told);
            if (how == WORKS && !get() && !part.renameTo(file)) how = FULL;
        }
        line = null;
        if (!get() && how == WORKS) {
            part.delete();
            patch.delete();
        }
        if (!get()) told.by(13, how == WORKS ? 1 : 0, "");
    }
}
