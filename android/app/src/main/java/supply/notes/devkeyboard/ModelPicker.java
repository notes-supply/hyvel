package supply.notes.devkeyboard;

import android.app.AlertDialog;
import android.content.Context;
import android.content.Intent;
import android.net.Uri;
import android.text.format.Formatter;
import android.view.View;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.TextView;

import java.io.File;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

final class ModelPicker {
    private static final int IMPORT = 9, FROM_FILE = 10;
    private final SettingsActivity activity;
    private final Theme theme;
    private final UserSettings settings;
    private final File dir;

    ModelPicker(SettingsActivity activity, Theme theme, UserSettings settings) {
        this.activity = activity;
        this.theme = theme;
        this.settings = settings;
        dir = activity.getNoBackupFilesDir();
    }

    private LinearLayout group(LinearLayout page, String title) {
        page.addView(Ui.section(activity, theme, title));
        LinearLayout card = Ui.card(activity, theme);
        page.addView(card);
        return card;
    }

    void show(LinearLayout page, String engine) {
        var job = SpeechModel.Download.latest;
        boolean busy = job != null && !job.complete;
        LinearLayout here = group(page, "On this phone");
        List<SpeechModel> available = new ArrayList<>();
        for (SpeechModel m : SpeechModel.LOCAL) {
            if (m.ready(dir)) installed(here, m, engine, m.label());
            else if (m.available() || m.id().equals(engine)) available.add(m);
        }
        var imports = SpeechModel.imported(dir);
        var counts = new HashMap<String, Integer>();
        for (SpeechModel m : imports) counts.merge(summary(m), 1, Integer::sum);
        for (SpeechModel m : imports) {
            String title = counts.get(summary(m)) == 1 ? m.label() : m.label() + " · " + fileId(m);
            installed(here, m, engine, title);
        }
        if (busy && job.model == null) progress(here, job);
        else {
            String hint = "Whisper Tiny, Base or Small\nGGML .bin · up to 512 MiB";
            if (job != null && job.model == null && job.error != null) hint = job.error;
            here.addView(Ui.navRow(activity, theme, "plus", "Import a model", hint, null, v -> pick(IMPORT)));
        }

        if (!available.isEmpty()) {
            LinearLayout sources = group(page, "Download from Hugging Face");
            for (SpeechModel m : available) {
                if (busy && job.model == m) { progress(sources, job); continue; }
                String hint = m.available() ? m.megabytes() + " · " + m.description() : "Requires ARM64";
                if (job != null && job.model == m && job.error != null) hint = job.error;
                sources.addView(Ui.navRow(activity, theme, "arrow_down", m.label(), hint, null, v -> get(m)));
            }
        }
        boolean cloud = engine.equals("cloud");
        group(page, "Online").addView(Ui.navRow(activity, theme, cloud ? "check" : "globe", "Cloud provider",
                cloud ? "Selected · requires your API key" : "Sends recordings to your provider", null,
                v -> { if (!cloud) activity.chooseEngine("cloud"); else activity.status("Cloud provider is selected"); }));
    }

    private static String summary(SpeechModel m) {
        return m.label() + " " + m.description() + " " + m.megabytes();
    }

    private static String fileId(SpeechModel m) { return m.digest().substring(0, 8); }

    private void installed(LinearLayout card, SpeechModel m, String engine, String title) {
        boolean selected = m.id().equals(engine);
        String note = m.available() ? (selected ? "Selected · " : "") + m.description() + " · " + m.megabytes()
                : "Requires ARM64";
        String icon = selected ? "check" : m.custom() == null ? "mic" : "document";
        card.addView(Ui.navRow(activity, theme, icon, title, note, null, v -> options(m)));
    }

