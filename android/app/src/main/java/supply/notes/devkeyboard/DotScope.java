package supply.notes.devkeyboard;

/**
 * The dictation row's dot field, after hex's iPhone scope
 * (ios/HEXShared/DotScope.swift and DotScopeShader.metal at b174c41f; MIT):
 * loudness in dB, levelled against the room and the recent peak (attack
 * 0.04 s), followed by an envelope (release 0.15 s) and a critically damped
 * spring, stepped at 240 Hz. Two braided traces cross a grid of dots; a dot
 * lights where a trace passes and fades like phosphor; loudness travels out
 * from the middle; in silence the braid breathes (5.5 s). Paused is Hyvel's
 * own: the voice stops where it was, the braid winds to a halt around a pause
 * mark, and its colour spreads from there; resuming draws it back in. Unheard
 * is a pause with nothing in it: the braid falls flat and the mark is a
 * question, which shakes its head once. Pure
 * arithmetic: the geometry is computed in {@link #layout} and a frame allocates
 * nothing. Its output is the dots sorted into {@link #LEVELS} brightness steps,
 * then the same steps again for those in the paused colour, one draw call a
 * step ({@link #points}, {@link #start}, {@link #count}).
 */
final class DotScope {
    static final int STARTING = 0, RECORDING = 1, PROCESSING = 2, PAUSED = 3, UNHEARD = 4;
    static final int LEVELS = 16;
    static final float STEP = 1 / 240f;
    static final float PITCH_DP = 3.25f;
    private static final float TAU = (float) (2 * Math.PI), BREATH = 5.5f, TRAVEL = 150, PHOSPHOR = .6f;
    private static final float GAIN = 1.18f, NOISE_FLOOR = -60, REST_LIVE = .18f, UNLIT = .08f, FULL = .98f;
    private static final float AMP_OMEGA = TAU * 6.5f, FADE_OMEGA = TAU / .28f, PAUSE_OMEGA = TAU / .55f, EDGE_FADE_DP = 18;
    private static final float[] SPEEDS = {.8f, 1.25f, 1.85f, 2.6f}, WEIGHTS = {.55f, .42f, .30f, .20f},
            FREQS = {1.4f, 2.4f, 3.8f, 5.6f};
    private static final int HISTORY = 512, AMP = 0, COOL = 2, PAUSE = 4, HUSH = 6, LUT = 256, LUT_SCALE = 32;
    private static final float K_ROOM_FALL = k(.30f), K_ROOM_RISE = k(6), K_ATTACK = k(.04f), K_PEAK_FALL = k(3),
            K_ENV_RISE = k(.022f), K_ENV_FALL = k(.15f), K_LIVE_RISE = k(.22f), K_LIVE_FALL = k(.36f), K_DIM = k(.16f),
            K_HALT = k(.2f);
    /** By distance from a trace (rows, 1/32 steps): its core and its glow; and brightness to alpha. */
    private static final float[] CORE = new float[LUT], GLOW = new float[LUT], CURVE = new float[LUT + 1];

    static {
        for (int i = 0; i < LUT; i++) {
            double d = i / (double) LUT_SCALE;
            CORE[i] = (float) Math.exp(-d * d / .25);
            GLOW[i] = (float) Math.min(1.2, CORE[i] + .5 * Math.exp(-d / .8));
        }
        for (int i = 0; i <= LUT; i++) CURVE[i] = (float) Math.pow(i / (double) LUT, .8);
    }

    /** The question mark, a row a string, as thick as the pause's bars. */
    private static final String[] QUESTION = {" #### ", "##  ##", "    ##", "   ## ", "  ##  ", "      ", "  ##  "};

    // Loudness and motion.
    private float peak = -30, room = -55, pending;
    private float level, envelope, live, dim, carrier, time, enter, flow, asked;
    private final float[] springs = new float[8];
    private static final float[] PHASES = {.1f, 1.7f, 3.3f, 4.6f, 2.4f, .6f, 5.1f, 1.9f};
    private final float[] phases = PHASES.clone();
    private final float[] history = new float[HISTORY];
    private int head, stage = STARTING;

