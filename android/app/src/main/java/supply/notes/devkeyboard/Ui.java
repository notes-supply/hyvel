package supply.notes.devkeyboard;

import android.content.Context;
import android.content.res.ColorStateList;
import android.graphics.Typeface;
import android.graphics.drawable.GradientDrawable;
import android.graphics.drawable.InsetDrawable;
import android.text.InputType;
import android.util.TypedValue;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.EditText;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.Switch;
import android.widget.TextView;

import java.util.function.Consumer;

/**
 * Shared widgets of the settings app, styled from {@link Theme}: headers,
 * grouped cards of rows, switches, fields and buttons.
 * Native widgets keep their accessibility; labels are the spoken names.
 */
final class Ui {
    private Ui() {}

    static View androidDictionary(Context c, Theme t, Consumer<String> status) {
        return navRow(c, t, "book", "Manage Android dictionary",
                "Add or remove words and shortcuts in Android Settings", null, v -> {
                    try {
                        c.startActivity(new android.content.Intent(android.provider.Settings.ACTION_USER_DICTIONARY_SETTINGS));
                    } catch (android.content.ActivityNotFoundException | SecurityException e) {
                        status.accept("This phone doesn't provide a personal dictionary screen");
                    }
                });
    }

    static int dp(Context c, float v) {
        return Math.round(v * c.getResources().getDisplayMetrics().density);
    }

    static LinearLayout column(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setOrientation(LinearLayout.VERTICAL);
        return l;
    }

    static LinearLayout group(Context c, int top, int bottom) {
        LinearLayout l = column(c);
        l.setPadding(0, dp(c, top), 0, dp(c, bottom));
        return l;
    }

    /** Page gutters are outside the cards. */
    static LinearLayout padded(Context c, int top, int bottom) {
        LinearLayout l = column(c);
        l.setPadding(dp(c, 16), dp(c, top), dp(c, 16), dp(c, bottom));
        return l;
    }

    /** Horizontal (LinearLayout's default), centred vertically. */
    static LinearLayout row(Context c) {
        LinearLayout l = new LinearLayout(c);
        l.setGravity(Gravity.CENTER_VERTICAL);
        return l;
    }

    static TextView text(Context c, Theme t, String s, float sp, boolean secondary) {
        return label(c, s, sp, secondary ? t.textSecondary : t.text);
    }

    static TextView heading(Context c, Theme t, String s) {
        TextView v = text(c, t, s, 20, false);
        v.setTypeface(Theme.inter(c, 600));
        v.setPadding(0, dp(c, 16), 0, dp(c, 8));
        v.setAccessibilityHeading(true);
        return v;
    }

    /** Small section label above a card ("Your keyboard"). */
    static TextView section(Context c, Theme t, String s) {
        TextView v = heading(c, t, s);
        v.setTextSize(14);
        v.setPadding(0, dp(c, 20), 0, dp(c, 6));
        return v;
    }

    static TextView body(Context c, Theme t, String s) {
        TextView v = text(c, t, s, 14, true);
        v.setPadding(0, dp(c, 8), 0, dp(c, 8));
        v.setLineSpacing(0, 1.15f);
        return v;
    }

    static GradientDrawable rounded(int fill, int stroke, float radiusPx, int strokePx) {
        GradientDrawable g = new GradientDrawable();
        g.setColor(fill);
        g.setCornerRadius(radiusPx);
        if (strokePx > 0) g.setStroke(strokePx, stroke);
        return g;
    }

    static void cardPadding(View v, int top, int bottom) {
        Context c = v.getContext();
        int inset = dp(c, 12);
        v.setPadding(inset, dp(c, top), inset, dp(c, bottom));
    }

    /** The card owns the horizontal inset for all its children and dividers. */
    static LinearLayout card(Context c, Theme t) {
        LinearLayout l = column(c);
        l.setBackground(rounded(t.card, 0, dp(c, 14), 0));
        cardPadding(l, 4, 4);
        l.setShowDividers(LinearLayout.SHOW_DIVIDER_MIDDLE);
        GradientDrawable div = new GradientDrawable();
        div.setColor(t.cardStroke);
        div.setSize(1, dp(c, 1));
        l.setDividerDrawable(div);
        return l;
    }

