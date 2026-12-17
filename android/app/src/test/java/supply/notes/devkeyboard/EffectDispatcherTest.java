package supply.notes.devkeyboard;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertTrue;

import org.json.JSONArray;
import org.json.JSONObject;
import org.junit.Test;

import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.InvocationHandler;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;
import java.util.TreeSet;

/**
 * The Rust-to-Java effect protocol: every effect in the golden file
 * generated from the Rust enum reaches its handler, edits are batched once,
 * guarded rejections are reported after the batch, a bad effect never drops
 * the rest, and a dictation insertion learns whether its edits landed.
 */
public class EffectDispatcherTest {
    /**
     * The service and its editor, recording each call as "op" or "op:arg/arg"
     * (the method name in the protocol's snake case).
     */
    static final class Recorder implements InvocationHandler {
        final List<String> calls = new ArrayList<>();
        boolean hasEditor = true;
        boolean guardedOk = true;
        boolean commitOk = true;
        final Object proxy = Proxy.newProxyInstance(Recorder.class.getClassLoader(),
                new Class<?>[] {EffectDispatcher.Target.class, EffectDispatcher.Editor.class}, this);

        List<String> apply(String json) {
            EffectDispatcher.apply(json, (EffectDispatcher.Target) proxy);
            return calls;
        }

        @Override public Object invoke(Object self, Method m, Object[] args) {
            String name = m.getName();
            if (m.getDeclaringClass() == Object.class) {
                return name.equals("equals") ? self == args[0] : name.equals("hashCode") ? 0 : "Recorder";
            }
            if (name.equals("editor")) return hasEditor ? proxy : null;
            boolean commit = name.equals("commit");
            String op = commit ? "commit_text" : name.replaceAll("([A-Z])", "_$1").toLowerCase(Locale.ROOT);
            StringBuilder call = new StringBuilder(op);
            if (!op.equals("malformed") && args != null) {
                for (int i = 0; i < args.length; i++) {
                    Object a = args[i] instanceof JSONArray ? ((JSONArray) args[i]).length() : args[i];
                    call.append(i == 0 ? ":" : "/").append(a);
                }
            }
            calls.add(call.toString());
            if (m.getReturnType() != boolean.class) return null;
            return commit ? commitOk : guardedOk;
        }
    }

    private static String resource(String name) throws IOException {
        try (InputStream in = EffectDispatcherTest.class.getResourceAsStream(name)) {
            return new String(in.readAllBytes(), StandardCharsets.UTF_8);
        }
    }

    /** The adapter handles exactly the effects the Rust enum declares, each reaching its handler. */
    @Test
    public void everyGoldenEffectReachesItsHandler() throws Exception {
        JSONObject golden = new JSONObject(resource("/effect-protocol.json"));
        assertEquals(NativeCore.PROTOCOL_VERSION, golden.getInt("protocol"));
        JSONArray samples = golden.getJSONArray("samples");
        Set<String> ops = new TreeSet<>();
        List<String> missing = new ArrayList<>();
        for (int i = 0; i < samples.length(); i++) {
            JSONObject e = samples.getJSONObject(i);
            String op = e.getString("op");
            ops.add(op);
            List<String> calls = new Recorder().apply(new JSONArray().put(e).toString());
            boolean hit = calls.stream().anyMatch(c -> c.equals(op) || c.startsWith(op + ":") || c.startsWith("voice:" + op + "/"));
            if (!hit || calls.stream().anyMatch(c -> c.startsWith("unknown") || c.equals("malformed"))) {
                missing.add(op + " → " + calls);
            }
        }
        assertTrue("effects not dispatched to a handler: " + missing, missing.isEmpty());
        Set<String> handled = new TreeSet<>(EffectDispatcher.EDIT_OPS);
        handled.addAll(EffectDispatcher.HOST_OPS);
        assertEquals(ops, handled);
        assertTrue(EffectDispatcher.keyCode("left") != 0 && EffectDispatcher.keyCode("char:a") != 0);
    }