    // Geometry (layout) and the frame's output.
    int cols, rows;
    private int samples;
    private float halfWidth, flowSpacing, crossing;
    private float[] dotX, dotY, fromMiddle, window, floorRow, x, own, delay, ends, reach, helixSin, helixCos, laneSin, laneCos,
            ys, bright, tails;
    private byte[] bucket;
    float[] points = new float[0];
    final int[] start = new int[2 * LEVELS], count = new int[2 * LEVELS];
    private final float[] laneC = new float[4], laneS = new float[4];
    private final int[] cursor = new int[2 * LEVELS];

    private static float k(float tau) { return (float) (1 - Math.exp(-STEP / tau)); }

    static float clamp01(float v) { return v < 0 ? 0 : v > 1 ? 1 : v; }

    static float smoothstep(float a, float b, float v) {
        float t = clamp01((v - a) / (b - a));
        return t * t * (3 - 2 * t);
    }

    /**
     * One step of a critically damped spring (hex's DotSpring, bounce 0):
     * `s[at]` is the position and `s[at + 1]` the velocity, moving toward
     * `target` at `omega` (rad/s) for `dt` seconds; it never overshoots.
     */
    static void spring(float[] s, int at, float target, float omega, float dt) {
        float x0 = s[at] - target, v0 = s[at + 1], c = v0 + omega * x0, e = (float) Math.exp(-omega * dt);
        s[at] = target + (x0 + c * dt) * e;
        s[at + 1] = (v0 - omega * c * dt) * e;
    }

    /** A new dictation: the field opens from the middle with nothing remembered but the room's level. */
    void reset() {
        float keepPeak = peak, keepRoom = room;
        level = envelope = live = dim = carrier = time = enter = flow = pending = 0;
        java.util.Arrays.fill(springs, 0);
        java.util.Arrays.fill(history, 0);
        if (tails != null) java.util.Arrays.fill(tails, 0);
        System.arraycopy(PHASES, 0, phases, 0, 8);
        peak = keepPeak;
        room = keepRoom;
    }

    /**
     * The grid for a `width` × `height` px field at `density`: odd rows (at
     * most 9) and columns every {@link #PITCH_DP}, centred; everything a frame
     * reads per column, row or sample.
     */
    void layout(int width, int height, float density) {
        float pitch = PITCH_DP * density;
        int r = Math.min(9, (int) (height / pitch) - 1);
        rows = Math.max(1, r % 2 == 0 ? r - 1 : r);
        cols = Math.max(0, Math.min(192, (int) (width / pitch) - 1));
        samples = Math.max(0, 2 * cols - 1);
        int dots = cols * rows;
        float widthDp = (cols - 1) * PITCH_DP;
        halfWidth = Math.max(1, widthDp / 2);
        flowSpacing = .7f * Math.max(96, widthDp * .45f);
        float cycles = Math.max(1.6f, widthDp / 110);
        crossing = TAU * cycles / 2;
        dotX = new float[cols];
        window = new float[cols];
        for (int i = 0; i < cols; i++) {
            dotX[i] = width / 2f + (i - (cols - 1) / 2f) * pitch;
            float fromEdge = Math.min(i, cols - 1 - i) * PITCH_DP;
            window[i] = smoothstep(0, EDGE_FADE_DP, fromEdge + PITCH_DP);
        }
        dotY = new float[rows];
        floorRow = new float[rows];
        float mid = (rows - 1) / 2f;
        for (int j = 0; j < rows; j++) {
            dotY[j] = height / 2f + (j - mid) * pitch;
            floorRow[j] = UNLIT * (1 - .7f * smoothstep(.35f, .95f, Math.abs(j - mid) / (mid + .5f)));
        }
        fromMiddle = new float[dots];
        for (int n = 0; n < dots; n++)
            fromMiddle[n] = PITCH_DP * (float) Math.hypot(n % cols - (cols - 1) / 2f, n / cols - mid);
        x = new float[samples];
        own = new float[samples];
        delay = new float[samples];
        ends = new float[samples];
        reach = new float[samples];
        helixSin = new float[samples];
        helixCos = new float[samples];
        laneSin = new float[4 * samples];
        laneCos = new float[4 * samples];
        for (int s = 0; s < samples; s++) {
            float xs = (s / 2f - (cols - 1) / 2f) * PITCH_DP, xn = (xs + halfWidth) / (2 * halfWidth);
            x[s] = xs;
            own[s] = Math.abs(xs);
            delay[s] = Math.min(own[s] / TRAVEL / STEP, HISTORY - 2);
            ends[s] = Math.min(smoothstep(-halfWidth + 2.5f, -halfWidth + 18, xs), smoothstep(-halfWidth + 2.5f, -halfWidth + 18, -xs));
            reach[s] = 1 - .48f * smoothstep(26, Math.max(27, halfWidth), own[s]);
            helixSin[s] = (float) Math.sin(TAU * cycles * xn);
            helixCos[s] = (float) Math.cos(TAU * cycles * xn);
            for (int k = 0; k < 4; k++) {
                laneSin[k * samples + s] = (float) Math.sin(TAU * FREQS[k] * xn);
                laneCos[k * samples + s] = (float) Math.cos(TAU * FREQS[k] * xn);
            }
        }
        ys = new float[2 * samples];
        bright = new float[2 * samples];
        tails = new float[2 * dots];
        bucket = new byte[dots];
        points = new float[2 * dots];
    }

