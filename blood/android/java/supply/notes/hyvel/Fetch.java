package supply.notes.hyvel;

import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;

import java.io.File;
import java.io.IOException;
import java.nio.MappedByteBuffer;
import java.util.Arrays;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.stream.Collectors;

/**
 * Gets the files that a person's choices need and the APK hasn't, such as the words of a language. Blood says which: `config/files.blood`.
 * Android runs this as soon as there is a network, also when no screen of Hyvel's is open, and again when it didn't work out.
 */
public final class Fetch extends JobService {
    private static final int ID = 116;
    /** `App.told` calls these so. */
    private static final int GETTING = 27, GOT = 28;
    /** One at a time, also when Android starts the job again before the last one noticed that it was stopped. */
    static final ExecutorService LINE = Executors.newSingleThreadExecutor();
    /** What stops the job under way; null when there is none. It looks for more to do before it ends. */
    private static volatile AtomicBoolean running;
    /** How getting a file ended, when it isn't here. What was another file than promised isn't tried again until someone asks, or the next start. */
    static final Map<String, Integer> STUCK = new ConcurrentHashMap<>();

    record Wanted(String name, long size, String digest, String url) {}

    static File dir(Context c) { return new File(c.getNoBackupFilesDir(), "fetched"); }

    static List<String> stuck() { return STUCK.entrySet().stream().map(e -> e.getKey() + "=" + e.getValue()).collect(Collectors.toList()); }

    static List<Wanted> wanted(Context c) {
        byte[] settings = Errands.bytes(Errands.settings(c));
        return Arrays.stream(Core.text(out -> Core.wanted(settings, out)).split("\n")).filter(line -> !line.isEmpty()).map(line -> line.split(" "))
                .map(w -> new Wanted(w[0], Long.parseLong(w[1]), w[2], w[3])).collect(Collectors.toList());
    }

    /** What isn't here and can be had. The ones that didn't come last time are tried after the others. */
    private static List<Wanted> missing(Context c, List<Wanted> files) {
        return files.stream().filter(w -> new File(dir(c), w.name).length() != w.size && STUCK.getOrDefault(w.name, Errands.LOST) != Errands.BROKEN)
                .sorted(Comparator.comparing(w -> STUCK.containsKey(w.name))).collect(Collectors.toList());
    }

    /** Whenever the settings changed, and when a file turned out to be damaged. Does nothing when all is here. */
    static void look(Context c) {
        KeyboardService.DISK.execute(() -> { if (running == null && !missing(c, wanted(c)).isEmpty()) schedule(c); });
    }

    /** At a start of the keyboard. What nobody wants any more goes only then: people change their minds within a minute. */
    static void tidy(Context c) {
        KeyboardService.DISK.execute(() -> {
            List<Wanted> files = wanted(c);
            List<String> wanted = files.stream().map(Wanted::name).collect(Collectors.toList());
            for (File f : Errands.files(dir(c))) if (!wanted.contains(f.getName().replace(".part", ""))) f.delete();
            for (File f : Errands.files(c.getCodeCacheDir())) {
                String name = f.getName();
                if (name.contains(".laid.blood-tmp-") && !name.contains(".blood-tmp-" + android.os.Process.myPid() + "-")) f.delete();
                if (name.startsWith("ja") || name.startsWith("zh") || name.length() == 7 && name.endsWith(".laid") && !name.equals("en.laid")) {
                    if (wanted.stream().noneMatch(w -> w.startsWith(name.substring(0, 2) + "-"))) f.delete();
                }
            }
            if (running == null && !missing(c, files).isEmpty()) schedule(c);
        });
    }

    /** The person asks for another try. */
    static void again(Context c) {
        STUCK.clear();
        look(c);
    }

    /** At once if there is a network, unless Hyvel had too many such jobs today: then when Android sees fit. While the
     * job runs this would end it, so the job itself looks for more to do instead. */
    private static void schedule(Context c) {
        for (boolean soon : new boolean[] {true, false}) {
            try {
                if (c.getSystemService(JobScheduler.class).schedule(new JobInfo.Builder(ID, new ComponentName(c, Fetch.class))
                        .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPersisted(true).setExpedited(soon).build()) == JobScheduler.RESULT_SUCCESS) return;
            } catch (IllegalStateException | SecurityException e) { /* The next start tries again. */ }
        }
    }

    /** One of these files, or null when it isn't here. Its name has the start of its digest: when that isn't right, it is got again. */
    static MappedByteBuffer open(Context c, String name) {
        File file = new File(dir(c), name);
        try {
            MappedByteBuffer all = Errands.map(file);
            if (name.contains("-" + Errands.sum(all).substring(0, 8) + ".")) return all;
        } catch (IOException e) { return null; }
        file.delete();
        c.getMainExecutor().execute(() -> KeyboardService.changed(name));
        look(c);
        return null;
    }

    // The job.

    @Override public boolean onStartJob(JobParameters job) {
        AtomicBoolean mine = running = new AtomicBoolean();
        LINE.execute(() -> {
            boolean again = get(mine);
            getMainExecutor().execute(() -> {
                if (mine.get()) return;
                running = null;
                jobFinished(job, again);
                // Something may have been chosen just now. What didn't work out waits its time instead.
                if (!again) look(this);
            });
        });
        return true;
    }

    /** The network is gone, or this took too long. It goes on where it was. */
    @Override public boolean onStopJob(JobParameters job) {
        AtomicBoolean mine = running;
        running = null;
        if (mine != null) synchronized (mine) { mine.set(true); mine.notifyAll(); }
        return true;
    }

    /** Gets what is missing, one after the other. True if there is more to try, later. */
    private boolean get(AtomicBoolean stopped) {
        Set<String> tried = new HashSet<>();
        dir(this).mkdirs();
        while (!stopped.get()) {
            Wanted w = missing(this, wanted(this)).stream().filter(m -> !tried.contains(m.name)).findFirst().orElse(null);
            if (w == null) break;
            File part = new File(dir(this), w.name + ".part");
            boolean half = part.exists();
            int how = Errands.get(w.url, part, w.size, w.digest, false, stopped, n -> say(GETTING, n, w.name));
            // Then what was here of it may have been damaged.
            if (how == Errands.BROKEN && half) continue;
            tried.add(w.name);
            if (how == Errands.WORKS && !part.renameTo(new File(dir(this), w.name))) how = Errands.FULL;
            if (how == Errands.WORKS) {
                STUCK.remove(w.name);
                getMainExecutor().execute(() -> KeyboardService.changed(w.name));
            } else if (!stopped.get()) STUCK.put(w.name, how);
            say(GOT, how, w.name);
            // The others would fare no better.
            if (how == Errands.LOST || how == Errands.FULL) return true;
        }
        return false;
    }

    /** For the settings, if they are open. */
    private void say(int what, long n, String name) { getMainExecutor().execute(() -> SettingsActivity.hear(what, n, name)); }
}