    @Test
    public void editsShareOneBatchAndRedrawsRunOnceAfterIt() {
        assertEquals(List.of("begin", "set_composing:a", "commit_text:ab ", "end", "redraw:true", "read_context"),
                new Recorder().apply("[{\"op\":\"redraw\",\"layout\":false},{\"op\":\"set_composing\",\"text\":\"a\"},"
                        + "{\"op\":\"redraw\",\"layout\":true},{\"op\":\"commit_text\",\"text\":\"ab \"},"
                        + "{\"op\":\"read_context\"}]"));
    }

    @Test
    public void aRejectedGuardedEditIsReportedOnceAfterTheBatch() {
        Recorder r = new Recorder();
        r.guardedOk = false;
        assertEquals(List.of("begin", "replace_before:the /teh ", "end", "guarded_edit_rejected"),
                r.apply("[{\"op\":\"replace_before\",\"expect\":\"the \",\"text\":\"teh \"},"
                        + "{\"op\":\"set_composing\",\"text\":\"y\"},{\"op\":\"read_context\"}]"));
    }

    @Test
    public void aBadEffectDoesNotDropTheRestOfTheBatch() {
        List<String> calls = new Recorder().apply(
                "[{\"op\":\"delete_before\"},{\"op\":\"schedule_timer\",\"token\":7,\"delay_ms\":300}]");
        assertTrue(calls.toString(), calls.contains("malformed"));
        assertTrue(calls.toString(), calls.contains("schedule_timer:7/300"));
    }

    @Test
    public void everyIconTokenTheCoreUsesIsInTheCatalog() throws IOException {
        String[] tokens = resource("/icon-tokens.txt").trim().split("\n");
        List<String> missing = new ArrayList<>();
        for (String t : tokens) if (!Icons.has(t.trim())) missing.add(t);
        assertTrue("icon tokens without a glyph: " + missing, missing.isEmpty());
        assertTrue(tokens.length > 20);
    }

    /** A dictation insertion learns whether its edits landed; a retry after a false "refused" inserts twice. */
    @Test
    public void shareOnlyAfterTheEditorAcceptsTheWholeBatch() {
        String batch = "[{\"op\":\"share_word\",\"word\":\"Quivora\",\"language\":\"en\"},"
                + "{\"op\":\"commit_text\",\"text\":\"Quivora \"}]";
        assertEquals(List.of("begin", "commit_text:Quivora ", "end", "share_word:Quivora/en"),
                new Recorder().apply(batch));
        Recorder refused = new Recorder();
        refused.commitOk = false;
        assertEquals(List.of("begin", "commit_text:Quivora ", "end"), refused.apply(batch));
    }

    @Test
    public void anInsertionCheckReportsWhetherEveryEditOfItsBatchWasApplied() {
        String check = "{\"op\":\"voice_insert_check\",\"ticket\":9}";
        String batch = "[{\"op\":\"commit_text\",\"text\":\" words\"}," + check + ",{\"op\":\"notice\",\"text\":\"n\"}]";
        List<String> calls = new Recorder().apply(batch);
        assertEquals(List.of("begin", "commit_text: words", "notice:n", "end"), calls.subList(0, 4));
        assertEquals("true", checked(calls));
        Recorder refused = new Recorder();
        refused.commitOk = false;
        assertEquals("false", checked(refused.apply(batch)));
        // A malformed non-edit effect does not make an applied commit look refused.
        assertEquals("true", checked(new Recorder().apply("[{\"op\":\"commit_text\",\"text\":\" words\"},{\"op\":\"schedule_timer\"}," + check + "]")));
    }

    /** The `applied` flag the insertion check of `calls` (the last call) was given. */
    private static String checked(List<String> calls) {
        String last = calls.get(calls.size() - 1);
        assertTrue(last, last.startsWith("voice:voice_insert_check/"));
        return last.substring(last.lastIndexOf('/') + 1);


    }
}