    float level() { return level; }

    float envelope() { return envelope; }

    float cool() { return clamp01(springs[COOL]); }

    /** How far the pause has spread: 0 none of the field, 1 all of it. */
    float paused() { return clamp01(springs[PAUSE]); }

    private boolean held() { return stage >= PAUSED; }

    /** Held with only its slow breath left to draw. */
    boolean settled() { return held() && paused() > .99f && (stage == PAUSED || asked > 1); }

    /**
     * hex's DotScopeAutoLevel for one step: `db` (dBFS) to 0..1 between the
     * room's level and the recent peak, which rises in 0.04 s and falls in 3 s.
     */
    float autoLevel(float db) {
        db = db > -120 ? db : -120; // NaN too
        room += (db - room) * (db < room ? K_ROOM_FALL : K_ROOM_RISE);
        float floor = Math.max(room, NOISE_FLOOR), lowest = floor + 16;
        peak += db > peak ? (db - peak) * K_ATTACK : (lowest - peak) * K_PEAK_FALL;
        peak = Math.max(peak, lowest);
        float low = Math.max(floor + 5, peak - 24);
        return clamp01((db - low) / Math.max(peak - low, 1));
    }

    /**
     * Moves the scope on by `dt` seconds in `next` stage at `db`, then
     * computes the frame. `still` (reduced motion): nothing travels or
     * breathes; the level still shows.
     */
    void advance(float dt, int next, float db, boolean still) {
        stage = next;
        if (still) {
            // This may be the only frame for the new stage, even mid-fade.
            enter = 1;
            if (tails != null) java.util.Arrays.fill(tails, 0);
            springs[COOL] = stage == PROCESSING ? 1 : 0;
            springs[PAUSE] = held() ? 1 : 0;
            springs[HUSH] = stage == UNHEARD ? 1 : 0;
            springs[COOL + 1] = springs[PAUSE + 1] = springs[HUSH + 1] = 0;
        }
        pending += Math.min(.25f, Math.max(0, dt));
        float stepped = 0;
        while (pending >= STEP) {
            pending -= STEP;
            step(db, still);
            stepped += STEP;
        }
        if (cols > 0) frame(stepped, still);
    }

