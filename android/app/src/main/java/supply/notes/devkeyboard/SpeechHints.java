package supply.notes.devkeyboard;

import org.json.JSONArray;
import org.json.JSONException;

import java.io.File;
import java.io.IOException;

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

    String[] read() throws IOException {
        synchronized (SpeechHints.class) {
            try {
                JSONArray list = new JSONArray(VoiceRecoveryFiles.readList(file, key, PURPOSE));
                String[] terms = new String[list.length()];
                for (int i = 0; i < terms.length; ++i) terms[i] = list.getString(i);
                return terms;
            } catch (JSONException e) { throw new IOException("Unreadable speech hints"); }
        }
    }

    void save(JSONArray terms) throws IOException {
        synchronized (SpeechHints.class) {
            VoiceRecoveryFiles.saveList(file, key, PURPOSE, terms.toString());
        }
    }

    String[] available() {
        try { return read(); }
        catch (IOException e) { return new String[0]; }
    }
}
