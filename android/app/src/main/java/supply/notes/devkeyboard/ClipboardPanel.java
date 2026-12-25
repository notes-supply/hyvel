package supply.notes.devkeyboard;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.text.LineBreaker;
import android.os.SystemClock;
import android.text.TextUtils;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.LinearLayout;
import android.widget.PopupMenu;
import android.widget.Space;
import android.widget.TextView;

import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import org.json.JSONArray;
import org.json.JSONObject;

/** Recent is one timeline. Pinned and Voice keep their own shortcuts. */
final class ClipboardPanel extends LinearLayout {
    private static final int MATCH = LayoutParams.MATCH_PARENT, WRAP = LayoutParams.WRAP_CONTENT;
    private static final int RECENT = 0, PINNED = 1, VOICE = 2;
    private final Context ctx;
    private final KeyboardService host;
    private final Theme theme;
    private final TextView[] tabs;
    private final TextView message;
    private final Strips.IconButton more, paste;
    private final int accent;
    private RecyclerView grid;
    private PopupMenu menu;
    private JSONArray recent, pinned, voice, rows;
    private int page = RECENT;
    private boolean history, closed;
    private String blocked, retention;
    private long started;

    ClipboardPanel(Context ctx, KeyboardService host, Theme theme) {
        super(ctx);
        this.ctx = ctx;
        this.host = host;
        this.theme = theme;
        setOrientation(VERTICAL);
        setBackgroundColor(theme.background);
        setAccessibilityPaneTitle("Clipboard");
        LinearLayout bar = Ui.row(ctx);
        accent = Theme.contrast(theme.accent, theme.background) >= 4.5 ? theme.accent : theme.stripText;
        bar.addView(icon("back", "Back to keyboard", theme.stripText, v -> host.toolbar("close-panel")));
        tabs = new TextView[] {tab("Recent"), tab("Pinned"), tab("Voice")};
        for (int i = 0; i < tabs.length; i++) {
            int tab = i;
            String name = i == RECENT ? "Recent copies and dictations" : i == VOICE ? "Recent dictations" : "Pinned clips";
            bar.addView(Ui.tap(tabs[i], name, v -> {
                if (page != tab) select(tab);
            }), new LayoutParams(WRAP, dp(48)));
        }
        bar.addView(new Space(ctx), new LayoutParams(0, 0, 1));
        more = icon("more", "Clipboard options", theme.stripSecondary, this::options);
        bar.addView(more);
        paste = icon("paste", "Paste the current clipboard", accent, v -> {
            host.toolbar("paste");
            if (!closed) host.toolbar("close-panel");
        });
        paste.setOnLongClickListener(v -> !closed && host.pasteShareLink());
        bar.addView(paste);
        addView(bar);
        message = Ui.label(ctx, "", 15, theme.stripText);
        message.setGravity(Gravity.CENTER);
        message.setPadding(dp(20), 0, dp(20), 0);
        addView(message, new LayoutParams(MATCH, 0, 1));
    }

    /** Header labels share the fixed scale of the strip. Previews follow the phone. */
    private TextView tab(String name) {
        TextView t = new TextView(ctx) {
            @Override protected void onDraw(Canvas canvas) {
                super.onDraw(canvas);
                if (!isSelected()) return;
                float x = getWidth() / 2f, y = getHeight() - dp(7);
                canvas.drawRoundRect(x - dp(12), y, x + dp(12), y + dp(2), dp(1), dp(1), getPaint());
            }
        };
        t.setText(name);
        t.setTextSize(TypedValue.COMPLEX_UNIT_DIP, 13);
        t.setTypeface(Theme.inter(ctx, 500));
        t.setSingleLine();
        t.setGravity(Gravity.CENTER);
        return t;
    }

    private Strips.IconButton icon(String token, String name, int tint, OnClickListener action) {
        Strips.IconButton button = new Strips.IconButton(ctx, token, name, v -> {
            if (!closed) action.onClick(v);
        });
        button.setTint(tint);
        button.setLayoutParams(new LayoutParams(dp(48), dp(48)));
        return button;
    }

    void opened(long start, boolean dictations) {
        started = start;
        if (blocked.isEmpty()) {
            if (dictations) select(VOICE);
            else if (recent.length() == 0 && pinned.length() > 0) select(PINNED);
        }
    }

    @Override protected void dispatchDraw(Canvas canvas) {
        super.dispatchDraw(canvas);
        if (started != 0) {
            Perf.clipboard.add((SystemClock.elapsedRealtimeNanos() - started) / 1000);
            started = 0;
        }
    }

    /** Voice is a filter over the same entries. Keep the active tab across edits. */
    void render(JSONObject view) {
        if (view == null) view = new JSONObject();
        recent = view.optJSONArray("recent");
        pinned = view.optJSONArray("pinned");
        if (recent == null) recent = new JSONArray();
        if (pinned == null) pinned = new JSONArray();
        voice = new JSONArray();
        for (int i = 0; i < recent.length(); i++) {
            JSONObject item = recent.optJSONObject(i);
            if (item.optBoolean("dictation")) voice.put(item);
        }
        blocked = view.optString("blocked");
        history = view.optBoolean("history");
        retention = view.optString("retention");
        Ui.enable(paste, !blocked.equals("field") && !blocked.equals("locked"));
        more.setVisibility(blocked.isEmpty() ? VISIBLE : GONE);
        select(page);
    }

