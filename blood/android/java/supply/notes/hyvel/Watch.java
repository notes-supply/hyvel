package supply.notes.hyvel;

import android.Manifest;
import android.app.Notification;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.app.job.JobInfo;
import android.app.job.JobParameters;
import android.app.job.JobScheduler;
import android.app.job.JobService;
import android.content.ComponentName;
import android.content.Context;
import android.content.Intent;
import android.content.SharedPreferences;
import android.content.pm.PackageManager;
import android.os.Build;
import android.text.format.DateUtils;

import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;
import java.io.IOException;
import java.util.concurrent.TimeUnit;

/**
 * Looks for an update every few hours, for a person who asked for it, and tells them of each one once. It also keeps what any
 * look found, so that the settings app has it at once. Main thread only, but for `keep`.
 */
public class Watch extends JobService {
    /** A person's choices in Android's settings hang on the channel's name. The number is the job's and the notification's. */
    private static final String CHANNEL = "hyvel-updates";
    private static final int ID = 115;
    /** Android may take up to twice as long between two looks. */
    private static final long EVERY = TimeUnit.HOURS.toMillis(3);
    /** `App.told` calls these so. */
    private static final int PHONE = 3, KEPT = 23, LOOK = 24;
    /** Looks without a screen. Blood decides what is an update, here too. */
    private static long looking;
    private JobParameters running;

    private static SharedPreferences kept(Context c) { return c.getSharedPreferences("hyvel-updates", MODE_PRIVATE); }

    static String releases(Context c, String url) {
        File cache = new File(c.getCacheDir(), "releases");
        String saved = Errands.read(cache);
        int end = saved.indexOf('\n');
        try {
            var line = Errands.line(url, 15_000, 30_000);
            line.setRequestProperty("User-Agent", "Hyvel");
            if (end > 0) line.setRequestProperty("If-None-Match", saved.substring(0, end));
            int code = line.getResponseCode();
            if (code == 304 && end > 0) return saved.substring(end + 1);
            if (code != 200) return "";
            try (var in = line.getInputStream()) {
                String text = Errands.text(in, 2 << 20);
                String tag = line.getHeaderField("ETag");
                if (tag != null && tag.matches("(W/)?\"[!-~]{1,256}\"")) Errands.replace(cache, tag + '\n' + text);
                else cache.delete();
                return text;
            }
        } catch (IOException e) { return ""; }
    }

    /** The patch of this offer was of no use, so the next try goes on with the whole app. A new look may find another. */
    static synchronized void whole(Context c, String[] offer) {
        if (kept(c).getString("offer", "").equals(String.join(" ", offer))) kept(c).edit().putString("offer", String.join(" ", offer[0], offer[1], offer[2])).apply();
    }

    static boolean mustAsk(Context c) { return Build.VERSION.SDK_INT >= 33 && c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED; }

    private static boolean allowed(Context c) {
        var all = c.getSystemService(NotificationManager.class);
        NotificationChannel ours = all.getNotificationChannel(CHANNEL);
        return !mustAsk(c) && all.areNotificationsEnabled() && (ours == null || ours.getImportance() != NotificationManager.IMPORTANCE_NONE);
    }

    /** Null, or why nothing changed. */
    static synchronized String turn(Context c, boolean on) {
        // Asked for and refused: the page then says where Android's own switch is.
        kept(c).edit().putBoolean("refused", on && !allowed(c)).apply();
        if (on && !allowed(c)) return null;
        if (on && !schedule(c)) return "Couldn’t schedule update checks";
        kept(c).edit().putBoolean("alerts", on).apply();
        if (on) return null;
        c.getSystemService(JobScheduler.class).cancel(ID);
        dismiss(c);
        return null;
    }

    /** Plans the looks of a person who asked for them, when Android dropped the plan or it is from a build with another one. */
    static synchronized void keep(Context c) {
        if (!kept(c).getBoolean("alerts", false)) return;
        JobInfo now = c.getSystemService(JobScheduler.class).getPendingJob(ID);
        if (now == null || now.getIntervalMillis() != EVERY) schedule(c);
    }

