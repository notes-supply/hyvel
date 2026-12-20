package supply.notes.devkeyboard;

import org.json.JSONArray;
import org.json.JSONException;

import java.io.File;
import java.io.IOException;
import java.util.List;

final class SpeechHints {
    private static final String PURPOSE = "hyvel-offline-speech-hints-v1";
    private final VoiceRecoveryFiles.Metadata file;
    private final VoiceRecoveryFiles.Key key;

    SpeechHints(File dir) {
        this(VoiceRecoveryFiles.stored(new File(dir, "speech-hints.enc"), 4096),
                () -> SecretStore.key(PURPOSE));
    }

    SpeechHints(VoiceRecoveryFiles.Metadata file, VoiceRecoveryFiles.Key key) {
        this.file = file;
        this.key = key;
    }

    private static List<String> words(JSONArray list) throws JSONException {
        String[] terms = new String[list.length()];
        for (int i = 0; i < terms.length; ++i) terms[i] = list.getString(i);
        return List.of(terms);
    }

    List<String> read() throws IOException {
        synchronized (SpeechHints.class) {
            try {
                return words(new JSONArray(VoiceRecoveryFiles.readList(file, key, PURPOSE)));
            } catch (JSONException e) { throw new IOException("Unreadable speech hints"); }
        }
    }

    record Conflict(List<String> saved) {}

    Conflict save(List<String> original, JSONArray terms) throws IOException {
        List<String> next;
        try { next = words(terms); }
        catch (JSONException e) { throw new IOException("Invalid speech hints"); }
        synchronized (SpeechHints.class) {
            List<String> saved = read();
            if (saved.equals(next)) return null;
            if (!saved.equals(original)) return new Conflict(saved);
            VoiceRecoveryFiles.saveList(file, key, PURPOSE, new JSONArray(next).toString());
            return null;
        }
    }

    String[] available() {
        try { return read().toArray(new String[0]); }
        catch (IOException e) { return new String[0]; }
    }
}