    private void options(SpeechModel m) {
        settings.reloadIfChanged();
        boolean enabled = settings.bool("voice.enabled");
        boolean active = enabled && m.id().equals(settings.get("voice.engine"));
        String info = m.description() + " · " + m.megabytes();
        if (m.custom() != null) info += "\nImported file · ID " + fileId(m);
        AlertDialog.Builder menu = new AlertDialog.Builder(activity).setTitle(m.label())
                .setNegativeButton("Close", null);
        if (active) info += "\n\nSwitch models before removing this one.";
        else {
            if (m.available()) menu.setPositiveButton(enabled ? "Use model" : "Turn on",
                    (d, w) -> activity.chooseEngine(m.id()));
            menu.setNeutralButton("Remove", (d, w) -> {
                settings.reloadIfChanged();
                if (settings.bool("voice.enabled") && m.id().equals(settings.get("voice.engine"))) {
                    activity.status("Switch models before removing this one");
                } else if (m.file(dir).delete()) activity.rebuild();
                else activity.status("Could not remove model");
            });
        }
        menu.setMessage(info).show();
    }

    private void progress(LinearLayout card, SpeechModel.Download job) {
        LinearLayout row = Ui.row(activity);
        LinearLayout box = Ui.padded(activity, 16, 12);
        TextView label = Ui.text(activity, theme, "", 15, false);
        box.addView(label);
        ProgressBar bar = new ProgressBar(activity, null, android.R.attr.progressBarStyleHorizontal);
        box.addView(bar);
        row.addView(box, new LinearLayout.LayoutParams(0, -2, 1));
        String title = job.model == null ? "import" : job.model.label() + " download";
        row.addView(Ui.action(activity, "Cancel", 15, theme.control, "Cancel " + title, v -> job.cancel()));
        card.addView(row);
        row.post(new Runnable() {
            @Override public void run() {
                if (!row.isAttachedToWindow()) return;
                if (job.complete) {
                    activity.rebuild();
                    if (job.installed != null) activity.status(job.installed.label() + " is ready");
                    return;
                }
                bar.setIndeterminate(job.model == null || job.checking);
                if (job.checking) label.setText("Checking model…");
                else if (job.model == null) label.setText("Importing · " + Formatter.formatShortFileSize(activity, job.copied));
                else {
                    label.setText(job.model.label() + " · " + job.percent + "%");
                    bar.setProgress(job.percent);
                }
                row.postDelayed(this, 250);
            }
        });
    }

    void get(SpeechModel model) {
        if (busy()) return;
        if (!model.available()) { activity.status("Choose a model available on this phone"); return; }
        if (model.custom() != null) { pick(IMPORT); return; }
        String tip = model == SpeechModel.TINY ? " You can also import an older Hyvel APK that includes Tiny." : "";
        new AlertDialog.Builder(activity).setTitle("Get " + model.label() + "?")
                .setMessage(model.megabytes() + " from Hugging Face. " + model.description()
                        + ". The file is verified before use." + tip)
                .setPositiveButton("Download", (d, w) -> install(model, null))
                .setNeutralButton("From file", (d, w) -> pick(FROM_FILE + SpeechModel.LOCAL.indexOf(model)))
                .setNegativeButton("Cancel", null).show();
    }

    private boolean busy() {
        var job = SpeechModel.Download.latest;
        if (job == null || job.complete) return false;
        activity.status("A model is already being installed");
        return true;
    }

    private void pick(int code) {
        if (busy()) return;
        Intent picker = new Intent(Intent.ACTION_OPEN_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                .setType("*/*").putExtra(Intent.EXTRA_LOCAL_ONLY, true);
        try { activity.startActivityForResult(picker, code); }
        catch (android.content.ActivityNotFoundException e) { activity.status("No file picker available"); }
    }

    boolean result(int code, Uri uri) {
        int index = code - FROM_FILE;
        if (code != IMPORT && (index < 0 || index >= SpeechModel.LOCAL.size())) return false;
        if (!"content".equals(uri.getScheme())) { activity.status("Choose a model in Files"); return true; }
        Context app = activity.getApplicationContext();
        SpeechModel.Source file = SpeechModel.document(app.getContentResolver(), uri);
        if (code == IMPORT) {
            if (!SpeechModel.Download.fromFile(dir, file, (job, part, digest) ->
                    SpeechModel.inspect(app, job, part, digest))) activity.status("A model is already being installed");
            activity.rebuild();
        } else install(SpeechModel.LOCAL.get(index), file);
        return true;
    }

    private void install(SpeechModel model, SpeechModel.Source file) {
        if (!SpeechModel.Download.start(model, dir, file)) activity.status("A model is already being installed");
        activity.rebuild();
    }
}