    static ImageView chevron(Context c, Theme t) {
        // The 24dp icon only paints its middle 8dp. Align that stroke with the switch track.
        ImageView arrow = new ImageView(c) {
            @Override public void onRtlPropertiesChanged(int direction) {
                super.onRtlPropertiesChanged(direction);
                setScaleX(direction == LAYOUT_DIRECTION_RTL ? -1 : 1);
            }
        };
        arrow.setImageDrawable(new Icons.IconDrawable("chevron_right", t.text));
        arrow.setImportantForAccessibility(View.IMPORTANT_FOR_ACCESSIBILITY_NO);
        arrow.setScaleType(ImageView.ScaleType.CENTER);
        var lp = new LinearLayout.LayoutParams(dp(c, 8), dp(c, 24));
        lp.setMarginStart(dp(c, 12));
        arrow.setLayoutParams(lp);
        return arrow;
    }

    private static void startIcon(TextView label, String token, int color) {
        var icon = new Icons.IconDrawable(token, color);
        int size = dp(label.getContext(), 22);
        icon.setBounds(0, 0, size, size);
        label.setCompoundDrawablesRelative(icon, null, null, null);
        label.setCompoundDrawablePadding(dp(label.getContext(), 14));
    }

    /** One native text layout and one spoken label for the whole row. */
    private static CharSequence summary(Theme t, String title, String subtitle) {
        if (subtitle == null) return title;
        android.text.SpannableString label = new android.text.SpannableString(title + "\n" + subtitle);
        label.setSpan(new android.text.style.ForegroundColorSpan(t.textSecondary), title.length() + 1, label.length(), 0);
        label.setSpan(new android.text.style.RelativeSizeSpan(.84f), title.length() + 1, label.length(), 0);
        return label;
    }

    /** A navigation row with an icon or keyboard preview, followed by its name and a chevron. */
    static LinearLayout navRow(Context c, Theme t, String icon, String title, String subtitle, View preview,
            View.OnClickListener l) {
        LinearLayout r = row(c);
        r.setPadding(0, dp(c, 12), 0, dp(c, 12));
        r.setMinimumHeight(dp(c, 56));
        if (preview != null) r.addView(preview, dp(c, 56), dp(c, 40));
        TextView label = text(c, t, "", 16, false);
        label.setText(summary(t, title, subtitle));
        if (preview != null) label.setPaddingRelative(dp(c, 12), 0, 0, 0);
        if (icon != null) startIcon(label, icon, t.control);
        r.addView(label, new LinearLayout.LayoutParams(0, -2, 1));
        r.addView(chevron(c, t));
        return tap(r, label.getText().toString(), l);
    }

    static void ripple(Context c, View v) {
        v.setForeground(c.getDrawable(themeRes(c, android.R.attr.selectableItemBackground)));
    }

    /** The resource a theme attribute (a click ripple) names. */
    static int themeRes(Context c, int attr) {
        TypedValue value = new TypedValue();
        c.getTheme().resolveAttribute(attr, value, true);
        return value.resourceId;
    }