    private void step(float db, boolean still) {
        boolean recording = stage == RECORDING;
        level = recording ? autoLevel(db) : 0;
        float input = Math.min(1, level * GAIN);
        envelope += (input - envelope) * (input > envelope ? K_ENV_RISE : K_ENV_FALL);
        spring(springs, AMP, envelope, AMP_OMEGA, STEP);
        float liveTarget = recording || held() ? 1 : stage == STARTING ? REST_LIVE : 0;
        live += (liveTarget - live) * (liveTarget > live ? K_LIVE_RISE : K_LIVE_FALL);
        dim += ((stage == STARTING ? 1 : 0) - dim) * K_DIM;
        spring(springs, COOL, stage == PROCESSING ? 1 : 0, FADE_OMEGA, STEP);
        spring(springs, PAUSE, held() ? 1 : 0, PAUSE_OMEGA, STEP);
        spring(springs, HUSH, stage == UNHEARD ? 1 : 0, PAUSE_OMEGA, STEP);
        if (!held()) {
            history[head] = Math.max(0, springs[AMP]) * live;
            head = (head + 1) % HISTORY;
        }
        if (still) return;
        enter += STEP;
        asked = stage == UNHEARD ? asked + STEP : 0;
        time = (time + STEP) % (BREATH * 64);
        float pace = STEP * TAU * (1 - paused()), go = (.6f + 1.1f * Math.min(1, envelope * 1.6f)) * pace;
        for (int k = 0; k < 8; k++) phases[k] = (phases[k] + SPEEDS[k & 3] * go) % TAU;
        float turn = stage == PROCESSING ? .9f : .14f + .3f * envelope;
        carrier = (carrier + turn * pace) % TAU;
        // The braid comes to rest crossing in the middle, so both sides of the mark match.
        if (held()) carrier += (float) Math.IEEEremainder(crossing - carrier, Math.PI) * K_HALT;
        if (stage == PROCESSING) flow = (flow + STEP * flowSpacing / 1.1f) % flowSpacing;
    }

    /** The amplitude `steps` (240 Hz) ago. */
    private float past(float steps) {
        int i = (int) steps;
        float k = steps - i;
        int a = (head + 2 * HISTORY - 1 - i) % HISTORY, b = (a + HISTORY - 1) % HISTORY;
        return history[a] * (1 - k) + history[b] * k;
    }

