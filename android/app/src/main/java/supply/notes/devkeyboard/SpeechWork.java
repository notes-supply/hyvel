package supply.notes.devkeyboard;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.concurrent.Executor;
import java.util.function.IntConsumer;

final class SpeechWork implements AutoCloseable {
    interface Decoder extends AutoCloseable {
        void load();
        String decode(String language, short[] samples, IntConsumer progress);
        void abort();
        @Override void close();
    }

    interface Breaks { int find(short[] pcm, int start, int end); }
    private record Section(int end, String text) {}

    private final String engine;
    private final Executor worker;
    private final Decoder decoder;
    private final Breaks breaks;
    private final short[] capture;
    private final ArrayList<Section> sections = new ArrayList<>();
    private boolean scanning;
    private int written, scanned;
    private volatile int processed;
    private volatile boolean closed, failed;

    SpeechWork(String engine, Executor worker, Decoder decoder, int capacity, Breaks breaks) {
        this.engine = engine;
        this.worker = worker;
        this.decoder = decoder;
        this.breaks = breaks;
        capture = capacity == 0 ? null : new short[capacity];
    }

    void ready() {
        worker.execute(() -> {
            if (closed) return;
            try { decoder.load(); }
            catch (IllegalArgumentException e) { failed = true; }
        });
    }

    synchronized void append(short[] chunk, int count) {
        if (closed || failed || capture == null) return;
        if (count > capture.length - written) {
            failed = true;
            return;
        }
        System.arraycopy(chunk, 0, capture, written, count);
        written += count;
        if (breaks == null || scanning || written - scanned < VoiceSignal.RATE) return;
        int end = scanned = written - written % VoiceSignal.RATE;
        scanning = true;
        worker.execute(() -> {
            try {
                if (!closed && !failed) scan(end);
            } catch (IllegalArgumentException e) {
                failed = true;
            } finally {
                synchronized (this) { scanning = false; }
            }
        });
    }

    private int through() {
        return sections.isEmpty() ? 0 : sections.get(sections.size() - 1).end();
    }

    private void scan(int end) {
        int start = through();
        int cut = breaks.find(capture, start, end);
        if (cut <= start || cut >= end || closed) return;
        short[] segment = Arrays.copyOfRange(capture, start, cut);
        try {
            String text = decoder.decode("en", segment, null);
            if (text.isEmpty()) failed = true;
            else if (!closed) {
                sections.add(new Section(cut, text));
                processed = cut / VoiceSignal.RATE;
            }
        } finally { Arrays.fill(segment, (short) 0); }
    }

    int processedSeconds() { return closed || failed ? 0 : processed; }

    synchronized short[] recorded(int saved) {
        if (closed || capture == null || saved != written) return null;
        return Arrays.copyOf(capture, written);
    }

    private boolean matchesRecording(short[] journal) {
        int end = through();
        if (failed || end > journal.length) return false;
        for (int i = 0; i < end; i++) if (journal[i] != capture[i]) return false;
        return true;
    }

    String finish(String expected, String language, short[] journal, IntConsumer progress) {
        if (closed) return "";
        if (!expected.equals(engine)) throw new IllegalArgumentException("Dictation model changed");
        decoder.load();
        if (closed) return "";
        if (!matchesRecording(journal)) sections.clear();
        if (!sections.isEmpty() && journal.length - through() < VoiceSignal.RATE)
            sections.remove(sections.size() - 1);
        if (sections.isEmpty()) return decoder.decode(language, journal, progress);
        StringBuilder text = new StringBuilder();
        for (Section section : sections) text.append(section.text()).append(' ');
        short[] tail = Arrays.copyOfRange(journal, through(), journal.length);
        try {
            if (VoiceSignal.hasSignal(tail)) {
                String last = decoder.decode(language, tail, null);
                if (closed) return "";
                if (last.isEmpty()) return decoder.decode(language, journal, progress);
                text.append(last);
            }
            return text.toString().trim();
        } finally { Arrays.fill(tail, (short) 0); }
    }

    @Override public synchronized void close() {
        if (closed) return;
        closed = true;
        decoder.abort();
        worker.execute(() -> {
            if (capture != null) Arrays.fill(capture, (short) 0);
            sections.clear();
            decoder.close();
        });
    }
}
