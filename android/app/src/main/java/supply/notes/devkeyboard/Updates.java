package supply.notes.devkeyboard;

import android.app.Application;
import android.content.Context;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.net.Network;

import java.io.File;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.concurrent.Executor;
import java.util.concurrent.Executors;

/** The About screen and Android's periodic job share one request. All state changes run on main. */
final class Updates {
    enum Step { CHECK, DOWNLOAD, VERIFY }
    private static Updates instance;
    static Updates get(Context c) {
        if (instance == null) instance = new Updates((Application) c.getApplicationContext());
        return instance;
    }

    private final Application app;
    private final SharedPreferences prefs;
    private final Executor main;
    private final Executor io = Executors.newSingleThreadExecutor(r -> new Thread(r, "hyvel-updates"));
    private final LinkedHashSet<Runnable> observers = new LinkedHashSet<>();
    private AppUpdate.Call active;
    private Runnable scheduledJob;
    final String version;
    final long installed;
    AppUpdate offer;
    String notes = "";
    long checked;
    Step step;
    int percent;
    String problem;

    static SharedPreferences preferences(Context c) {
        return c.getSharedPreferences("hyvel-updates", Context.MODE_PRIVATE);
    }

    private Updates(Application app) {
        this.app = app;
        main = app.getMainExecutor();
        try {
            var info = app.getPackageManager().getPackageInfo(app.getPackageName(), 0);
            version = info.versionName;
            installed = info.getLongVersionCode();
        } catch (PackageManager.NameNotFoundException e) { throw new IllegalStateException(e); }
        prefs = preferences(app);
        offer = AppUpdate.restore(prefs.getString("offer", ""), installed);
        if (prefs.getLong("installed", -1) == installed) {
            checked = prefs.getLong("checked", 0);
            if (offer != null) notes = prefs.getString("notes", "");
        }
        retireFiles(offer);
        if (offer == null) UpdateJob.dismiss(app);
    }

    String build() { return version + " · Build " + installed; }
    boolean ready() { return offer != null && offer.file(app).length() == offer.size(); }

    // Only this serial worker writes the update cache. A cancelled download cannot replace a retry.
    private void retireFiles(AppUpdate keep) {
        io.execute(() -> {
            new File(app.getCacheDir(), "hyvel-update.part").delete();
            File[] files = new File(app.getCacheDir(), "updates").listFiles();
            if (files != null) for (File file : files) {
                if (keep == null || !file.getName().equals(keep.cacheName())) file.delete();
            }
        });
    }

    void observe(Runnable listener) { observers.add(listener); }
    void detach(Runnable listener) { observers.remove(listener); }
    private void changed() { for (Runnable listener : List.copyOf(observers)) listener.run(); }

    void seen() {
        UpdateJob.dismiss(app);
        if (offer != null && unseen()) prefs.edit().putLong("seen", offer.code()).apply();
    }

    private boolean unseen() { return prefs.getLong("seen", 0) < offer.code(); }

    private AppUpdate.Call begin(Step action, Runnable jobDone) {
        if (active != null) return null;
        step = action;
        active = new AppUpdate.Call();
        scheduledJob = jobDone;
        problem = null;
        percent = 0;
        changed();
        return active;
    }

    void cancel(boolean automatic) {
        if (active == null || (scheduledJob != null) != automatic || step == Step.VERIFY) return;
        if (active.cancel()) finish(active, null, scheduledJob);
    }

    boolean check(Network network, Runnable jobDone) {
        AppUpdate.Call request = begin(Step.CHECK, jobDone);
        if (request == null) return false;
        io.execute(() -> {
            AppUpdate.Check result;
            try {
                result = request.releases(app, network, installed);
            } catch (Exception e) {
                String message = e instanceof SecurityException
                        ? "Couldn’t verify this release with your installed app’s signing key."
                        : "Couldn’t check GitHub. Try again later.";
                main.execute(() -> finish(request, jobDone == null ? message : null, jobDone));
                return;
            }
            main.execute(() -> {
                if (request != active) return;
                AppUpdate found = result.offer();
                notes = result.notes();
                checked = System.currentTimeMillis();
                if (!java.util.Objects.equals(offer, found)) {
                    UpdateJob.dismiss(app);
                    retireFiles(found);
                }
                offer = found;
                prefs.edit().putLong("checked", checked).putLong("installed", installed)
                        .putString("offer", found == null ? "" : found.saved()).putString("notes", notes).apply();
                finish(request, null, null);
                // Open About screens have already acknowledged the result in changed().
                if (jobDone != null && found != null && unseen() && UpdateJob.notify(app, found)) {
                    prefs.edit().putLong("seen", found.code()).apply();
                }
                if (jobDone != null) jobDone.run();
            });
        });
        return true;
    }

    void download() { transfer(null); }
    void verify(Runnable install) { transfer(install); }

    private void transfer(Runnable install) {
        AppUpdate selected = offer;
        if (selected == null) return;
        AppUpdate.Call request = begin(install == null ? Step.DOWNLOAD : Step.VERIFY, null);
        if (request == null) return;
        io.execute(() -> {
            try {
                if (install == null) {
                    selected.download(app, request, value -> main.execute(() -> {
                        if (request == active) {
                            percent = value;
                            changed();
                        }
                    }));
                } else selected.verify(app, request);
                main.execute(() -> finish(request, null, install));
            } catch (Exception e) {
                selected.file(app).delete();
                String message = e instanceof SecurityException
                        ? "This update doesn’t match the installed app or its signing key."
                        : install != null ? "The saved update couldn’t be verified. Download it again."
                        : e instanceof AppUpdate.BadDownload ? "The download didn’t match the release. Please try again."
                        : "Download failed. Check your connection and free space, then try again.";
                main.execute(() -> finish(request, message, null));
            }
        });
    }

    private void finish(AppUpdate.Call request, String error, Runnable done) {
        if (request != active) return;
        active = null;
        scheduledJob = null;
        step = null;
        problem = error;
        changed();
        if (done != null) done.run();
    }
}