    private static boolean schedule(Context c) {
        c.getSystemService(NotificationManager.class).createNotificationChannel(new NotificationChannel(CHANNEL, "Hyvel updates", NotificationManager.IMPORTANCE_LOW));
        try {
            return c.getSystemService(JobScheduler.class).schedule(new JobInfo.Builder(ID, new ComponentName(c, "supply.notes.devkeyboard.UpdateJob"))
                    .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY).setPeriodic(EVERY).setPersisted(true).build()) == JobScheduler.RESULT_SUCCESS;
        } catch (IllegalStateException | SecurityException e) { return false; }
    }

    private static long build(Context c) {
        try { return c.getPackageManager().getPackageInfo(c.getPackageName(), 0).getLongVersionCode(); }
        catch (PackageManager.NameNotFoundException e) { throw new IllegalStateException(e); }
    }

    /** Tells the settings app what is kept, and puts right what an update or Android changed meanwhile. */
    static void tell(Context c, long app) {
        SharedPreferences kept = kept(c);
        // What was found was for the build before this one.
        if (kept.getLong("installed", -1) != build(c)) found(c, "", "", 0);
        boolean on = kept.getBoolean("alerts", false), can = allowed(c);
        keep(c);
        if (on && !can) dismiss(c);
        long at = kept.getLong("checked", 0);
        String last = at == 0 ? "" : DateUtils.formatDateTime(c, at, DateUtils.FORMAT_SHOW_DATE | DateUtils.FORMAT_SHOW_TIME);
        Core.told(app, KEPT, (on ? 1 : 0) | (!can && (on || kept.getBoolean("refused", false)) ? 2 : 0), last + '\0' + kept.getString("offer", "") + '\0' + kept.getString("notes", ""));
    }

    /** `offer` is `Offer.saved`, or "" when there is nothing newer. Files of other offers go. */
    static void found(Context c, String offer, String notes, long at) {
        SharedPreferences kept = kept(c);
        if (!offer.equals(kept.getString("offer", ""))) dismiss(c);
        kept.edit().putLong("checked", at).putLong("installed", build(c)).putString("offer", offer).putString("notes", notes).apply();
        Errands.UPDATES.execute(() -> {
            String apk = kept.getString("offer", "").split(" ", 2)[0];
            for (File f : Errands.files(new File(c.getCacheDir(), "updates"))) {
                if (apk.isEmpty() || !(f.getName().equals(apk) || f.getName().startsWith(apk + "."))) f.delete();
            }
        });
    }

    /** The person has the offer in front of them. */
    static void seen(Context c) {
        dismiss(c);
        kept(c).edit().putLong("seen", code(kept(c).getString("offer", ""))).apply();
    }

    /** The build in "hyvel-0.7.66-alpha-126.apk 41000000 sha256:…". */
    private static long code(String offer) { return offer.isEmpty() ? 0 : Long.parseLong(offer.substring(offer.lastIndexOf('-', offer.indexOf(".apk ")) + 1, offer.indexOf(".apk "))); }

    private static void dismiss(Context c) { c.getSystemService(NotificationManager.class).cancel(ID); }

    // The job.

    @Override public boolean onStartJob(JobParameters job) {
        if (!kept(this).getBoolean("alerts", false) || !allowed(this)) return false;
        running = job;
        if (looking == 0) looking = Core.settings();
        try { Core.told(looking, PHONE, 0, new JSONObject().put("build", build(this)).toString()); }
        catch (JSONException e) { throw new IllegalStateException(e); }
        Core.told(looking, LOOK, 0, "");
        obey();
        return running != null;
    }

    /** Android ended this one. What is still on its way is heard all the same. */
    @Override public boolean onStopJob(JobParameters job) { running = null; return false; }

    private void obey() {
        Errands errands = new Errands(this, (what, n, text) -> getMainExecutor().execute(() -> { Core.told(looking, what, n, text); obey(); }));
        boolean[] waits = {false};
        Errands.asks(looking, (what, n, text) -> {
            // GitHub's list, and the proof that an offer is ours. Words are for a screen.
            if (what == 16 || what == 17) { waits[0] = true; errands.run(what, n, text.split("\0", -1)); }
            if (what == 28) announce(text.substring(0, text.indexOf('\0')), text.substring(text.indexOf('\0') + 1));
        });
        if (waits[0] || running == null) return;
        jobFinished(running, false);
        running = null;
    }

    private void announce(String offer, String notes) {
        found(this, offer, notes, System.currentTimeMillis());
        long code = code(offer);
        if (code <= kept(this).getLong("seen", 0) || !kept(this).getBoolean("alerts", false) || !allowed(this)) return;
        Intent about = new Intent(this, SettingsActivity.class).putExtra("page", "about").addFlags(Intent.FLAG_ACTIVITY_NEW_TASK);
        getSystemService(NotificationManager.class).notify(ID, new Notification.Builder(this, CHANNEL).setSmallIcon(R.drawable.ic_update)
                .setContentTitle("Hyvel " + offer.substring("hyvel-".length(), offer.indexOf("-" + code + ".apk")) + " is available")
                .setContentText("Review build " + code + " and choose when to download.")
                .setContentIntent(PendingIntent.getActivity(this, ID, about, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .setOnlyAlertOnce(true).setAutoCancel(true).build());
        kept(this).edit().putLong("seen", code).apply();
    }
}
