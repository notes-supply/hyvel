package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.nio.charset.StandardCharsets;
import org.json.JSONException;
import org.junit.Test;

public class WhistleTest {
    private static String text(String json) throws JSONException {
        return Whistle.transcript(json.getBytes(StandardCharsets.UTF_8));
    }

    @Test public void onlyTranscriptTextCrossesBackToTheKeyboard() throws Exception {
        assertEquals("Cześć, świecie!", text("{\"language\":\"pl\",\"text\":\" Cześć, świecie!\\n\",\"ttft_ms\":7}"));
        assertEquals("", text("{\"text\":\" \"}"));
        assertNull(Whistle.transcript(null));
        assertNull(text("{\"error\":\"native details\"}"));
        assertNull(text("{\"text\":123}"));
        assertNull(text("{\"text\":\"" + "a".repeat(100_000) + "\"}"));
        assertThrows(JSONException.class, () -> text("{"));
    }

    @Test public void cancelledRequestNeverOpensModelOrBindsService() {
        VoiceClient.Call call = new VoiceClient.Call(1);
        call.cancel();
        assertEquals("", IsolatedSpeech.transcribe(null, call, SpeechModel.WHISTLE, null,
                "auto", new short[] {1}, new String[] {"Hyvel"}, percent -> fail("Cancelled job reported progress")));
    }
}