    private void frame(float elapsed, boolean still) {
        float mid = (rows - 1) / 2f, half = Math.max(.01f, mid - .55f), cool = cool(), paused = paused(), hush = clamp01(springs[HUSH]);
        float breath = still ? .5f : .5f + .5f * (float) Math.sin(time * TAU / BREATH);
        float rest = (.55f + .35f * breath) * (.35f + .65f * live) * (1 - .72f * dim)
                * (1 + 1.6f * cool) + paused * half * (.4f + .15f * breath);
        rest *= 1 - hush;
        // The paused colour's edge (dp from the middle), bright while it moves.
        float edge = paused * (halfWidth + 24) - 4, crest = 4.4f * paused * (1 - paused);
        float startDim = 1 - .55f * dim;
        float reveal = (halfWidth + 14) * (.5f - .5f * (float) Math.cos(Math.PI * Math.min(1, enter / .42f)));
        float cosC = (float) Math.cos(carrier), sinC = (float) Math.sin(carrier);
        for (int t = 0; t < 2; t++) {
            for (int k = 0; k < 4; k++) {
                laneC[k] = (float) Math.cos(phases[t * 4 + k]) * WEIGHTS[k];
                laneS[k] = (float) Math.sin(phases[t * 4 + k]) * WEIGHTS[k];
            }
            float sign = t == 0 ? 1 : -1, gain = t == 0 ? 1 : .85f;
            for (int s = 0; s < samples; s++) {
                float open = 1 - smoothstep(Math.max(0, reveal - 14), Math.max(.001f, reveal), own[s]);
                float a = past(delay[s]) * gain * (1 - hush), spread = 0;
                for (int k = 0; k < 4; k++) spread += laneSin[k * samples + s] * laneC[k] - laneCos[k * samples + s] * laneS[k];
                float helix = (rest + half * .55f * a * reach[s]) * (helixSin[s] * cosC - helixCos[s] * sinC);
                float y = half * (float) Math.tanh((helix + half * .72f * a * spread * reach[s]) / half) * ends[s] * open;
                ys[t * samples + s] = mid - sign * y;
                float light = 0;
                if (cool > .001f) {
                    float d = ((x[s] - flow + flowSpacing / 2) % flowSpacing + flowSpacing) % flowSpacing - flowSpacing / 2;
                    light = .9f * cool * (float) Math.exp(-(d / 8.5f) * (d / 8.5f));
                }
                float ahead = (own[s] - edge) / 7, mark = 1 - paused * (1 - smoothstep(13, 24, own[s]));
                light += crest * (float) Math.exp(-ahead * ahead) + paused * (.32f + .2f * breath);
                bright[t * samples + s] = ((.3f + .7f * Math.min(1, a * 1.8f)) * (.45f + .55f * ends[s]) * startDim + light) * open * mark;
            }
        }
        float keep = (float) Math.exp(-elapsed / PHOSPHOR), presence = .5f + .5f * Math.max(live, cool);
        java.util.Arrays.fill(count, 0);
        int dots = cols * rows;
        float bar = (mid - .5f) * smoothstep(0, .6f, paused);
        // Three swings, dying out within a second.
        int shake = Math.round(4 * (float) (Math.sin(asked * TAU * 3.2) * Math.exp(-asked / .3)) * smoothstep(0, .12f, asked));
        int left = (cols - QUESTION[0].length() + 1) / 2 + shake, top = (rows - QUESTION.length) / 2;
        for (int i = 0; i < cols; i++) {
            // The mark: two bars, two dots wide, for an odd or even number of columns.
            float beside = Math.abs(i - (cols - 1) / 2f);
            boolean inBar = beside > 1.4f && beside < 3.1f;
            for (int j = 0; j < rows; j++) {
                int n = j * cols + i;
                float l0 = light(0, i, j, n, keep), l1 = light(1, i, j, n + dots, keep);
                float power = 1 - (1 - Math.min(1, l0)) * (1 - Math.min(1, l1));
                if (inBar) power = Math.max(power, clamp01(bar - Math.abs(j - mid) + .5f) * (paused - hush));
                if (hush > 0 && asks(i - left, j - top)) power = Math.max(power, hush);
                float floor = floorRow[j] * presence;
                float alpha = floor + (FULL - floor) * CURVE[(int) (power * LUT)];
                int b = (int) (alpha * window[i] * (LEVELS - 1) + .5f) + (fromMiddle[n] < edge ? LEVELS : 0);
                bucket[n] = (byte) b;
                count[b]++;
            }
        }
        for (int b = 1; b < 2 * LEVELS; b++) start[b] = start[b - 1] + count[b - 1];
        System.arraycopy(start, 0, cursor, 0, 2 * LEVELS);
        for (int n = 0; n < dots; n++) {
            int at = cursor[bucket[n]]++ * 2;
            points[at] = dotX[n % cols];
            points[at + 1] = dotY[n / cols];
        }
    }

    private static boolean asks(int i, int j) {
        return j >= 0 && j < QUESTION.length && i >= 0 && i < QUESTION[j].length() && QUESTION[j].charAt(i) == '#';
    }

    /** Trace `t`'s light on dot (`i`, `j`): now, or its fading phosphor at `tail`. */
    private float light(int t, int i, int j, int tail, float keep) {
        int base = t * samples, s = 2 * i;
        float a = ys[base + Math.max(0, s - 1)], b = ys[base + s], c = ys[base + Math.min(samples - 1, s + 1)];
        float lo = Math.min(a, Math.min(b, c)), hi = Math.max(a, Math.max(b, c));
        float d = j < lo ? lo - j : j > hi ? j - hi : 0, slope = c - a;
        float brightness = bright[base + s] * (.45f + .55f / (float) Math.sqrt(1 + .22f * slope * slope));
        int at = Math.min(LUT - 1, (int) (d * LUT_SCALE));
        float core = CORE[at] * brightness;
        tails[tail] = Math.max(tails[tail] * keep, core);
        return Math.max(GLOW[at] * brightness, .55f * tails[tail]);
    }
}
