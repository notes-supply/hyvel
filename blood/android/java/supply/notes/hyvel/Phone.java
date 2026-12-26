package supply.notes.hyvel;

import android.Manifest;
import android.animation.ValueAnimator;
import android.content.Context;
import android.content.pm.PackageManager;
import android.content.res.Configuration;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import java.io.File;

/** What only the phone knows, for the keyboard and for the settings app: `keyboard.Phone` and `settings.Phone`. */
final class Phone {
    private Phone() {}

    /** Whether its chip multiplies many small numbers at once. It hears several times as fast then. */
    static boolean quick = Core.quick();

    /** `dirs`: where there may be files that it has use for. */
    static JSONObject of(Context c, File... dirs) {
        Configuration now = c.getResources().getConfiguration();
        boolean night = (now.uiMode & Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES;
        JSONArray tones = new JSONArray();
        for (int tone : night ? NIGHT : DAY) tones.put(c.getColor(tone) & 0xFFFFFFFFL);
        try {
            return new JSONObject().put("night", night).put("tones", tones).put("smallest", now.smallestScreenWidthDp).put("sideways", now.orientation == Configuration.ORIENTATION_LANDSCAPE)
                    .put("density", c.getResources().getDisplayMetrics().density).put("still", !ValueAnimator.areAnimatorsEnabled()).put("files", files(dirs))
                    .put("microphone", c.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED);
        } catch (JSONException e) { throw new IllegalStateException(e); }
    }

    /** What is in these folders, as "name=size". */
    private static JSONArray files(File... dirs) {
        JSONArray out = new JSONArray();
        for (File dir : dirs) for (File f : Errands.files(dir)) if (f.isFile()) out.put(f.getName() + "=" + f.length());
        return out;
    }

    /** Material You's tones in the order `paint.Theme.wallpaper` takes them. */
    private static final int[] NIGHT = {android.R.color.system_neutral1_900, android.R.color.system_neutral1_800, android.R.color.system_neutral2_700, android.R.color.system_neutral2_600,
            android.R.color.system_neutral1_50, android.R.color.system_neutral2_200, android.R.color.system_accent1_200, android.R.color.system_accent1_800,
            android.R.color.system_accent1_700, android.R.color.system_neutral1_800, android.R.color.system_neutral2_600};
    private static final int[] DAY = {android.R.color.system_neutral2_100, android.R.color.system_neutral1_10, android.R.color.system_accent2_100, android.R.color.system_accent2_200,
            android.R.color.system_neutral1_900, android.R.color.system_neutral2_700, android.R.color.system_accent1_600, android.R.color.system_accent1_0,
            android.R.color.system_accent1_100, android.R.color.system_neutral1_50, android.R.color.system_accent2_100};
}
