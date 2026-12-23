package supply.notes.devkeyboard;

import android.animation.ValueAnimator;
import android.content.ClipDescription;
import android.content.Context;
import android.content.Intent;
import android.graphics.drawable.AnimatedImageDrawable;
import android.graphics.drawable.Drawable;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.text.TextUtils;
import android.view.Gravity;
import android.view.KeyCharacterMap;
import android.view.KeyEvent;
import android.view.View;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputContentInfo;
import android.widget.FrameLayout;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.TextView;

import androidx.recyclerview.widget.DiffUtil;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.RecyclerView;

import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.Callable;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.function.Consumer;

/** One visit, one app field. Search keys belong to a separate private native session. */
final class GifPanel extends LinearLayout {
    private static final int MATCH = LayoutParams.MATCH_PARENT;
    // A cell's height in dp is also its view type, so a mode reuses only the cells that fit it.
    private static final int RAIL_CELL = 58, OFFLINE_CELL = 70, ONLINE_CELL = 91;
    // Slow network reads must never queue ahead of the on-device reactions.
    private static final ThreadPoolExecutor reactions = (ThreadPoolExecutor) Executors.newFixedThreadPool(1);
    private static final ThreadPoolExecutor workers = (ThreadPoolExecutor) Executors.newFixedThreadPool(3);
    private final Handler main = new Handler(Looper.getMainLooper());
    private final KeyboardService host;
    private final Theme theme;
    private final long field;
    private final InputConnection connection;
    private final TextView search, offline, giphy, message;
    private final Strips.IconButton clear, submit, previous, next;
    private final LinearLayout footer;
    private final FrameLayout body;
    private final RecyclerView grid;
    private final GridLayoutManager layout;
    private final Cells cells = new Cells();
    // Bundled reactions only. GIPHY forbids caching, so its images live in the cells on screen.
    private final Map<GifSearch.Item, GifSearch.Image> pack = new HashMap<>();
    private LocalKeyboard input;
    private Future<?> request;
    private List<GifSearch.Item> items = List.of();
    private boolean online, typing, disposed;
    private int page, generation;
    private String query = "";
    private Picture preview;
    private LinearLayout actions;

    GifPanel(KeyboardService host, Theme theme) {
        super(host);
        this.host = host;
        this.theme = theme;
        field = host.fieldGeneration;
        connection = host.getCurrentInputConnection();
        setOrientation(VERTICAL);
        setBaselineAligned(false);
        setAccessibilityPaneTitle("GIF search");
        LinearLayout bar = Ui.row(host);
        bar.addView(icon("back", "Back", v -> back()), dp(48), MATCH);
        search = Ui.action(host, "", 14, theme.stripText, "Search GIFs", v -> edit());
        search.setGravity(Gravity.CENTER_VERTICAL);
        search.setSingleLine();
        search.setEllipsize(TextUtils.TruncateAt.START);
        search.setCompoundDrawablePadding(dp(6));
        Ui.leading(search, "search", theme.stripSecondary);
        search.setBackground(Ui.rounded(theme.chip, 0, dp(18), 0));
        bar.addView(search, new LayoutParams(0, dp(36), 1));
        clear = icon("close", "Clear GIF search", v -> {
            input.clear();
            if (!typing) browse();
        });
        bar.addView(clear, dp(44), MATCH);
        offline = tab(bar, "Offline", false);
        giphy = tab(bar, "GIPHY", true);
        submit = icon("arrow_right", "Search", v -> submit());
        submit.setFill(theme.accent);
        submit.setTint(theme.onAccent);
        bar.addView(submit, dp(48), MATCH);
        addView(bar, MATCH, dp(48));

        body = new FrameLayout(host);
        grid = Strips.fullRate(new RecyclerView(host));
        grid.setItemAnimator(null);
        layout = new GridLayoutManager(host, 3);
        grid.setLayoutManager(layout);
        grid.setAdapter(cells);
        for (int type : new int[]{RAIL_CELL, OFFLINE_CELL, ONLINE_CELL})
            grid.getRecycledViewPool().setMaxRecycledViews(type, GifSearch.PAGE);
        grid.setPadding(dp(4), 0, dp(4), dp(4));
        body.addView(grid, MATCH, MATCH);
        message = Ui.action(host, "", 15, theme.accent, "", null);
        message.setAccessibilityLiveRegion(ACCESSIBILITY_LIVE_REGION_POLITE);
        body.addView(message, MATCH, MATCH);
        addView(body, new LayoutParams(MATCH, 0, 1));
        footer = Ui.row(host);
        previous = icon("arrow_left", "Previous results", v -> find(page - 1));
        next = icon("arrow_right", "More results", v -> find(page + 1));
        footer.addView(previous, dp(48), MATCH);
        ImageView mark = new ImageView(host);
        mark.setImageResource(R.drawable.powered_by_giphy);
        mark.setContentDescription("Powered by GIPHY");
        mark.setBackground(Ui.rounded(0xff141414, 0, dp(6), 0));
        mark.setPadding(dp(8), dp(5), dp(8), dp(5));
        footer.addView(mark, dp(124), dp(24));
        footer.addView(next, dp(48), MATCH);
        footer.setGravity(Gravity.CENTER);
        addView(footer, MATCH, dp(44));
        browse();
    }

