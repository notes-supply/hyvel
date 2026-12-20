package supply.notes.devkeyboard;

import org.junit.Test;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;

import static org.junit.Assert.*;

public class SpeechWorkTest {
    private static final int SECOND = VoiceSignal.RATE;
    private final ArrayDeque<Runnable> jobs = new ArrayDeque<>();
    private final ArrayList<Integer> lengths = new ArrayList<>();
    private final short[] audio = new short[SECOND * 4];
    private int loads, closes, aborts;
    private boolean fail;

    private final SpeechWork.Decoder decoder = new SpeechWork.Decoder() {
        private boolean ready;
        public void load() {
            if (!ready) loads++;
            ready = true;
        }
        public String decode(String language, short[] pcm) {
            assertTrue(ready);
            lengths.add(pcm.length);
            if (fail) throw new IllegalArgumentException("model error");
            return pcm[0] == 3 ? "second" : "first";
        }
        public void abort() { aborts++; }
        public void close() { closes++; }
    };
    private final SpeechWork work = new SpeechWork("parakeet", jobs::add, decoder, audio.length,
            (pcm, from, to) -> from == 0 && to >= SECOND * 2 ? SECOND : 0);

    private void drain() { while (!jobs.isEmpty()) jobs.remove().run(); }

    private void start() {
        audio[0] = 2;
        audio[SECOND] = 3;
        audio[SECOND + 1] = 90;
        work.ready();
        work.append(audio, SECOND * 2);
        drain();
    }

    @Test public void decodesWhileRecordingAndFinishesWithOnlyTheRemainingJournal() {
        start();
        assertEquals(List.of(SECOND), lengths);
        assertEquals("first second", work.finish("parakeet", "en", audio));
        assertEquals(List.of(SECOND, SECOND * 3), lengths);
        work.close();
        drain();
        assertEquals(1, loads);
        assertEquals(1, closes);
    }

    @Test public void changedOrTruncatedJournalInvalidatesSpeculation() {
        start();
        audio[0] = 3;
        assertEquals("second", work.finish("parakeet", "en", audio));
        assertEquals(List.of(SECOND, audio.length), lengths);
    }

    @Test public void shortTailIsJoinedToThePriorSection() {
        start();
        short[] shortJournal = Arrays.copyOf(audio, SECOND + 500);
        assertEquals("first", work.finish("parakeet", "en", shortJournal));
        assertEquals(List.of(SECOND, shortJournal.length), lengths);
    }

    @Test public void speculativeFailureRetriesTheSavedRecordingWhole() {
        fail = true;
        start();
        fail = false;
        assertEquals("first", work.finish("parakeet", "en", audio));
        assertEquals(List.of(SECOND, audio.length), lengths);
    }

    @Test public void anOverloadedWorkerNeverBuildsAQueueOfDecodes() {
        work.ready();
        for (int i = 0; i < 80; i++) work.append(audio, SECOND / 20);
        assertEquals(2, jobs.size());
        drain();
        assertTrue(lengths.isEmpty());
        assertEquals("first", work.finish("parakeet", "en", audio));
        assertEquals(List.of(audio.length), lengths);
    }

    @Test public void cancellingBeforeTheWorkerStartsSkipsLoadingAndDecoding() {
        work.ready();
        work.append(audio, audio.length);
        work.close();
        work.close();
        drain();
        assertEquals("", work.finish("parakeet", "en", audio));
        assertTrue(lengths.isEmpty());
        assertEquals(0, loads);
        assertEquals(1, aborts);
        assertEquals(1, closes);
    }
}