    private void select(int tab) {
        if (closed) return;
        if (menu != null) menu.dismiss();
        boolean changed = page != tab;
        page = tab;
        rows = tab == VOICE ? voice : tab == PINNED ? pinned : recent;
        tabs[PINNED].setVisibility(history && blocked.isEmpty() ? VISIBLE : GONE);
        boolean mixed = voice.length() > 0 && voice.length() < recent.length();
        tabs[VOICE].setVisibility((page == VOICE || mixed) && blocked.isEmpty() ? VISIBLE : GONE);
        for (int i = 0; i < tabs.length; i++) {
            TextView t = tabs[i];
            t.setSelected(i == page);
            t.setTextColor(i == page ? accent : theme.stripSecondary);
        }
        boolean empty = !blocked.isEmpty() || rows.length() == 0;
        message.setVisibility(empty ? VISIBLE : GONE);
        if (empty) {
            if (grid != null) {
                grid.setAdapter(null);
                removeView(grid);
                grid = null;
            }
            message.setText(emptyMessage());
        } else if (grid == null) {
            // History is opt-in. The empty panel needs no grid or adapter.
            grid = Strips.fullRate(new RecyclerView(ctx));
            grid.setLayoutManager(new GridLayoutManager(ctx, 1));
            grid.setItemAnimator(null);
            grid.setHasFixedSize(true);
            grid.setPadding(dp(4), 0, dp(4), dp(8));
            grid.setAdapter(new Cells());
            addView(grid, new LayoutParams(MATCH, 0, 1));
            return;
        }
        if (grid != null) {
            grid.setVisibility(empty ? GONE : VISIBLE);
            grid.getAdapter().notifyDataSetChanged();
            if (changed) grid.scrollToPosition(0);
        }
    }

    private String emptyMessage() {
        if (blocked.equals("locked")) return "Unlock to use the clipboard.";
        if (blocked.equals("private")) return "Clips are hidden in private mode and private fields.";
        if (blocked.equals("password")) return "Clips are hidden in password fields. Use Paste for the current copy.";
        if (!blocked.isEmpty()) return "Tap a text field to paste.";
        if (page == VOICE) return "Your recent dictations will appear here.";
        if (page == PINNED) return "Hold a recent clip and choose Pin to keep it here.";
        if (history) return switch (retention) {
            case "ten_minutes" -> "Copies stay here for up to 10 minutes.";
            case "day" -> "Copies stay here for up to a day.";
            case "week" -> "Copies stay here for up to a week.";
            case "forever" -> "Your last 20 copies stay here until you clear them.";
            default -> "Copies stay here for up to an hour.";
        };
        return host.privateContext() ? "Clipboard history is off." : "History is off. Hold Paste to insert a sharing.sh link.";
    }

    @Override protected void onMeasure(int widthSpec, int heightSpec) {
        // Keep the tabs together on a foldable. Only narrow windows need the full row.
        int count = 0;
        for (TextView tab : tabs) if (tab.getVisibility() == VISIBLE) count++;
        int room = MeasureSpec.getSize(widthSpec) - dp(48) * (more.getVisibility() == VISIBLE ? 3 : 2);
        for (TextView tab : tabs) tab.getLayoutParams().width = Math.min(dp(72), Math.max(0, room / count));
        if (grid != null) {
            float scale = getResources().getConfiguration().fontScale;
            int span = MeasureSpec.getSize(widthSpec) / Ui.dp(ctx, 300 * Math.max(1, scale));
            ((GridLayoutManager) grid.getLayoutManager()).setSpanCount(Math.max(1, Math.min(3, span)));
        }
        super.onMeasure(widthSpec, heightSpec);
    }

    /** Bind data to existing rows. Never recreate the view tree on scroll or edit. */
    private final class Cells extends RecyclerView.Adapter<Cell> {
        Cells() { setHasStableIds(true); }
        @Override public int getItemCount() { return rows.length(); }
        @Override public long getItemId(int at) { return rows.optJSONObject(at).optLong("id"); }
        @Override public int getItemViewType(int at) {
            return rows.optJSONObject(at).optBoolean("dictation") ? VOICE : page;
        }
        @Override public Cell onCreateViewHolder(ViewGroup parent, int type) { return new Cell(Ui.row(ctx), type); }
        @Override public void onBindViewHolder(Cell cell, int at) { cell.bind(rows.optJSONObject(at)); }
    }

    private final class Cell extends RecyclerView.ViewHolder {
        private final TextView text = Ui.label(ctx, "", 15, theme.keyText);
        private final TextView age;
        private final LinearLayout body = Ui.column(ctx);
        private Strips.IconButton version;

