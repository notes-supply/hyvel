package supply.notes.devkeyboard;

import androidx.recyclerview.widget.ListUpdateCallback;

import org.junit.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

import static org.junit.Assert.*;

public class GifPanelTest {
    /** Anything reported as removed, inserted or changed is decoded and restarted. */
    @Test public void typingLeavesEveryReactionThatStillMatchesAlone() {
        List<GifSearch.Item> before = List.of();
        for (String query : new String[]{"", "l", "la", "laugh", "la", "party", "hjärta", ""}) {
            List<GifSearch.Item> after = GifSearch.local(query), kept = new ArrayList<>(before);
            GifPanel.changes(before, after).dispatchUpdatesTo(new ListUpdateCallback() {
                @Override public void onInserted(int at, int count) { kept.addAll(at, Collections.nCopies(count, null)); }
                @Override public void onRemoved(int at, int count) { kept.subList(at, at + count).clear(); }
                @Override public void onMoved(int from, int to) { fail(query); }
                @Override public void onChanged(int at, int count, Object payload) { fail(query); }
            });
            assertEquals(query, after.size(), kept.size());
            for (int i = 0; i < after.size(); i++)
                assertEquals(query, before.contains(after.get(i)) ? after.get(i) : null, kept.get(i));
            before = after;
        }
    }

    /** The preview shows and offers the thumbnail as is, so decoding must not have shrunk it. */
    @Test public void aBundledThumbnailIsTheWholeImage() throws Exception {
        for (var item : GifSearch.local("")) {
            assertEquals(item.full(), item.preview());
            GifSearch.validate(Files.readAllBytes(Path.of("src/main/assets", item.full())), 240);
        }
    }
}
