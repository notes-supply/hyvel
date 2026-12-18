package supply.notes.devkeyboard;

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
import android.content.pm.PackageManager;
import android.os.Build;
import android.provider.Settings;

import java.util.concurrent.TimeUnit;

/** Android may drop the schedule on force-stop. Only a separate, explicit opt-in authorizes checks. */
public final class UpdateJob extends JobService {
    private static final String CHANNEL = "hyvel-updates";
    private static final int ID = 115;
    private JobParameters running;

    static boolean enabled(Context c) {
        return Updates.preferences(c).getBoolean("alerts", false);
    }

    static boolean needsPermission(Context c) {
        return Build.VERSION.SDK_INT >= 33 && c.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS)
                != PackageManager.PERMISSION_GRANTED;
    }

    static boolean allowed(Context c) {
        var manager = c.getSystemService(NotificationManager.class);
        NotificationChannel channel = manager.getNotificationChannel(CHANNEL);
        return !needsPermission(c) && manager.areNotificationsEnabled()
                && (channel == null || channel.getImportance() != NotificationManager.IMPORTANCE_NONE);
    }

    static Intent settings(Context c) {
        Intent intent = new Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, c.getPackageName());
        if (c.getSystemService(NotificationManager.class).areNotificationsEnabled()) {
            intent.setAction(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_CHANNEL_ID, CHANNEL);
        }
        return intent;
    }

    static boolean enable(Context c) {
        if (!allowed(c) || !schedule(c)) return false;
        Updates.preferences(c).edit().putBoolean("alerts", true).apply();
        return true;
    }

    static void restore(SettingsActivity a) {
        if (!enabled(a)) return;
        if (!allowed(a)) {
            Updates.get(a).cancel(true);
            dismiss(a);
        }
        // Keep the schedule while blocked. onStartJob checks permission before any request.
        if (a.getSystemService(JobScheduler.class).getPendingJob(ID) == null && !schedule(a)) {
            a.status("Couldn’t restore update checks. Turn notifications off and on to retry.");
        }
    }

    private static boolean schedule(Context c) {
        c.getSystemService(NotificationManager.class).createNotificationChannel(
                new NotificationChannel(CHANNEL, "Hyvel updates", NotificationManager.IMPORTANCE_LOW));
        JobInfo job = new JobInfo.Builder(ID, new ComponentName(c, UpdateJob.class))
                .setRequiredNetworkType(JobInfo.NETWORK_TYPE_ANY)
                .setPeriodic(TimeUnit.DAYS.toMillis(1))
                .setPersisted(true).build();
        try {
            return c.getSystemService(JobScheduler.class).schedule(job) == JobScheduler.RESULT_SUCCESS;
        } catch (IllegalStateException | SecurityException e) { return false; }
    }

    static void disable(Context c) {
        Updates.preferences(c).edit().putBoolean("alerts", false).apply();
        c.getSystemService(JobScheduler.class).cancel(ID);
        Updates.get(c).cancel(true);
        dismiss(c);
    }

    static void dismiss(Context c) { c.getSystemService(NotificationManager.class).cancel(ID); }

    static boolean notify(Context c, AppUpdate update) {
        if (!enabled(c) || !allowed(c)) return false;
        Intent about = new Intent(c, SettingsActivity.class).putExtra("page", "about")
                .addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP | Intent.FLAG_ACTIVITY_SINGLE_TOP);
        Notification notice = new Notification.Builder(c, CHANNEL)
                .setSmallIcon(R.drawable.ic_update)
                .setContentTitle("Hyvel " + update.version() + " is available")
                .setContentText("Review build " + update.code() + " and choose when to download.")
                .setContentIntent(PendingIntent.getActivity(c, ID, about, PendingIntent.FLAG_IMMUTABLE | PendingIntent.FLAG_UPDATE_CURRENT))
                .setOnlyAlertOnce(true).setAutoCancel(true).build();
        try {
            c.getSystemService(NotificationManager.class).notify(ID, notice);
            return true;
        } catch (SecurityException ignored) { return false; }
    }

    @Override public boolean onStartJob(JobParameters params) {
        if (!enabled(this) || !allowed(this) || params.getNetwork() == null) return false;
        boolean started = Updates.get(this).check(params.getNetwork(), () -> {
            if (running != params) return;
            running = null;
            jobFinished(params, false);
        });
        if (started) running = params;
        return started;
    }

    @Override public boolean onStopJob(JobParameters params) {
        // Android already ended this run. Only app-initiated cancellation needs jobFinished.
        if (running != null) {
            running = null;
            Updates.get(this).cancel(true);
        }
        return false;
    }
}