    private int dp(int n) { return Ui.dp(host, n); }
    private boolean active() { return !disposed && host.gifTarget(this, field, connection); }

    private Strips.IconButton icon(String token, String name, OnClickListener click) {
        Strips.IconButton v = new Strips.IconButton(host, token, name, click);
        v.setTint(theme.stripText);
        return v;
    }

    private TextView tab(LinearLayout bar, String name, boolean remote) {
        TextView tab = Ui.action(host, name, 13, theme.stripText, name + " GIFs", v -> {
            if (!active() || online == remote) return;
            online = remote;
            if (input != null) input.clear();
            browse();
            if (online && configured()) edit();
        });
        tab.setPadding(dp(7), 0, dp(7), 0);
        tab.setSingleLine();
        bar.addView(tab, LayoutParams.WRAP_CONTENT, MATCH);
        return tab;
    }

    private boolean configured() {
        return GifSearch.BUNDLED || SecretStore.gifs(host).status(GifSearch.API) == SecretStore.Status.SAVED;
    }

    private void header() {
        String hint = online ? "Search GIPHY" : "Find a GIF";
        search.setText(query.isEmpty() ? hint : query);
        search.setContentDescription(query.isEmpty() ? hint : hint + ", " + query);
        search.setTextColor(query.isEmpty() ? theme.stripSecondary : theme.stripText);
        clear.setVisibility(query.isEmpty() ? GONE : VISIBLE);
        for (TextView tab : new TextView[]{offline, giphy}) {
            tab.setVisibility(typing ? GONE : VISIBLE);
            boolean selected = (tab == giphy) == online;
            tab.setSelected(selected);
            tab.setTextColor(selected ? theme.accent : theme.stripSecondary);
            tab.setTypeface(Theme.inter(host, selected ? 700 : 450));
        }
        submit.setVisibility(typing ? VISIBLE : GONE);
        submit.setContentDescription(online ? "Search GIPHY online" : "Show matches");
        footer.setVisibility(online && !typing ? VISIBLE : GONE);
    }

    private void browse() {
        reset();
        if (online) {
            if (configured()) status("Tap to search GIPHY", v -> edit());
            else status("Add a GIPHY key in Settings", v -> host.openSettings("gifs"));
        } else results(GifSearch.local(query));
    }

    private void edit() {
        if (!active() || typing) return;
        if (online && !configured()) { host.openSettings("gifs"); return; }
        reset();
        typing = true;
        if (input == null) {
            input = new LocalKeyboard(host, theme, host.emojiSearchConfig(), host.liftToType(),
                    new LocalKeyboard.Listener() {
                        @Override public void changed(String text) {
                            query = text;
                            header();
                            if (!online && typing) results(GifSearch.local(text));
                        }
                        @Override public void done() { submit(); }
                    }, GifSearch.MAX_QUERY, false);
            addView(input.view(), new LayoutParams(MATCH, 0, 1));
        }
        input.resume();
        input.view().setVisibility(VISIBLE);
        if (!online) results(GifSearch.local(query));
        header();
        fit();
    }

    private void submit() {
        if (!typing || !active()) return;
        if (online && !query.trim().isEmpty()) find(0);
        else browse();
    }

    private void find(int index) {
        if (!active() || index < 0 || !online) return;
        reset();
        page = index;
        status("Searching GIPHY…", null);
        String text = query;
        request = load(() -> GifSearch.search(host, text, index * GifSearch.PAGE), this::results, error -> {
            if (error instanceof GifSearch.Failure failure)
                status(failure.getMessage(), failure.openSettings ? v -> host.openSettings("gifs") : null);
            else status("Couldn’t load GIFs. Tap to retry", v -> find(index));
        });
    }

