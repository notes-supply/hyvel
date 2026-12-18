package supply.notes.devkeyboard;

import android.Manifest;
import android.content.Intent;
import android.net.Uri;
import android.provider.Settings;
import android.text.format.DateUtils;
import android.text.format.Formatter;
import android.view.Gravity;
import android.view.View;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.Switch;
import android.widget.TextView;

import androidx.core.content.FileProvider;

/** The About page stays mounted during a check or download, including while its progress changes. */
final class UpdateCard {
    private final SettingsActivity activity;
    private final Updates updates;
    private final TextView title, detail, problem, notes, retry;
    private final FrameLayout primary;
    private final ProgressBar progress;
    private final LinearLayout notification;
    private final Switch alerts;
    private final Theme theme;
    private boolean downloading;

    UpdateCard(SettingsActivity a, Theme theme, LinearLayout card) {
        activity = a;
        updates = Updates.get(a);
        this.theme = theme;
        LinearLayout body = Ui.padded(a, 12, 12);
        card.addView(body);
        TextView installed = Ui.text(a, theme, "Installed · " + updates.build(), 15, true);
        Ui.leading(installed, "keyboard", theme.control).setCompoundDrawablePadding(Ui.dp(a, 10));
        body.addView(installed);
        title = Ui.heading(a, theme, "");
        title.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        body.addView(title);
        detail = Ui.body(a, theme, "");
        detail.setPadding(0, 0, 0, Ui.dp(a, 14));
        body.addView(detail);
        problem = Ui.text(a, theme, "", 14, false);
        problem.setTextColor(theme.danger);
        problem.setPadding(0, 0, 0, Ui.dp(a, 12));
        problem.setAccessibilityLiveRegion(View.ACCESSIBILITY_LIVE_REGION_POLITE);
        body.addView(problem);
        progress = new ProgressBar(a, null, android.R.attr.progressBarStyleHorizontal);
        progress.setProgressTintList(android.content.res.ColorStateList.valueOf(theme.control));
        body.addView(progress, -1, Ui.dp(a, 24));
        primary = new FrameLayout(a);
        body.addView(primary, -1, -2);
        LinearLayout links = Ui.row(a);
        body.addView(links);
        notes = Ui.action(a, "Release notes", 14, theme.control, "Release notes on GitHub",
                v -> {
                    AppUpdate offer = updates.offer;
                    if (offer != null && updates.step == null) open(new Intent(Intent.ACTION_VIEW, Uri.parse(offer.notes())));
                });
        retry = Ui.action(a, "Check again", 14, theme.control, "Check again", v -> updates.check(null, null));
        for (TextView link : new TextView[]{notes, retry}) {
            link.setGravity(Gravity.CENTER);
            links.addView(link, new LinearLayout.LayoutParams(0, -2, 1));
        }
        card.addView(notification = Ui.column(a));
        alerts = Ui.switchRow(activity, theme, notification, "Notify about updates",
                "Check GitHub about once a day. You choose when to download.", UpdateJob.enabled(activity), on -> {
                    if (on == UpdateJob.enabled(activity)) return;
                    if (!on) UpdateJob.disable(activity);
                    else if (UpdateJob.needsPermission(activity)) {
                        activity.requestPermissions(new String[]{Manifest.permission.POST_NOTIFICATIONS}, SettingsActivity.REQ_UPDATES);
                        return;
                    } else if (!UpdateJob.allowed(activity)) {
                        open(UpdateJob.settings(activity));
                    } else enable(activity);
                    refresh();
                });
        refresh();
    }

    void refresh() {
        boolean enabled = UpdateJob.enabled(activity);
        alerts.setChecked(enabled);
        if (notification.getChildCount() > 1) notification.removeViewAt(1);
        if (!UpdateJob.allowed(activity) && (enabled || activity.getPreferences(0).getBoolean("notificationsDeclined", false))) {
            notification.addView(Ui.navRow(activity, theme, "info", "Notification settings",
                    enabled ? "Checks are paused while notifications are blocked." : "Android blocked notifications. You can still check manually.",
                    null, v -> open(UpdateJob.settings(activity))));
        }
        render();
    }

