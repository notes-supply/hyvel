package supply.notes.hyvel;

import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.Test;

public final class Compile {
    @Test public void compiled() throws Exception {
        Files.writeString(Path.of("runtime"), System.getProperty("java.library.path"));
    }
}