        Cell(LinearLayout row, int type) {
            super(row);
            RecyclerView.LayoutParams size = new RecyclerView.LayoutParams(MATCH, WRAP);
            size.setMargins(dp(3), dp(3), dp(3), dp(3));
            row.setLayoutParams(size);
            row.setBackground(Ui.rounded(theme.key, 0, dp(theme.radius), 0));
            body.setPadding(dp(12), dp(8), 0, dp(8));
            body.setMinimumHeight(dp(52));
            body.setGravity(Gravity.CENTER_VERTICAL);
            text.setMaxLines(3);
            text.setEllipsize(TextUtils.TruncateAt.END);
            text.setBreakStrategy(LineBreaker.BREAK_STRATEGY_SIMPLE);
            body.addView(text);
            age = type == PINNED ? null : Ui.label(ctx, "", 12, theme.hint);
            if (age != null) body.addView(age);
            Ui.tap(body, "", v -> {
                if (!valid()) return;
                if (type == VOICE) host.voiceRecent(getItemId(), "insert");
                else host.clipboardPaste(getItemId(), "original");
            });
            row.addView(body, new LayoutParams(0, WRAP, 1));
            if (type == VOICE) {
                version = icon("undo", "", theme.hint, v -> dictation("version"));
                row.addView(version);
                row.addView(icon("copy", "Copy dictation", theme.hint, v -> dictation("copy")));
                row.addView(icon("close", "Dismiss dictation", theme.hint, v -> dictation("dismiss")));
            } else {
                body.setOnLongClickListener(v -> { edit(v); return true; });
                row.addView(icon("more", "Clip options", theme.hint, this::edit));
            }
        }

        private boolean valid() {
            return !closed && itemView.isAttachedToWindow() && getBindingAdapterPosition() != RecyclerView.NO_POSITION;
        }

        private void dictation(String action) { if (valid()) host.voiceRecent(getItemId(), action); }

        void bind(JSONObject item) {
            itemView.cancelPendingInputEvents();
            String preview = item.optString("preview");
            text.setText(preview);
            if (version != null) {
                boolean cleaned = item.optString("version").equals("cleaned");
                version.setVisibility(item.has("version") ? VISIBLE : GONE);
                version.setIcon(cleaned ? "undo" : "redo");
                version.setContentDescription(cleaned ? "Use the original words" : "Use the cleaned-up text");
            }
            boolean spoken = item.optBoolean("dictation");
            long ms = item.optLong("age_ms", -1);
            long minutes = ms / 60_000;
            String when = ms < 0 ? "" : minutes == 0 ? "Just now" : minutes < 60
                    ? minutes + " min ago" : minutes / 60 + " hr ago";
            if (age != null) age.setText(spoken ? (ms < 0 ? "Voice" : "Voice · " + when) : when);
            body.setContentDescription((spoken ? "Insert dictation " : "Paste ")
                    + preview.replace('\n', ' ') + (preview.endsWith("…") ? " shortened" : "")
                    + (when.isEmpty() ? "" : ". " + when));
        }

        private void edit(View anchor) {
            if (!valid()) return;
            long id = getItemId();
            boolean pinned = page == PINNED;
            PopupMenu popup = popup(anchor);
            JSONObject item = rows.optJSONObject(getBindingAdapterPosition());
            String link = item.optString("link");
            if (!host.privateContext()) {
                if (!link.isEmpty()) option(popup, link.equals("sharing.sh") ? "Paste via sharing.sh" : "Paste clean link",
                        () -> host.clipboardPaste(id, "saved_link"));
                if (item.optBoolean("editable")) option(popup, "Preview options…",
                        () -> host.clipboardPaste(id, "preview_saved"));
            }
            if (!item.optBoolean("sensitive")) {
                option(popup, pinned ? "Unpin" : "Pin", () -> host.editClip(id, pinned ? "unpin" : "pin"));
            }
            option(popup, "Delete", () -> host.editClip(id, "delete"));
            popup.show();
        }
    }

    private void options(View anchor) {
        PopupMenu popup = popup(anchor);
        if (!host.privateContext()) {
            option(popup, "Paste via sharing.sh", host::pasteShareLink);
            option(popup, "Preview options…", () -> host.shareClipboard(true));
        }
        option(popup, "Clipboard settings", () -> host.openSettings("clipboard-settings"));
        if (recent.length() > voice.length()) {
            option(popup, "Clear recent copies", () -> host.editClip(0, "clear"));
        }
        popup.show();
    }

    private PopupMenu popup(View anchor) {
        if (menu != null) menu.dismiss();
        menu = new PopupMenu(new android.view.ContextThemeWrapper(ctx, theme.dark
                ? android.R.style.Theme_DeviceDefault : android.R.style.Theme_DeviceDefault_Light), anchor);
        menu.setOnDismissListener(m -> { if (menu == m) menu = null; });
        return menu;
    }

    private void option(PopupMenu popup, String name, Runnable run) {
        popup.getMenu().add(name).setOnMenuItemClickListener(item -> {
            if (!closed && menu == popup) run.run();
            return true;
        });
    }

    void dispose() {
        closed = true;
        if (menu != null) menu.dismiss();
    }

    private int dp(int v) { return Ui.dp(ctx, v); }
}
