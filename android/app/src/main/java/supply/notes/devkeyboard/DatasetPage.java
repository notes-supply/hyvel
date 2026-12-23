package supply.notes.devkeyboard;

import android.app.AlertDialog;
import android.content.Intent;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.time.LocalDate;
import java.util.Locale;

/**
 * The typing log's section of the settings page: opt in (with what it
 * records), stop, status, export (with a content warning) and clear.
 * Recording itself belongs to {@link DatasetRecorder} and the core.
 */
final class DatasetPage {
    static final String NEVER = "Hyvel skips password, private (incognito) and other sensitive fields, terminals, "
            + "numbers, web addresses and email. It excludes clipboard contents, dictation and text already in "
            + "the app. The log stays on this phone and is excluded from backups and diagnostics.";

    private DatasetPage() {}

    static void build(SettingsActivity a, Theme t, LinearLayout card) {
        DatasetRecorder rec = DatasetRecorder.get(a);
        Ui.switchRow(a, t, card, "Record a typing log",
                rec.enabled() ? "On. The recording mark dims when paused. Turn off to stop and keep the log."
                        : "Off. A log can reproduce what you type. It stays on this phone until you export it.",
                rec.enabled(), checked -> {
            if (!checked) { rec.setEnabled(false); a.rebuild(); return; }
            new AlertDialog.Builder(a).setTitle("Record what you type?")
                    .setMessage("Records how you type in ordinary text fields: every touch (position, timing, "
                            + "pressure and contact size where the screen reports them), the exact key layout it hit, "
                            + "the key or action chosen, suggestions shown and picked, corrections, and the words you "
                            + "type. It is meant for training a model or designing a layout for you later."
                            + "\n\nThe recording can reproduce what you wrote. " + NEVER)
                    .setPositiveButton("Start recording", (d, w) -> { rec.setEnabled(true); a.rebuild(); })
                    .setNegativeButton(android.R.string.cancel, (d, w) -> a.rebuild())
                    .setOnCancelListener(d -> a.rebuild()).show();
        });
        TextView status = Ui.body(a, t, "Stored: …");
        card.addView(status);
        rec.stats(s -> status.setText(s == null ? "Stored: unknown (storage busy or unreadable)." : describe(s)));
        card.addView(exportRow(a, t, rec, "Export typing log", "JSON Lines with a guide, typing history and touch data",
                "Export the typing log?", "The file contains everything you typed while recording, readable word by "
                        + "word, with timing and touch positions. Anyone who gets the file can read it. Choose "
                        + "where to save it; a cloud folder uploads it.",
                "application/x-ndjson", "hyvel-typing-dataset-", ".jsonl",
                SettingsActivity.REQ_DATASET_EXPORT));
        card.addView(exportRow(a, t, rec, "Export for hex", "ZIP with daily logs, a scorecard and your personal words",
                "Export for hex?", "The typing logs contain everything you typed while recording, readable word by "
                        + "word, with timing and touch positions, and the words file your personal words. "
                        + "Anyone who gets the file can read it. Choose where to save it; a cloud folder "
                        + "uploads it.",
                "application/zip", "hyvel-for-hex-", ".zip",
                SettingsActivity.REQ_DATASET_HEX_EXPORT));
        card.addView(Ui.linkRow(a, t, "trash", "Clear recorded data", v ->
                new AlertDialog.Builder(a).setTitle("Delete the typing log?")
                        .setMessage("Everything recorded so far is deleted from this phone. Exported copies are not affected.")
                        .setPositiveButton("Delete", (d, w) -> rec.clear(ok -> {
                            a.status(ok ? "Recorded data deleted."
                                    : "Not all recorded data could be deleted. Try again; what remains is shown above.");
                            a.rebuild();
                        }))
                        .setNegativeButton(android.R.string.cancel, null).show()));
    }

    /** An export: a warning, then the document picker for `file`, the date and `ext` (never while an
     *  export runs: it would create an empty file). */
    private static android.view.View exportRow(SettingsActivity a, Theme t, DatasetRecorder rec, String title,
            String subtitle, String ask, String warning, String type, String file, String ext, int request) {
        return Ui.navRow(a, t, "document", title, subtitle, null, v ->
                new AlertDialog.Builder(a).setTitle(ask).setMessage(warning)
                        .setPositiveButton("Choose file", (d, w) -> {
                            if (rec.exporting()) {
                                a.status("An export is still running; try again when it reports it is done.");
                                return;
                            }
                            Intent i = new Intent(Intent.ACTION_CREATE_DOCUMENT).addCategory(Intent.CATEGORY_OPENABLE)
                                    .setType(type).putExtra(Intent.EXTRA_TITLE, file + LocalDate.now() + ext);
                            try { a.startActivityForResult(i, request); }
                            catch (android.content.ActivityNotFoundException | SecurityException e) {
                                a.status("Document picker unavailable.");
                            }
                        })
                        .setNegativeButton(android.R.string.cancel, null).show());
    }

    static String describe(DatasetStore.Stats s) {
        String out = String.format(Locale.ROOT, "Stored: %.1f MB in %d %s", s.bytes() / 1048576.0, s.segments(),
                s.segments() == 1 ? "segment" : "segments");
        if (s.lostBatches() > 0) out += "\nNot stored: " + s.lostBatches() + " batches, " + s.lostLines() + " records";
        if (s.writeErrors() > 0) out += "\nStorage errors: " + s.writeErrors() + " (their records are counted as not stored)";
        if (s.full()) {
            out += "\nThe log's " + (DatasetStore.MAX_TOTAL_BYTES >> 20) + " MB limit is reached: export and clear to "
                    + "continue recording.";
        } else if (s.phoneLow()) {
            out += "\nRecording paused: the phone has less than " + (DatasetStore.MIN_FREE_BYTES >> 30) + " GB free. "
                    + "Free some space (or export and clear) and it continues.";
        }
        return out;
    }
}