    static void enable(SettingsActivity a) {
        if (!UpdateJob.enable(a)) a.status("Couldn’t schedule update checks");
    }

    void render() {
        AppUpdate offer = updates.offer;
        if (downloading && updates.step == Updates.Step.DOWNLOAD) {
            progress(offer);
            return;
        }
        downloading = updates.step == Updates.Step.DOWNLOAD;
        boolean busy = updates.step != null;
        progress.setVisibility(busy ? View.VISIBLE : View.GONE);
        progress.setIndeterminate(!downloading);
        notes.setVisibility(offer != null && !busy ? View.VISIBLE : View.GONE);
        retry.setVisibility(notes.getVisibility());
        problem.setVisibility(updates.problem == null ? View.GONE : View.VISIBLE);
        problem.setText(updates.problem);
        if (updates.step == Updates.Step.CHECK) {
            title.setText(R.string.update_checking);
            detail.setText(R.string.update_checking_detail);
            button("Checking…", null);
        } else if (downloading) {
            title.setText(activity.getString(R.string.update_download_title, offer.version()));
            progress(offer);
            button("Cancel download", () -> updates.cancel(false));
        } else if (updates.step == Updates.Step.VERIFY) {
            title.setText(R.string.update_verify_title);
            detail.setText(R.string.update_verify_detail);
            button("Verifying…", null);
        } else if (offer == null) {
            boolean current = updates.checked > 0 && updates.problem == null;
            title.setText(current ? R.string.update_current : R.string.update_title);
            detail.setText(current ? activity.getString(R.string.update_last_check,
                    DateUtils.formatDateTime(activity, updates.checked, DateUtils.FORMAT_SHOW_DATE | DateUtils.FORMAT_SHOW_TIME))
                    : activity.getString(R.string.update_hint));
            button("Check for updates", () -> updates.check(null, null));
        } else {
            title.setText(activity.getString(R.string.update_version, offer.version()));
            if (!updates.ready()) {
                detail.setText(activity.getString(R.string.update_available, offer.code()));
                button("Download · " + Formatter.formatShortFileSize(activity, offer.size()), updates::download);
            } else if (!activity.getPackageManager().canRequestPackageInstalls()) {
                detail.setText(activity.getString(R.string.update_allow, offer.code()));
                button("Allow updates from Hyvel", () -> open(new Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES,
                        Uri.parse("package:" + activity.getPackageName()))));
            } else {
                detail.setText(activity.getString(R.string.update_ready, offer.code()));
                button("Install update", () -> install(offer));
            }
        }
    }

    private void progress(AppUpdate offer) {
        detail.setText(updates.percent == 100 ? activity.getString(R.string.update_download_check) :
                activity.getString(R.string.update_progress, updates.percent, Formatter.formatShortFileSize(activity, offer.size())));
        progress.setProgress(updates.percent);
    }

    // A finger held on Cancel must never release on Install when verification finishes.
    private void button(String label, Runnable tap) {
        TextView current = (TextView) primary.getChildAt(0);
        if (current != null && label.contentEquals(current.getText())
                && java.util.Objects.equals(current.getTag(), updates.offer)) return;
        primary.removeAllViews();
        TextView action = Ui.button(activity, theme, label, true, tap == null ? null : v -> {
            if (v.isAttachedToWindow()) tap.run();
        });
        action.setTag(updates.offer);
        Ui.enable(action, tap != null);
        primary.addView(action, -1, -2);
    }

    private void install(AppUpdate update) {
        updates.verify(() -> {
            if (!activity.showing(this)) return;
            Uri uri = FileProvider.getUriForFile(activity, activity.getPackageName() + ".updates", update.file(activity));
            open(new Intent(Intent.ACTION_VIEW).setDataAndType(uri, "application/vnd.android.package-archive")
                    .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION));
        });
    }

    private void open(Intent intent) {
        try { activity.startActivity(intent); }
        catch (android.content.ActivityNotFoundException | SecurityException e) {
            activity.status("Android couldn’t open this action");
        }
    }
}