    /** A switch row; the switch's text is its accessible name. */
    static Switch switchRow(Context c, Theme t, LinearLayout into, String title, String subtitle, boolean checked,
            Consumer<Boolean> onChange) {
        Switch sw = new Switch(c);
        sw.setText(summary(t, title, subtitle));
        sw.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16);
        sw.setTextColor(t.text);
        sw.setChecked(checked);
        sw.setPadding(0, dp(c, 12), 0, dp(c, 12));
        sw.setSwitchPadding(dp(c, 12));
        sw.setMinHeight(dp(c, 56));
        sw.setShowText(false);
        sw.setSplitTrack(false);
        sw.setSwitchMinWidth(dp(c, 46));
        int edge = dp(c, 3), thumbSize = dp(c, 20), height = thumbSize + 2 * edge;
        GradientDrawable track = rounded(t.control, 0, height, 0);
        track.setSize(dp(c, 46), height);
        track.setPadding(edge, edge, edge, edge);
        sw.setTrackDrawable(track);
        GradientDrawable thumb = rounded(t.card, 0, thumbSize, 0);
        thumb.setSize(thumbSize, thumbSize);
        sw.setThumbDrawable(new InsetDrawable(thumb, edge));
        int[][] states = {{android.R.attr.state_checked}, {}};
        sw.setThumbTintList(new ColorStateList(states, new int[] {t.card, t.textSecondary}));
        sw.setTrackTintList(new ColorStateList(states, new int[] {t.control, Theme.mix(t.card, t.textSecondary, .24f)}));
        sw.setOnCheckedChangeListener((b, on) -> onChange.accept(on));
        into.addView(sw);
        return sw;
    }

    static TextView button(Context c, Theme t, String label, boolean primary, View.OnClickListener l) {
        TextView b = text(c, t, label, 15, false);
        b.setGravity(Gravity.CENTER);
        b.setMinHeight(dp(c, 48));
        b.setPadding(dp(c, 20), 0, dp(c, 20), 0);
        b.setTypeface(Typeface.DEFAULT_BOLD);
        b.setBackground(primary ? rounded(t.control, 0, dp(c, 14), 0) : rounded(0, t.control, dp(c, 14), dp(c, 1)));
        b.setTextColor(primary ? t.card : t.control);
        return tap(b, label, l);
    }

    /** A text-style action (accent, no frame), e.g. "Clear recorded data". */
    static TextView linkRow(Context c, Theme t, String icon, String label, View.OnClickListener l) {
        int color = "trash".equals(icon) ? t.danger : t.control;
        TextView action = action(c, label, 16, color, label, l);
        action.setGravity(Gravity.START | Gravity.CENTER_VERTICAL);
        action.setPadding(0, 0, 0, 0);
        startIcon(action, icon, color);
        return action;
    }

    /** Labelled text field; its content description is the label (stable for automation). */
    static EditText field(Context c, Theme t, LinearLayout into, String label, String value, int inputType) {
        into.addView(text(c, t, label, 14, true));
        EditText e = editText(c, t, label, value, inputType);
        into.addView(e);
        return e;
    }

    static EditText editText(Context c, Theme t, String label, String value, int inputType) {
        EditText e = new EditText(c);
        e.setText(value);
        e.setTextColor(t.text);
        e.setContentDescription(label);
        e.setInputType(inputType == 0 ? InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS : inputType);
        e.setBackgroundTintList(ColorStateList.valueOf(t.control));
        return e;
    }

    static LinearLayout.LayoutParams margins(Context c, int l, int t, int r, int b) {
        LinearLayout.LayoutParams lp = new LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
        lp.setMargins(dp(c, l), dp(c, t), dp(c, r), dp(c, b));
        return lp;
    }

    static Theme theme(Context c) {
        return Theme.of(c, "auto", null);
    }

    static void tintBars(android.view.Window window, Theme theme) {
        int bars = android.view.WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS
                | android.view.WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS;
        window.getInsetsController().setSystemBarsAppearance(theme.dark ? 0 : bars, bars);
    }

    // ---- keyboard panels (dictation, clipboard): strip colours, no cards ------------

    /** Disabled actions look disabled, and say so to accessibility services. */
    static <V extends View> V enable(V v, boolean enabled) {
        v.setEnabled(enabled);
        v.setAlpha(enabled ? 1f : 0.38f);
        return v;
    }

    /** Clickable, focusable and rippling under its spoken name; `l` may be set later. */
    static <V extends View> V tap(V v, String description, View.OnClickListener l) {
        v.setClickable(true);
        v.setFocusable(true);
        v.setContentDescription(description);
        ripple(v.getContext(), v);
        if (l != null) v.setOnClickListener(l);
        return v;
    }

    static TextView label(Context c, String s, float sp, int color) {
        TextView v = new TextView(c);
        v.setText(s);
        v.setTextSize(TypedValue.COMPLEX_UNIT_SP, sp);
        v.setTextColor(color);
        return v;
    }

    /** A one-line heading, ellipsized at the end. */
    static TextView title(Context c, String s, float sp, int color) {
        TextView v = label(c, s, sp, color);
        v.setSingleLine();
        v.setEllipsize(android.text.TextUtils.TruncateAt.END);
        v.setAccessibilityHeading(true);
        return v;
    }

    /** A frameless text action with a 48dp touch target; `l` may be set later. */
    static TextView action(Context c, String s, float sp, int color, String description, View.OnClickListener l) {
        TextView v = label(c, s, sp, color);
        v.setGravity(Gravity.CENTER);
        v.setPadding(dp(c, 12), 0, dp(c, 12), 0);
        v.setMinWidth(dp(c, 48));
        v.setMinHeight(dp(c, 48));
        return tap(v, description, l);
    }

    /** Puts a 22dp icon before `v`'s text (an icon-only action when the text is empty). */
    static TextView leading(TextView v, String token, int color) {
        Icons.IconDrawable icon = new Icons.IconDrawable(token, color);
        icon.setBounds(0, 0, dp(v.getContext(), 22), dp(v.getContext(), 22));
        v.setCompoundDrawables(icon, null, null, null);
        return v;
    }
}
