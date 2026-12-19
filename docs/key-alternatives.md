# Layouts, hold menus and the space bar

Open **Layout** and choose a **Letter layout**. Use **Follow typing
language** to change rows with the globe. Your typing languages stay
the same. Accents and shortcuts move with their letters, even when you
split the keyboard. If you hide the number row, hold a top-row key for
its digit.

Period and Enter share the bottom-right corner equally. Enter stays in
the same place on the symbol pages and number pad. On the text editing
page, Clipboard takes the place of period.

On the symbols page, tap **123** to open the number pad. To type one
digit and return to symbols, slide from **123** to the digit and lift.

## Foldables and tablets

On a wide display, each thumb gets its own space bar. Drag either one to
move the cursor. Shift stays above the symbol switch and Backspace stays
above Enter. Comma and period stay on the bottom row.

Open **Settings → Layout** and turn off **Split on wide screens** for one
continuous keyboard. Use **Try keys** to try both arrangements.

On QWERTY, you can type G and V with either thumb. These were the two
letters without a clear preference for the nearer thumb in a
[study of two-thumb phone typing](https://www.mdpi.com/2076-3417/13/22/12417).
[Gboard on the Galaxy Fold](https://9to5google.com/2022/06/30/gboard-split-keyboard/)
also shares these two letters. Hyvel splits its own rows after applying
your letter layout. Both copies keep the same hold menu and shortcuts.

The keyboard needs 600 dp of space across, even if it spans two apps. The
cover screen stays full width when turned sideways. Folding the phone or
switching layouts keeps the word you're typing and cancels held keys.

When upgrading from builds before 100, wide screens start in split mode.
Earlier builds saved the same value for full width and the untouched default.

## Symbol shortcuts

1. Open **Symbol shortcuts** in **Layout**.
2. Under **Edit layer**, choose **Letter holds**. Tap Q, choose `=>` and
   tap **Save**.
3. Tap **Try keys**. Tap Q for the letter, then hold Q and lift for `=>`.
   Drag to another entry before lifting to choose it instead. **Hide keys**
   clears the test text.

Use one to three ASCII punctuation marks, such as `->`, `::` or `&&`.
On **Symbols** and **More symbols**, tap for the shortcut and hold for
the original symbol. The other menu entries stay available.

Tap a key and choose **Reset** to undo one change. **Reset all shortcuts**
restores all three layers and keeps your letter layout.

## Key feel

Choose a vibration style or turn vibration off. The phone controls
strength for **Phone default**. Hyvel's three styles have a strength
slider. You can adjust release ticks, gesture feedback, key sounds and
hold delay separately.

Hold Backspace to delete letters. Short words no longer interrupt the
repeat. By default, Hyvel deletes 20 letters per second. After two seconds
it finishes the current word, gives you an extra 150 ms to lift, then
deletes three words per second.

- **Letter speed** and **Word speed** work independently.
- **Switch to whole words** sets the earliest switch. Choose 1, 1.5, 2,
  3 or 4 seconds, or **Never** to keep deleting letters.
- **Extra pause before first word** adds up to 500 ms at the switch.
  Choose **None** to continue on the next repeat.

You can always slide left on Backspace to select words and lift to delete
them. Test your settings in **Try keys**.

## Sources

`crates/core/src/layouts.rs` defines the built-in menus. The corner hint
shows the first entry, which Hyvel selects when the menu opens.

- Hex Android's `KeyboardLetters.kt` at `6019293e` supplies the compact
  QWERTZ, QWERTY with Ñ and AZERTY letter rows.
- Colemak and Dvorak use LatinIME's `rowkeys_colemak*.xml`,
  `rowkeys_dvorak*.xml` and `keys_dvorak_123.xml` at the revision below.
  Dvorak follows the full US order with dedicated Q and Z keys.
- [xkeyboard-config 2.49](https://gitlab.freedesktop.org/xkeyboard-config/xkeyboard-config/-/blob/xkeyboard-config-2.49/symbols/us)
  lists the letter order in `us(dvorak)` and OJ Bucao's `us(workman)`.
  Hyvel defines the key sizes, positions and split rows. See the
  [xkeyboard-config licence](../licenses/xkeyboard-config.txt).
- **AOSP LatinIME** (Apache-2.0),
  `platform/packages/inputmethods/LatinIME` at
  `127336e9f29d69607eab55982324b210279ae8c5`:
  `tools/make-keyboard-text/res/values/donottranslate-more-keys.xml` (symbol,
  digit, quote, bracket, currency and punctuation families),
  `tools/make-keyboard-text/res/values-en/donottranslate-more-keys.xml`
  (English accents), `values-sv/` (Swedish å ö ä keys),
  `java/res/xml/rowkeys_symbols*.xml`, `rowkeys_symbols_shift*.xml` and
  `row_symbols_shift4.xml` (the two symbol pages), `key_comma.xml` (Settings
  on the comma), and `java/src/com/android/inputmethod/keyboard/MoreKeysKeyboard.java`
  with `config_max_more_keys_column` (the menu arrangement, below).
- **hex** (MIT), `github.com/anomalyco/hex` at `b174c41f`,
  `android/app/src/main/java/ly/anoma/hex/keyboard/`: `LetterFeedback.kt`
  (`letterSymbols`, `topRowSymbols`: the quick symbol on each letter, and the
  digit replacing it on the top row; `swiftKeySymbols`: `m` → `/`, after `m`'s
  `?`; `symbolHolds`: `#` → `№`, `?` → `¿ ‽`,
  `.` → `…`; `periodHolds`: three rows of six), `KeyboardLetters.kt` (the order
  of the `?123` page's second row) and `KeyPads.kt` (the keypad's operators
  `+ - * / ( )` beside the digits).

Hyvel maps editing actions to their usual shortcuts. Hold A for Select
all, Z for Undo, Y for Redo, X for Cut, C for Copy or V for Paste, then
slide to the action. Each digit's menu starts with its shifted US QWERTY
symbol.

## Default QWERTY menus in selection order

| Key | Entries |
|---|---|
| `1`…`0` (number row and keypad) | `1`: ! ¡ ¹ ½ ⅓ ¼ ⅛ · `2`: @ ² ⅔ · `3`: # № ³ ¾ ⅜ · `4`: $ ¢ £ € ¥ ₱ ⁴ · `5`: % ‰ ⅝ · `6`: ^ ↑ ↓ ← → · `7`: & ⅞ · `8`: * † ‡ ★ · `9`: ( < { [ · `0`: ) > } ] ⁿ ∅ |
| `q w e r t y u i o p` | `%` · `\` · `\|` é è ê ë ē · `=` · `[` · `]` Redo · `<` ú û ü ù ū · `>` í î ï ī ì · `{` ó ô ö ò œ ø ō õ · `}` å |
| `a s d f g h j k l` | `@` Select all à á â ä æ ã å ā · `#` ß · `$` · `_` · `&` · `-` · `+` · `(` ö · `)` ä |
| `z x c v b n m` | `*` Undo · `"` Cut · `'` Copy ç · `:` Paste · `;` · `!` ñ · `?` / |
| `,` / `.` | Settings · … , ? ! # ) ( / ; ' @ : - " + % & (three rows of six) |
| symbols | the number row's digits and families · top row (with the number row): `%` ‰ · `=` ≠ ≈ ∞ · `<` ‹ ≤ « · `>` › ≥ » · `#` № · `$` ¢ £ € ¥ ₱ · `-` _ – — · · `+` ± · `(` < { [ · `)` > } ] · `*` † ‡ ★ · `"` „ “ ” « » · `'` ‚ ‘ ’ ‹ › · `!` ¡ · `?` ¿ ‽ · `.` … |
| more symbols | `•` ♪ ♥ ♠ ♦ ♣ · `π` Π · `¶` § · `^` ↑ ↓ ← → · `°` ′ ″ · `=` ≠ ≈ ∞ · `<` ‹ ≤ « · `>` › ≥ » · `.` … |
| keypad | `* / ( )` on one key; with the number row, a first row of `(` `)` `/` `:` |

Enter has no hold menu. The emoji key opens the picker. Commands appear
as icons. Shift capitalises text entries. Hiding the number row replaces
the first hold on each top-row letter with a digit. The remaining entries
keep their order.

Tap a number-row key for a digit. Tap or hold Shift first for the
corresponding US QWERTY symbol. Caps Lock keeps digits. Ctrl and Alt
send digit key events. Digits on the symbol pages and keypad stay digits.

For Swedish on QWERTY, hold A for `å` or `ä` and O for `ö`. Near the right
edge, hold P for `å`, K for `ö` or L for `ä`. These positions approximate
LatinIME's Swedish layout. Shift gives `Å Ö Ä`.

`layout::popup_geometry` follows LatinIME's `MoreKeysKeyboard`.
Menus have up to five columns, or six for the period. The first entry
sits above the key. Each row fills outwards, alternating right and left
where space allows. Rows stack upwards. A partial top row shifts half a
cell left if its odd or even column count differs from the row below.
Hit testing uses the same cells.

## Space bar

Tap or hold the space bar without moving to type a space. To move the
cursor, hold and drag sideways. You can reverse direction without
lifting. A drag finishes the current word and sends arrow keys to the
editor. Lifting after a drag inserts nothing.

The first cursor step requires both 180 ms of contact and 17 dp of
sideways movement. At the default speed, each additional 12.6 dp moves
one more character. **Space bar cursor speed** in **Key feel** changes
the distance between steps. It leaves the initial thresholds alone.

After moving the cursor into a word, tap Shift once and then Space to
select it. This works after a drag or an arrow or word move once the
editor reports the new cursor position. Android also reports moves made
by the app without identifying their source. Typing or opening another
field resets the shortcut. Holding or locking Shift still types a space.
Ctrl and Alt keep their usual shortcuts.

If Hyvel cannot read the word, it shows a notice and leaves the text
alone. You can reach the navigation keys through **Text editing** in
the toolbar or the space bar's accessibility actions.