    private void results(List<GifSearch.Item> matches) {
        if (matches.equals(items) && !matches.isEmpty()) return;
        if (matches.isEmpty()) {
            retire();
            status("No matches. Try another word", v -> edit());
            return;
        }
        message.setVisibility(GONE);
        grid.setVisibility(VISIBLE);
        List<GifSearch.Item> before = items;
        items = matches;
        if (before.isEmpty()) cells.notifyItemRangeInserted(0, items.size());
        else changes(before, items).dispatchUpdatesTo(cells);
        grid.scrollToPosition(0);
        previous.setVisibility(page > 0 ? VISIBLE : INVISIBLE);
        next.setVisibility(online && items.size() == GifSearch.PAGE ? VISIBLE : INVISIBLE);
    }

    /** Reactions that still match keep their cell, image and place in the animation. */
    static DiffUtil.DiffResult changes(List<GifSearch.Item> before, List<GifSearch.Item> after) {
        return DiffUtil.calculateDiff(new DiffUtil.Callback() {
            @Override public int getOldListSize() { return before.size(); }
            @Override public int getNewListSize() { return after.size(); }
            @Override public boolean areItemsTheSame(int from, int to) { return before.get(from).equals(after.get(to)); }
            @Override public boolean areContentsTheSame(int from, int to) { return true; }
        }, false);
    }

    /** Release every cell now, even in a grid that is too hidden to lay out, and keep the views. */
    private void retire() {
        if (items.isEmpty()) return;
        main.removeCallbacks(playReactions);
        items = List.of();
        grid.swapAdapter(null, true);
        grid.swapAdapter(cells, true);
    }

    private void status(String text, OnClickListener action) {
        grid.setVisibility(GONE);
        message.setVisibility(VISIBLE);
        message.setText(text);
        message.setContentDescription(text);
        message.setOnClickListener(action);
        message.setEnabled(action != null);
        previous.setVisibility(page > 0 ? VISIBLE : INVISIBLE);
        next.setVisibility(INVISIBLE);
    }

    /** Retire the last grid before switching sources, editing or leaving the field. */
    private void reset() {
        retire();
        cancel();
        if (typing) {
            input.pause();
            input.view().setVisibility(GONE);
            typing = false;
        }
        page = 0;
        if (disposed || online) pack.clear();
        workers.purge();
        reactions.purge();
        if (disposed) return;
        header();
        fit();
    }

    private void cancel() {
        generation++;
        if (request != null) request.cancel(true);
        request = null;
        closePreview();
    }

    private <T> Future<?> load(Callable<T> read, Consumer<T> success, Consumer<Exception> failed) {
        int visit = generation;
        return (online ? workers : reactions).submit(() -> {
            if (Thread.currentThread().isInterrupted()) return;
            try {
                T value = read.call();
                main.post(() -> { if (visit == generation && active()) success.accept(value); });
            } catch (Exception e) {
                main.post(() -> { if (visit == generation && active()) failed.accept(e); });
            }
        });
    }

    @Override protected void onSizeChanged(int w, int h, int oldw, int oldh) { fit(); }

    private void fit() {
        if (getHeight() == 0) return;
        int rail = typing && !online && getHeight() >= dp(280) ? dp(64) : 0;
        if (typing) input.view().setHeightLimit(Math.max(1, getHeight() - dp(48) - rail));
        body.setVisibility(typing && rail == 0 ? GONE : VISIBLE);
        body.setLayoutParams(new LayoutParams(MATCH, rail, typing ? 0 : 1));
        layout.setSpanCount(Math.max(2, Math.min(online ? 7 : 9, getWidth() / dp(online ? 105 : 80))));
    }

    private static void stop(ImageView view) {
        if (view.getDrawable() instanceof AnimatedImageDrawable d) d.stop();
        view.setImageDrawable(null);
    }

    private static void play(ImageView view) {
        if (view.getDrawable() instanceof AnimatedImageDrawable d && ValueAnimator.areAnimatorsEnabled()) d.start();
    }

    // The pack runs at 20 fps. Show each first frame immediately, then start
    // the batch together so the render thread wakes once per 50 ms frame.
    private final Runnable playReactions = () -> {
        if (preview == null && !online && active()) onScreen(cell -> play(cell.view));
    };

    /** Its parent fixes its size, so a new image never lays out the whole IME window. */
    private static final class Picture extends ImageView {
        private boolean swapping;

        Picture(Context context) { super(context); }

