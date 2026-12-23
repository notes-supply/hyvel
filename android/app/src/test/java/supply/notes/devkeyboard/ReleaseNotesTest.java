package supply.notes.devkeyboard;

import static org.junit.Assert.*;

import java.util.ArrayList;
import java.util.List;
import org.junit.Test;

public class ReleaseNotesTest {
    @Test public void skipsCommentsAndInstallationUntilTheNextSection() {
        String text = ReleaseNotes.clean("<!-- hidden\nheader -->## News\r\n\r\nOne<!-- signed -->.\r\n\r\n"
                + "- Two\n- Three\n## Install\nDownload\n### Step\nTap\n## More\nFour<!-- unfinished");
        var blocks = new ArrayList<String>();
        ReleaseNotes.blocks(text, (heading, part) -> blocks.add((heading ? "H " : "P ") + part));
        assertEquals(List.of("H News", "P One.\n\n• Two\n• Three", "H More", "P Four"), blocks);
    }

    @Test public void preferenceTextPreservesEmojiAndReplacesInvalidXml() {
        assertEquals("Olá 👋�!�", ReleaseNotes.clean("Olá 👋\u0000!\ud800"));
    }

    @Test public void onlyBoldAndCodeBecomeStyles() {
        String literal = "<img src='x'> [link](intent://x) ![image](https://x) https://x";
        var parts = new ArrayList<String>();
        ReleaseNotes.inline("**Tap** `**word**` " + literal, (text, style) -> parts.add(style + text));
        assertEquals(List.of("BOLDTap", "PLAIN ", "CODE**word**", "PLAIN " + literal), parts);
    }
}
