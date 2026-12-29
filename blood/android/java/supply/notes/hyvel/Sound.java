package supply.notes.hyvel;

import java.io.ByteArrayOutputStream;
import java.util.ArrayDeque;

final class Sound {
    static final int SECOND = 32000;
    private final boolean wanted;
    private final ArrayDeque<byte[]> steps = new ArrayDeque<>();
    private int waiting;
    private boolean ended;
    private long endedAt;

    Sound(boolean wanted) { this.wanted = wanted; }

    synchronized void add(byte[] step) {
        if (!wanted || ended) return;
        steps.add(step);
        waiting += step.length;
        notifyAll();
    }

    synchronized void end() {
        if (ended) return;
        ended = true;
        endedAt = System.nanoTime();
        notifyAll();
    }

    synchronized long endedAt() { return endedAt; }

    synchronized byte[] take(int least, int most) throws InterruptedException {
        while (!ended && waiting < least) wait();
        ByteArrayOutputStream out = new ByteArrayOutputStream(Math.min(waiting, most));
        while (!steps.isEmpty() && out.size() + steps.peek().length <= most) {
            byte[] step = steps.remove();
            waiting -= step.length;
            out.write(step, 0, step.length);
        }
        return out.toByteArray();
    }
}
