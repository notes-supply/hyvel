package supply.notes.devkeyboard;

import org.junit.Test;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;

import static org.junit.Assert.*;

public class GifSearchTest {
    @Test public void searchWorksOfflineAndEveryResultIsABundledAnimation() throws Exception {
        assertTrue(GifSearch.local("NOT IN ANY TAG").isEmpty());
        assertEquals("Thanks", GifSearch.local("thank YOU").get(0).title());
        assertEquals("Thanks", GifSearch.local("ty").get(0).title());
        assertEquals("Yes", GifSearch.local("yes").get(0).title());
        assertEquals("Laugh", GifSearch.local("😂").get(0).title());
        assertEquals("Party", GifSearch.local("fiest").get(0).title());
        assertEquals("Love", GifSearch.local("  hjärta ").get(0).title());
        var pack = GifSearch.local("");
        assertFalse(pack.isEmpty());
        for (var entry : pack) {
            assertTrue(entry.local());
            var file = Path.of("src/main/assets", entry.full());
            byte[] bytes = Files.readAllBytes(file);
            assertTrue(bytes.length <= 1 << 20);
            GifSearch.validate(bytes, 512);
            assertTrue(new String(bytes, java.nio.charset.StandardCharsets.ISO_8859_1).contains("NETSCAPE2.0"));
        }
    }

    private static final String RESPONSE = """
            {"data":[{"title":"Wave","url":"https://giphy.com/gifs/test","images":{
              "fixed_height_small":{"url":"https://media3.giphy.com/media/id/small.gif?q=1&b=2"},
              "downsized":{"url":"https://media.giphy.com/media/id/giphy.gif"}}}]}
            """;

    @Test public void delayedReceiversCanReopenEverySelectionFromTheGrantAlone() throws Exception {
        var tokens = new ArrayList<String>();
        for (var item : GifSearch.local("")) {
            long size = Files.size(Path.of("src/main/assets", item.full()));
            tokens.add(new GifProvider.Transfer(item.full(), Math.toIntExact(size)).token());
        }
        for (int pass = 0; pass < 2; pass++) {
            int i = 0;
            for (var item : GifSearch.local("")) {
                var transfer = GifProvider.Transfer.parse(tokens.get(i++));
                assertEquals(item.full(), transfer.source());
                assertEquals(Files.size(Path.of("src/main/assets", transfer.source())), transfer.length());
            }
        }
        var remote = GifSearch.parse(RESPONSE).get(0).full() + "?x=a%2Fb&y=c+d";
        assertEquals(remote, GifProvider.Transfer.parse(new GifProvider.Transfer(remote, 4096).token()).source());
    }

    @Test public void aGrantCannotSelectAnotherAssetOrTheSearchEndpoint() {
        for (String source : new String[]{"gifs/../other.gif", "emoji.tsv", GifSearch.API,
                "https://media.giphy.com.example.org/test.gif", "file:///test.gif"}) {
            String token = new GifProvider.Transfer(source, 4096).token();
            assertThrows(IOException.class, () -> GifProvider.Transfer.parse(token));
        }
        for (String token : new String[]{"", ".bad", "14.%", new GifProvider.Transfer("gifs/hi.gif", -1).token(),
                new GifProvider.Transfer("gifs/hi.gif", GifSearch.MAX_BYTES + 1).token()})
            assertThrows(IOException.class, () -> GifProvider.Transfer.parse(token));
    }

    @Test public void onlineQueryIsEncodedAndResultsKeepTheirProviderLinks() throws Exception {
        String request = GifSearch.url(" vän &rating=r  ", "test+key", 24);
        assertTrue(request.startsWith("https://api.giphy.com/v1/gifs/search?rating=pg&"));
        assertTrue(request.contains("&offset=24&q=v%C3%A4n+%26rating%3Dr&api_key=test%2Bkey"));
        var item = GifSearch.parse(RESPONSE).get(0);
        assertFalse(item.local());
        assertEquals("https://media3.giphy.com/media/id/small.gif?q=1&b=2", item.preview());
        assertEquals("https://giphy.com/gifs/test", item.link());
        assertTrue(GifSearch.parse("{\"data\":[]}").isEmpty());
    }

    @Test public void aMissingRenditionDoesNotLoseTheRestOfThePage() throws Exception {
        String page = """
                {"data":[
                  {"url":"https://giphy.com/gifs/a","images":{
                    "fixed_height_small":{"url":"https://media3.giphy.com/a.gif"},
                    "downsized":{"url":""},
                    "fixed_height":{"url":"https://media3.giphy.com/a200.gif?v=2"}}},
                  {"url":"https://giphy.com/gifs/b","images":{
                    "fixed_width_small":{"url":"https://media.giphy.com/b.gif"}}}
                ]}
                """;
        var matches = GifSearch.parse(page);
        assertEquals(2, matches.size());
        assertEquals("https://media3.giphy.com/a200.gif?v=2", matches.get(0).full());
        assertEquals("https://media.giphy.com/b.gif", matches.get(1).full());
        assertThrows(IOException.class, () -> GifSearch.parse(page.replace("media3.giphy.com/a200", "example.com/a200")));
    }

    @Test public void unexpectedDestinationsAndOversizedDecodesAreRejected() {
        for (String bad : new String[]{"http://media.giphy.com", "https://media.giphy.com.example.org",
                "https://media.giphy.com@evil.example", "file:///data", "https://media.giphy.com:9000"}) {
            assertThrows(IOException.class, () -> GifSearch.parse(RESPONSE.replace("https://media.giphy.com", bad)));
        }
        assertThrows(IOException.class, () -> GifSearch.parse(RESPONSE.replace("https://giphy.com", "https://example.com")));
        assertThrows(IOException.class, () -> GifSearch.validate(new byte[24], 512));
        assertThrows(IOException.class, () -> GifSearch.validate("GIF89aHugeSize".getBytes(), 512));
    }

    @Test public void insertOnlyIntoAnEditorAcceptingGifImages() {
        assertFalse(GifPanel.accepts(null));
        assertFalse(GifPanel.accepts(new String[]{"image/webp", "image/jpeg", null}));
        assertTrue(GifPanel.accepts(new String[]{"image/png", "image/gif"}));
        assertTrue(GifPanel.accepts(new String[]{"image/*"}));
        assertTrue(GifPanel.accepts(new String[]{"*/*"}));
    }
}
