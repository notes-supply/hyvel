package supply.notes.devkeyboard;

import android.os.Process;

import org.json.JSONException;
import org.json.JSONObject;

import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;

final class Whistle {
    static boolean supported() {
        // The device's supported ABI list can include translated ARM apps on x86.
        String arch = System.getProperty("os.arch");
        return Process.is64Bit() && ("aarch64".equals(arch) || "arm64".equals(arch));
    }

    static String run(ByteBuffer model, ByteBuffer pcm, String language, String[] hints) throws JSONException {
        System.loadLibrary("whistle");
        byte[] words = hints.length == 0 ? null : String.join("\n", hints).getBytes(StandardCharsets.UTF_8);
        return transcript(decode(model, pcm, "auto".equals(language) ? null : language, words));
    }

    static String transcript(byte[] json) throws JSONException {
        if (json == null) return null;
        Object text = new JSONObject(new String(json, StandardCharsets.UTF_8)).opt("text");
        // Stay below 64 KiB on Binder even for the core's 16,000 supplementary characters.
        return text instanceof String s && s.length() <= 32_000 ? s.trim() : null;
    }

    private static native byte[] decode(ByteBuffer model, ByteBuffer pcm, String language, byte[] hints);
}
