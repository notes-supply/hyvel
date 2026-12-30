package supply.notes.hyvel;

import java.io.File;
import java.nio.file.Files;
import java.util.concurrent.atomic.AtomicBoolean;

class CheckPatch {
    public static void main(String[] args) throws Exception {
        File apk = new File(args[0]), result = new File(args[1]);
        for (int i = 2; i < args.length; i += 2) {
            Patch.apply(args[i].isEmpty() ? null : args[i], new File(args[i + 1]), result, apk.length(), new AtomicBoolean());
            if (Files.mismatch(apk.toPath(), result.toPath()) != -1) throw new IllegalStateException(args[i + 1]);
        }
    }
}
