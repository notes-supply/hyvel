package supply.notes.hyvel;

import static android.os.VibrationEffect.*;
import static android.view.HapticFeedbackConstants.*;

import android.content.Context;
import android.media.AudioAttributes;
import android.media.AudioManager;
import android.os.Build;
import android.os.Process;
import android.os.VibrationAttributes;
import android.os.Vibrator;
import android.provider.Settings;
import android.view.View;

import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * How keys feel. "phone" is the phone's own keyboard effect. The others are a click on press and a tick on release (hex's
 * KeyHaptics.kt, MIT), "soft" and "deep" with a lighter and a heavier press. A refusal is two ticks.
 */
final class Haptics {
    private Haptics() {}

    /** `vibrate` only returns once Android's own process has taken it on, however busy that is. A key waits for nobody, so this thread does. */
    static final ExecutorService HAND = Executors.newSingleThreadExecutor(work -> new Thread(() -> { Process.setThreadPriority(Process.THREAD_PRIORITY_URGENT_DISPLAY); work.run(); }, "hyvel-feel"));
    private static final int[] PHONE = {KEYBOARD_PRESS, LONG_PRESS, TEXT_HANDLE_MOVE, KEYBOARD_RELEASE, REJECT};

    /** `what`: which feel, 8 for the key sound, and the strength in percent from bit 8 on, as in `wire.blood`. */
    static void play(View on, int what, String style) {
        // This one is for views alone, and Android doesn't wait for it.
        boolean phone = style.equals("phone");
        if (phone && what >> 8 != 0) on.performHapticFeedback(PHONE[what & 7]);
        if (phone && (what & 8) == 0) return;
        Context c = on.getContext().getApplicationContext();
        HAND.execute(() -> {
            long began = System.nanoTime();
            if ((what & 8) != 0) c.getSystemService(AudioManager.class).playSoundEffect(AudioManager.FX_KEYPRESS_STANDARD);
            if (what >> 8 != 0 && !phone) vibrate(c, what & 7, what >> 8, style);
            Times.felt(System.nanoTime() - began);
        });
    }

    /** Heavy, plain, light: the part Android composes it of, what it does where it can't, and else for how many ms. */
    private static final int[][] WEIGHTS = {
            {Composition.PRIMITIVE_THUD, EFFECT_HEAVY_CLICK, 30},
            {Composition.PRIMITIVE_CLICK, EFFECT_CLICK, 20},
            {Composition.PRIMITIVE_TICK, EFFECT_TICK, 12}};

    private static void vibrate(Context c, int feel, int percent, String style) {
        Vibrator v = c.getSystemService(Vibrator.class);
        if (v == null || !v.hasVibrator() || Settings.System.getInt(c.getContentResolver(), Settings.System.HAPTIC_FEEDBACK_ENABLED, 1) == 0) return;
        int[] weight = WEIGHTS[feel == 1 || feel == 0 && style.equals("deep") ? 0 : feel == 0 && !style.equals("soft") ? 1 : 2];
        int part = weight[0], ready = feel == 4 ? EFFECT_DOUBLE_CLICK : weight[1];
        var once = startComposition().addPrimitive(part, percent / 100f);
        var effect = v.arePrimitivesSupported(part)[0] ? (feel == 4 ? once.addPrimitive(part, percent / 100f, 90) : once).compose()
                : v.areEffectsSupported(ready)[0] != Vibrator.VIBRATION_EFFECT_SUPPORT_NO ? createPredefined(ready)
                : createOneShot(weight[2], v.hasAmplitudeControl() ? Math.max(1, 255 * percent / 100) : DEFAULT_AMPLITUDE);
        // As touch, so that Android applies the person's own choices for it.
        if (Build.VERSION.SDK_INT >= 33) v.vibrate(effect, VibrationAttributes.createForUsage(VibrationAttributes.USAGE_TOUCH));
        else v.vibrate(effect, new AudioAttributes.Builder().setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION).setUsage(AudioAttributes.USAGE_ASSISTANCE_SONIFICATION).build());
    }
}
