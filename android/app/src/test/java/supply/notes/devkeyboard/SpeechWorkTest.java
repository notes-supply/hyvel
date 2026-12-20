package supply.notes.devkeyboard;

import org.junit.Test;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.function.IntConsumer;

import static org.junit.Assert.*;

public class SpeechWorkTest {
    private static final int SECOND = VoiceSignal.RATE;
    private final ArrayDeque<Runnable> jobs = new ArrayDeque<>();
    private final ArrayList<Integer> lengths = new ArrayList<>();
    private final short[] audio = new short[SECOND * 4];
    private int loads, closes, aborts;
    private boolean fail, missTail;

    private final SpeechWork.Decoder decoder = new SpeechWork.Decoder() {
        private boolean ready;
        public void load() {
            if (!ready) loads++;
            ready = true;
        }
        public String decode(String language, short[] pcm, IntConsumer progress) {
            if (progress != null) progress.accept(35);
            assertTrue(ready);
            lengths.add(pcm.length);
            if (fail) throw new IllegalArgumentException("model error");
            if (missTail && pcm[0] == 3) return "";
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
        assertEquals(1, work.processedSeconds());
        assertEquals("first second", work.finish("parakeet", "en", audio, null));
        assertEquals(List.of(SECOND, SECOND * 3), lengths);
        work.close();
        assertEquals(0, work.processedSeconds());
        drain();
        assertEquals(1, loads);
        assertEquals(1, closes);
    }

    @Test public void liveAudioIsBoundToTheLengthCommittedByTheRecorder() {
        start();
        assertNull(work.recorded(SECOND));
        assertNull(work.recorded(SECOND * 3));
        short[] live = work.recorded(SECOND * 2);
        assertArrayEquals(Arrays.copyOf(audio, SECOND * 2), live);
        work.close();
        drain();
        assertNull(work.recorded(SECOND * 2));
        assertEquals(2, live[0]);
    }

    @Test public void wholeClipModelsKeepTheCompleteCaptureWithoutAnySegmentWork() {
        SpeechWork whole = new SpeechWork("tiny", jobs::add, decoder, audio.length, null);
        whole.ready();
        audio[0] = 3;
        whole.append(audio, audio.length);
        drain();
        assertEquals(1, loads);
        assertEquals(0, whole.processedSeconds());
        assertTrue(lengths.isEmpty());
        ArrayList<Integer> progress = new ArrayList<>();
        assertEquals("second", whole.finish("tiny", "en", whole.recorded(audio.length), progress::add));
        assertEquals(List.of(35), progress);
        assertEquals(List.of(audio.length), lengths);
    }

    @Test public void unmatchedVoicedTailRetriesWholeInsteadOfInsertingJustThePrefix() {
        start();
        missTail = true;
        assertEquals("first", work.finish("parakeet", "en", audio, null));
        assertEquals(List.of(SECOND, SECOND * 3, audio.length), lengths);
    }

    @Test public void aShortenedJournalNeverIncludesWordsFromTheDiscardedAudio() {
        start();
        short[] shorter = Arrays.copyOf(audio, SECOND / 2);
        assertEquals("first", work.finish("parakeet", "en", shorter, null));
        assertEquals(List.of(SECOND, shorter.length), lengths);
    }

    @Test public void sectionsAdvanceInOrderAndSilenceDoesNotBecomeAWord() {
        SpeechWork longTake = new SpeechWork("parakeet", jobs::add, decoder, audio.length,
                (pcm, from, to) -> from + SECOND);
        longTake.ready();
        longTake.append(audio, SECOND * 2);
        drain();
        audio[0] = 3;
        longTake.append(audio, SECOND);
        drain();
        longTake.append(audio, SECOND);
        drain();
        assertEquals(3, longTake.processedSeconds());
        Arrays.fill(audio, (short) 0);
        audio[SECOND * 2] = 3;
        assertEquals("first first second", longTake.finish("parakeet", "en", audio, null));
        assertEquals(List.of(SECOND, SECOND, SECOND), lengths);
    }

    @Test public void cancelledHandoffReleasesOnceWithoutDeliveringOrStartingAnotherJob() {
        start();
        VoiceClientTest.Env env = new VoiceClientTest.Env();
        VoiceClient client = new VoiceClient(env, jobs::add);
        VoiceClient.Call call = client.open(42, work);
        client.send(call, "{\"voice\":{\"engine\":\"parakeet\",\"languages\":\"en\"}}", audio, null, null);
        client.cancelAll();
        drain();
        assertFalse(client.retire(call));
        assertTrue(env.delivered.isEmpty());
        assertEquals(0, env.posts);
        assertArrayEquals(new short[audio.length], audio);
        assertEquals(1, closes);
        assertEquals(1, aborts);
    }

    @Test public void aDifferentModelCannotReuseARecordingInProgress() {
        start();
        assertThrows(IllegalArgumentException.class, () -> work.finish("tiny", "en", audio, null));
        assertEquals(List.of(SECOND), lengths);
    }

    @Test public void changedOrTruncatedJournalInvalidatesSpeculation() {
        start();
        audio[0] = 3;
        assertEquals("second", work.finish("parakeet", "en", audio, null));
        assertEquals(List.of(SECOND, audio.length), lengths);
    }

    @Test public void shortTailIsJoinedToThePriorSection() {
        start();
        short[] shortJournal = Arrays.copyOf(audio, SECOND + 500);
        assertEquals("first", work.finish("parakeet", "en", shortJournal, null));
        assertEquals(List.of(SECOND, shortJournal.length), lengths);
    }

    @Test public void speculativeFailureRetriesTheSavedRecordingWhole() {
        fail = true;
        start();
        fail = false;
        assertEquals("first", work.finish("parakeet", "en", audio, null));
        assertEquals(List.of(SECOND, audio.length), lengths);
    }

    @Test public void anOverloadedWorkerNeverBuildsAQueueOfDecodes() {
        work.ready();
        for (int i = 0; i < 80; i++) work.append(audio, SECOND / 20);
        assertEquals(2, jobs.size());
        drain();
        assertTrue(lengths.isEmpty());
        assertEquals("first", work.finish("parakeet", "en", audio, null));
        assertEquals(List.of(audio.length), lengths);
    }

    @Test public void cancellingBeforeTheWorkerStartsSkipsLoadingAndDecoding() {
        work.ready();
        work.append(audio, audio.length);
        work.close();
        work.close();
        drain();
        assertEquals("", work.finish("parakeet", "en", audio, null));
        assertTrue(lengths.isEmpty());
        assertEquals(0, loads);
        assertEquals(1, aborts);
        assertEquals(1, closes);
    }
}
