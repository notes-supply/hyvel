import java.io.PrintWriter;
import java.util.HashSet;

import org.junit.runner.Description;
import org.junit.runner.JUnitCore;
import org.junit.runner.Request;
import org.junit.runner.Runner;
import org.junit.runner.manipulation.Filter;
import org.junit.runner.notification.RunListener;

public final class Run {
    public static void main(String[] args) {
        try {
            System.exit(run(args) ? 0 : 1);
        } catch (Throwable error) {
            error.printStackTrace();
            System.exit(1);
        }
    }

    private static boolean run(String[] args) throws Exception {
        int index = Integer.parseInt(args[0]), count = Integer.parseInt(args[1]);
        Class<?>[] classes = new Class<?>[args.length - 2];
        for (int i = 0; i < classes.length; i++)
            classes[i] = Class.forName("supply.notes.hyvel." + args[i + 2], false, Run.class.getClassLoader());
        Request request = count == 1 ? Request.classes(classes) : part(Request.aClass(classes[0]).getRunner(), index, count);
        JUnitCore core = new JUnitCore();
        try (PrintWriter names = new PrintWriter(System.getProperty("names"))) {
            core.addListener(new RunListener() {
                @Override public void testStarted(Description test) {
                    names.println(test.getTestClass().getSimpleName() + "." + test.getMethodName());
                }
            });
            var result = core.run(request);
            for (var failure : result.getFailures()) {
                System.err.println(failure);
                System.err.print(failure.getTrace());
            }
            if (result.getRunCount() == 0) System.err.println("No tests ran");
            return result.wasSuccessful() && result.getRunCount() != 0 && !names.checkError();
        }
    }

    private static Request part(Runner runner, int index, int count) {
        var tests = runner.getDescription().getChildren();
        var selected = new HashSet<Description>();
        for (int i = 0; i < tests.size(); i++) {
            int worker = (i / count) % 2 == 0 ? i % count : count - 1 - i % count;
            if (worker == index) selected.add(tests.get(i));
        }
        return Request.runner(runner).filterWith(new Filter() {
            @Override public boolean shouldRun(Description test) { return selected.contains(test); }
            @Override public String describe() { return "part " + (index + 1) + " of " + count; }
        });
    }
}