        @Override public void setImageDrawable(Drawable image) {
            swapping = true;
            super.setImageDrawable(image);
            swapping = false;
        }

        @Override public void requestLayout() { if (!swapping) super.requestLayout(); }
    }

    /** Loads, holds and plays its image only while it is on screen. */
    private final class Cell extends RecyclerView.ViewHolder {
        final Picture view;
        GifSearch.Item item;
        GifSearch.Image image;
        Future<?> loading;
        int turn;

        Cell(Picture view, boolean remote) {
            super(view);
            this.view = view;
            if (remote) {
                view.setBackground(Ui.rounded(theme.chip, 0, dp(12), 0));
                view.setClipToOutline(true);
            } else {
                int margin = dp(6);
                view.setPadding(margin, margin, margin, margin);
            }
            view.setFocusable(true);
            Ui.ripple(host, view);
            view.setOnClickListener(v -> { if (active() && preview == null) select(item, image); });
        }

        void show() {
            if (preview != null || loading != null) return;
            GifSearch.Item entry = item;
            view.setContentDescription("Preview " + entry.title());
            if (image == null) image = pack.get(entry);
            if (image != null) {
                view.setImageDrawable(image.drawable());
                play(view);
                return;
            }
            int current = turn;
            loading = load(() -> GifSearch.decode(host, entry, true), loaded -> {
                if (current != turn) return;
                image = loaded;
                view.setImageDrawable(loaded.drawable());
                if (entry.local()) {
                    pack.put(entry, loaded);
                    main.removeCallbacks(playReactions);
                    main.postDelayed(playReactions, 50);
                } else play(view);
            }, error -> {
                if (current != turn) return;
                view.setImageDrawable(new Icons.IconDrawable("gif", theme.stripSecondary));
                view.setContentDescription(entry.title() + ". Preview unavailable. Tap to load");
            });
        }

        /** Behind a preview. A new turn makes any load stale, even one already waiting to report. */
        void pause() {
            turn++;
            if (loading != null) loading.cancel(true);
            loading = null;
            stop(view);
        }

        void leave() {
            pause();
            image = null;
        }
    }

    private final class Cells extends RecyclerView.Adapter<Cell> {
        @Override public int getItemCount() { return items.size(); }
        @Override public int getItemViewType(int index) {
            return typing ? RAIL_CELL : online ? ONLINE_CELL : OFFLINE_CELL;
        }
        @Override public Cell onCreateViewHolder(android.view.ViewGroup parent, int type) {
            Picture image = new Picture(host);
            var lp = new RecyclerView.LayoutParams(MATCH, dp(type));
            lp.setMargins(dp(3), dp(3), dp(3), dp(3));
            image.setLayoutParams(lp);
            return new Cell(image, type == ONLINE_CELL);
        }
        @Override public void onBindViewHolder(Cell cell, int index) { cell.item = items.get(index); }
        @Override public void onViewAttachedToWindow(Cell cell) { cell.show(); }
        @Override public void onViewDetachedFromWindow(Cell cell) { cell.leave(); }
    }

    private void onScreen(Consumer<Cell> each) {
        for (int i = 0; i < grid.getChildCount(); ++i)
            each.accept((Cell) grid.getChildViewHolder(grid.getChildAt(i)));
    }

    private void select(GifSearch.Item item, GifSearch.Image thumbnail) {
        if (typing) browse();
        preview = new Picture(host);
        preview.setContentDescription(item.title());
        preview.setBackgroundColor(theme.background);
        preview.setOnClickListener(v -> closePreview());
        // Hidden cells keep their places and images. The choice never waits for their loads.
        grid.setVisibility(GONE);
        onScreen(Cell::pause);
        int size = item.local() ? Math.max(1, Math.min(dp(150), getHeight() - dp(96))) : MATCH;
        body.addView(preview, new FrameLayout.LayoutParams(size, size, Gravity.CENTER));
        actions = Ui.row(host);
        actions.setGravity(Gravity.CENTER);
        addView(actions, MATCH, dp(48));
        previous.setVisibility(GONE);
        next.setVisibility(GONE);
        TextView send = Ui.action(host, "Loading…", 15, theme.onAccent, "Loading GIF", null);
        send.setEnabled(false);
        send.setBackground(Ui.rounded(theme.accent, 0, dp(18), 0));
        actions.addView(send, LayoutParams.WRAP_CONTENT, dp(38));
        if (!item.local()) {
            actions.addView(Ui.action(host, "Insert link", 14, theme.accent, "Insert GIPHY link", v -> {
                if (!active()) return;
                if (host.insertGifLink(item.link())) finish();
                else host.notice("This field didn’t accept the link");
            }));
        }
        ImageView selected = preview;
        Consumer<GifSearch.Image> ready = image -> {
            if (selected != preview) return;
            present(image.drawable());
            boolean direct = accepts(host.currentEditor.contentMimeTypes);
            action(send, direct ? "Insert GIF" : "Share GIF…", v -> send(item, image.length(), direct, send));
        };
        // A bundled reaction is small enough that its thumbnail is the whole file.
        if (thumbnail != null && item.local()) { ready.accept(thumbnail); return; }
        if (thumbnail != null) present(thumbnail.drawable());
        request = load(() -> GifSearch.decode(host, item, false), ready, error -> {
            if (selected == preview) action(send, "Retry GIF", v -> { closePreview(); select(item, thumbnail); });
        });
    }

    /** Opens on the thumbnail when there is one. The full image then takes its place. */
    private void present(Drawable image) {
        boolean opening = preview.getDrawable() == null;
        stop(preview);
        preview.setImageDrawable(image);
        play(preview);
        if (!opening || !ValueAnimator.areAnimatorsEnabled()) return;
        preview.setScaleX(.88f);
        preview.setScaleY(.88f);
        preview.animate().scaleX(1).scaleY(1).setDuration(150).start();
    }

    private static void action(TextView button, String text, OnClickListener listener) {
        button.setText(text);
        button.setContentDescription(text);
        button.setEnabled(true);
        button.setOnClickListener(listener);
    }

    static boolean accepts(String[] types) {
        if (types != null) for (String type : types) {
            if (GifProvider.MIME.equalsIgnoreCase(type) || "image/*".equalsIgnoreCase(type) || "*/*".equals(type))
                return true;
        }
        return false;
    }

    private void send(GifSearch.Item item, int length, boolean direct, TextView button) {
        if (!active()) return;
        Uri uri = GifProvider.offer(host, item, length);
        try {
            if (direct) {
                var clip = new ClipDescription("GIF", new String[]{GifProvider.MIME});
                var content = new InputContentInfo(uri, clip, null);
                if (!connection.commitContent(content, InputConnection.INPUT_CONTENT_GRANT_READ_URI_PERMISSION, null)) {
                    action(button, "Share GIF…", v -> send(item, length, false, button));
                    return;
                }
            } else {
                Intent share = new Intent(Intent.ACTION_SEND).setType(GifProvider.MIME)
                        .putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION);
                share.setClipData(android.content.ClipData.newRawUri("GIF", uri));
                host.startActivity(Intent.createChooser(share, null).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK));
            }
        } catch (RuntimeException e) {
            action(button, "Share GIF…", v -> send(item, length, false, button));
            host.notice("Couldn’t insert this GIF");
            return;
        }
        finish();
    }

    private void finish() {
        if (active()) host.toolbar("close-panel");
    }

    private void closePreview() {
        if (preview == null) return;
        if (request != null) request.cancel(true);
        stop(preview);
        body.removeView(preview);
        preview = null;
        removeView(actions);
        actions = null;
        previous.setVisibility(page > 0 ? VISIBLE : INVISIBLE);
        next.setVisibility(items.size() == GifSearch.PAGE ? VISIBLE : INVISIBLE);
        grid.setVisibility(VISIBLE);
        onScreen(Cell::show);
    }

    boolean back() {
        if (preview != null) closePreview();
        else if (typing) browse();
        else finish();
        return true;
    }

    boolean key(KeyEvent event) {
        if (!active()) return true;
        int code = event.getKeyCode();
        if (code == KeyEvent.KEYCODE_ESCAPE) return back();
        if (preview != null) return true;
        if (code == KeyEvent.KEYCODE_ENTER) { submit(); return true; }
        int cp = event.getUnicodeChar();
        boolean printable = cp > 0 && (cp & KeyCharacterMap.COMBINING_ACCENT) == 0 && !Character.isISOControl(cp);
        if (!typing && (printable || code == KeyEvent.KEYCODE_DEL)) edit();
        if (typing && code == KeyEvent.KEYCODE_DEL) input.backspace();
        else if (typing && printable) input.type(new String(Character.toChars(cp)));
        return true;
    }

    void dispose() {
        disposed = true;
        reset();
        if (input != null) input.dispose();
        input = null;
        query = "";
        search.setText("");
        search.setContentDescription(null);
        main.removeCallbacksAndMessages(null);
    }
}
