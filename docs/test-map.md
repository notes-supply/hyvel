# Test map

What each test area protects, and where. Tests assert what a user, the
editor or the data export would notice; one row per contract. Which lane
runs what: [setup and checks](getting-started.md). Device behaviour
(rendering, touch feel, haptics, TalkBack, folding) is checked by hand on the
phone.

| Short name | Path |
|---|---|
| core tests | `crates/core/src/tests/` (index: `tests/mod.rs`) |
| typing core | `crates/core/src/typing/tests.rs` |
| core unit | `#[cfg(test)]` modules in `crates/core/src/*.rs` |
| JNI | `#[cfg(test)]` modules in `crates/android/src/` |
| JVM | `android/app/src/test/java/supply/notes/devkeyboard/` |

## Typing quality

| Protects | Tests |
|---|---|
| Sentence-level quality on held-out English and Swedish, missed spaces (none, or a bottom-row tap over the space bar), and hex's critical cases (`mise run typing:gate`, baseline `tests/data/typing_gate_baseline.tsv`) | `typing_gate::full_gate` (ignored; the gate), `gate_subset` (floors), `alignment_pairs_the_words_a_split_or_join_leaves` |
| Slips of common words fixed, real words the dictionary lacks kept (floors on the shipped models; never lowered) | `autocorrect::evaluation`, `words_typed_on_their_keys_are_kept_though_the_dictionary_lacks_them`, `an_action_key_submits_the_word_as_typed` |
| hex parity and bilingual behaviour of the typing core | typing core `tests.rs` (all) |
| What a space, closing mark, Enter and backspace do to the field; missing spaces; revisiting a skipped contraction after the next word; field kinds that never correct; mixed languages; the user's word rules; Caps Lock | `typing_core::*` |
| Next words, picks, staleness of results across threads, adoption of existing words, redo after adoption, language evidence | `contextual::*` |
| Correction undo, code fragments never corrected or learned, guarded undo/redo, picks, pasted text, learning only by repetition and never in private, password fields never read, private mode across a session reset, voice consent | `typing_features::*` |
| Learning from typing: adaptive touch's 400-tap/3-field floor, bounds and step, fallback after a grip change, only words that stood teach, persistence and clear; a word kept after its undone correction becomes yours (never after a delete or in a private field); a fix undone twice stops; only eligible rapid taps tune the decoder; a typist with a habit gains (gate's learning scenario) | core unit `typing::adaptive::tests`, `contextual::an_undone_correction_kept_teaches_the_word_and_twice_undone_stops`, `contextual::only_fast_taps_in_eligible_fields_tune_the_decoder`, `typing_features::a_correction_is_undone_by_backspace_once_and_the_word_kept_becomes_yours`, `typing_gate::full_gate` |
| Typing feel from hex: when the keyboard vibrates and the vibration style; two quick spaces make ". "; a clause mark takes a picked word's space; delete on lift, held characters then a pause and steady whole words, the hold-delay and delete-speed settings, slides selecting whole words; the space-bar drag (17 dp after 180 ms, a step per 12.6 dp, a quick press is a space); taps and slides from ?123, 123 and Shift; @ and / on the comma key | `typing_feel::*`; JVM `HapticsTest` (requests, not felt feedback) |

## Swipe

| Protects | Tests |
|---|---|
| Decoder accuracy floors in both languages, accents, contractions, names, the user's and suppressed words, context, decode time | `swipe::a_clean_swipe_over_a_word_decodes_to_it`, `common_words_swiped_sloppily_are_found_in_both_languages`, `accents_contractions_and_names_go_in_as_written`, `your_own_words_are_swiped_your_way_and_suppressed_ones_never`, `a_tiny_path_or_a_layer_without_letters_decodes_nothing`, `the_word_before_chooses_between_alike_paths`, `decoding_both_languages_is_fast_enough_for_the_worker` |
| The gesture: types the word with automatic spaces, trail and live word, one backspace removes it, picks replace it, typing continues it, Shift once, taps stay taps, passwords and the setting, a second finger, late and cancelled results | `swipe::a_swipe_types_its_word_and_the_next_swipe_adds_the_space`, `the_trail_follows_the_finger_with_a_live_word_and_ends_on_release`, `one_backspace_removes_the_swiped_word_and_its_space`, `picking_another_word_replaces_the_swiped_one`, `soon_after_a_tap_a_slide_needs_a_whole_key_to_become_a_swipe`, `passwords_and_disabled_swipe_never_swipe`, `another_finger_types_nothing_while_one_swipes`, `a_late_or_cancelled_swipe_types_nothing` |
| Swipes in the dataset and its reading view; no cause across a recording restart | `swipe::the_dataset_records_a_swipe_and_the_word_it_typed`, `a_swipe_word_that_arrives_after_a_recording_pause_names_no_gesture` |
| The worker lane | JNI `a_swipe_is_decoded_on_the_worker_and_typed_when_ready` |

## Keys, layouts and hold menus

| Protects | Tests |
|---|---|
| Rows by screen width and size (hex's table), equal widths for period and Enter | `layouts::qwerty_follows_hex_rows_by_screen_width_and_size`, `period_and_enter_share_the_corner_without_moving_space_or_backspace` |
| Thumb controls and the Enter touch boundary stay put across layers and the number row | `layouts::switching_layers_keeps_every_thumb_control_in_place`, `the_number_row_switch_moves_the_digits_not_the_keys` |
| Split by default on the inner screen, full-width cover, changing modes while composing, Fold7 reach, both copies of G and V, held keys and pending predictions on resize | `split::*` |
| Enter during composition and after moving the cursor, wrapping searches, single-line keys, multiline returns and custom Android actions | `keys_and_editing::enter_follows_the_field_even_while_composing_or_after_moving_the_cursor`, `EditorPolicyTest` |
| Tap, compose, backspace (graphemes, repeat, no context), raw and password editors, Shift and Caps, Ctrl chords, cancel and resize mid-gesture, external cursor moves, Shift+Space word selection, accessibility activation, settings reload | `keys_and_editing::*` |
| Hold menus: timing, default on release, sliding, cancel, second finger, rollover, Shift forms, lifecycle boundaries, accessibility, digits and their symbols, the hidden number row, Nordic letters, every entry inside the window and reachable | `hold_menu::*`; `layout::tests::popup_*` |
| Space: a tap types one space, a drag moves the cursor and types nothing; cancel, a new field and a second finger | `typing_feel::dragging_space_moves_the_cursor_a_character_per_12_6_dp_after_17_dp`, `a_space_lifted_within_180_ms_is_a_space_however_far_it_drifted`, `held_still_space_types_one_space_and_a_cancelled_drag_none`, `a_drag_settles_the_word_being_typed_first_and_a_second_finger_types_its_key` |
| Lift-to-type confirmation | JVM `LiftConfirmationTest` |

## Personal dataset

| Protects | Tests |
|---|---|
| Off by default; password, incognito and unsupported fields record nothing | `dataset::nothing_is_recorded_until_asked_nor_in_password_incognito_or_unsupported_fields` |
| Private mode records nothing and leaving it fails closed | `dataset::private_mode_records_nothing_and_leaving_it_fails_closed` |
| Clipboard, dictation and the app's text never recorded | `dataset::clipboard_dictation_and_the_apps_text_are_never_recorded` |
| Clean links preserve playback, query spelling and signed URLs. Optional sharing.sh previews keep posts, playlists, papers, code and dataset selections. Translation edits keep the destination. | `links::shares_preserve_destinations_and_never_implicitly_use_a_proxy`, `links::translated_app_links_and_research_keep_the_selection_without_a_lookup`, `links::preview_controls_follow_content_and_preserve_the_selection`, JNI `share_dialog_keeps_the_direct_link_and_only_edits_the_preview` |
| Repeat taps keep the original deadline. Saved and live links work independently. Stale and private shortcuts never insert or open a preview. | `clipboard::link_shortcuts_are_temporary_private_safe_and_redacted`, `clipboard::preview_options_open_only_the_requested_public_link_and_never_type_it`, JNI `a_shared_post_and_the_optional_clipboard_shortcut_agree` |
| Undo restates text only within its recording span | `dataset::undo_restates_own_text_only_within_the_span_it_was_recorded_in` |
| Bounds and counted losses; stop keeps what was typed | `dataset::samples_actions_staged_words_and_the_outbox_are_bounded_and_count_losses`, `stopping_keeps_what_was_typed_and_says_what_it_held_back`; JNI `dataset_records_queue_per_epoch_and_never_cross_a_stop_or_reset` |
| The demo session and the export's reading view (`mise run dataset:demo`) | `agent_log::the_demo_session_reads_back_as_typed_corrected_and_committed_by_finger`, `demo_records_fixture_is_current` (writes `agent-log-demo-records.jsonl`); JVM `DatasetDemoExportTest` |
| The store: export shape, stale and stopped batches refused, clear leaves nothing, bound with counted drops, stop and clear never wait on an export, unusable storage reported | JVM `DatasetStoreTest` |

## Dictation

| Protects | Tests |
|---|---|
| A transcript is saved before any insertion and stays recent until dismissed; never in private fields; gone when voice is off | `dictation_flow::a_transcript_is_saved_before_any_insertion_and_stays_recent_until_dismissed`; JVM `VoiceRecoveryFilesTest` |
| Text reaches only the field it was meant for, once, after the editor applied it | `dictation_flow::the_draft_is_kept_until_the_editor_applied_all_of_it_and_inserts_once`, `a_changed_or_lost_field_never_receives_the_text_unasked` |
| Typing while recording; pause, hide, resume, the length limit; restart without the mic or a paid replay | `dictation_flow::typing_continues_while_recording_and_the_result_follows_the_cursor`, `hiding_pauses_and_resuming_appends_to_the_same_audio_as_a_new_job`, `a_restart_restores_every_version_without_opening_the_mic_or_paying_again`; JVM `VoiceRecoveryFilesTest` |
| Every failure (network, timeout, empty, silenced, microphone) says why and keeps the draft; cleanup falls back to the saved original | `dictation_flow::every_failure_keeps_the_draft_says_why_and_offers_the_retry_that_fits`, `a_failed_skipped_timed_out_or_late_cleanup_keeps_the_saved_original`; JVM `VoiceClientTest` |
| A cancel at any point never uploads; private fields and withdrawn consent stop the work; the microphone is released | `dictation_flow::a_cancel_at_any_point_a_private_field_and_withdrawn_consent_never_upload`; JVM `VoiceClientTest`, `VoiceRecorderTest` |
| Password fields never become cleanup metadata; provider responses are bounded and never echoed | JVM `VoiceContextTest`; `voice_api::tests::*` |

## Boundary, settings and panels

| Protects | Tests |
|---|---|
| Every Java native has its Rust export | JNI `every_java_native_has_its_export_and_no_export_is_orphaned` |
| Effect protocol: wire format, golden op list, every golden effect dispatched, one batch per call, rejected edits reported, a bad effect keeps the batch, icon tokens drawable | `effect::tests::*` (writes `effect-protocol.json`), `toolbar::tests::icon_tokens_golden` (writes `icon-tokens.txt`); JVM `EffectDispatcherTest` |
| A panic or poisoned lock replaces the session once; the worker never frees or blocks it; results computed before a suppression never show | JNI `a_panic_or_a_poisoned_lock_replaces_the_session_and_says_so_once`, `the_worker_never_frees_or_blocks_the_session`, `a_result_computed_before_a_suppression_never_shows_or_corrects_to_it` |
| Personal words survive the startup load, imports and stale previews; each rule removable and kept across a restart; the word list | JNI `personal_words_survive_a_late_startup_load_an_import_and_a_stale_preview`; `personal::tests::*`, `browse::tests::*`; JVM `VocabFilesTest` |
| Language evidence published with the typing models; models installed verified | JNI `bilingual_evidence_is_published_with_the_typing_models`; JVM `EngineDataTest` |
| Password and incognito guards; a replaced session adopts the editor | JVM `EditorPolicyTest`, `EditorObservationTest` |
| Complete suggestions stay readable beside the clipboard chip. | JVM `KeyboardDrawTest.shortSuggestionsKeepTheirTapWidthWhileLongerNeighboursShrink`. On a narrow display type `tremendo`, scroll and pick `tremendously`. |
| Vocabulary pack count is independent of the saved order. | JNI `settings_count_installed_packs_independently_of_saved_priorities` and `pack_preview_follows_the_saved_order_including_disabled_packs` |
| Android updates reject conflicting releases and incomplete or changed downloads. Cancellation and publication are exclusive. | JVM `AppUpdateTest` and the device checks below |
| Settings round trip, the old file carried over once, the toolbar's tools | `config::tests::*`, `toolbar::tests::every_tool_is_an_action_and_shows_its_state`; JVM `ConfigStoreTest` |
| Paste is the editor's own except in a terminal; history keeps nothing sensitive, Hyvel's own or from a private or password field; pins outlive clear, expiry and a restart, and go with history; the two-minute chip and its repeatable link action, never in password fields; which password manager a password field offers | `clipboard::*`; JVM `PasswordManagerTest` |
| Copies and dictations share one timeline, including ties, restored history and clearing copies | `dictation_flow::recent_interleaves_copies_and_dictations_before_restored_history` |
| Emoji search in both languages, tones, recents; private picks never remembered | `emoji::*`; JVM `EmojiHistoryTest` |

Regenerate the cross-language fixtures after a deliberate format change with
`mise run protocol:update`.

## Testing Android updates privately

The shipping app reads public GitHub releases. To test without publishing,
build the updater twice with the same [development key](getting-started.md#apk-signing)
and `mise run release`. Use a disposable checkout for the older build.
Lower its `versionCode` in `android/app/build.gradle` and change only this
build’s [AppUpdate.java](../android/app/src/main/java/supply/notes/devkeyboard/AppUpdate.java)
to use `http://127.0.0.1:19091/feed.json` for `FEED` and
`http://127.0.0.1:19091/releases/` for `REPO`. Keep the trailing slash.
Export `ANDROID_SERIAL` for a clean emulator and install the older APK.

From the newer checkout’s root, set `apk` to the newer APK’s path and
`version` and `build` to its version name and code. Use Bash with the
development identity generated by `mise run keystore`. Its store and key
passwords match. The [notice signer](ci.md#release-promotion) reads the
password from a temporary file outside the served directory. Keep both
builds private.

```bash
(
set -eu
umask 077
work=$(mktemp -d)
mapped=no
trap '
  rm -r -- "${work:?}"
  if [[ $mapped == yes ]]; then adb reverse --remove tcp:19091; fi
' EXIT
root="$work/www"
name="hyvel-${version}-${build}.apk"
path="releases/download/v$version/$name"
mkdir -p "$root/$(dirname "$path")"
cp "$apk" "$root/$path"
props=${HYVEL_SIGNING_PROPERTIES:-.signing/dev-signing.properties}
sed -n 's/^storePassword=//p' "$props" > "$work/password"
mise run release:notice "$root/$path" "$(dirname "$props")/dev.p12" \
  hyvel-dev "$work/password" > "$work/notice"
rm "$work/password"
jq -n --arg name "$name" --arg tag "v$version" --rawfile body "$work/notice" \
  --arg url "http://127.0.0.1:19091/$path" --argjson size "$(wc -c < "$apk")" \
  --arg hash "$(sha256sum "$apk" | cut -d' ' -f1)" \
  '[{draft:false, tag_name:$tag, body:$body, assets:[{name:$name, state:"uploaded",
    browser_download_url:$url, size:$size, digest:("sha256:"+$hash)}]}]' > "$root/feed.json"
cp "$root/feed.json" "$work/original.json"
adb reverse --no-rebind tcp:19091 tcp:19091
mapped=yes
echo "Test directory $work"
python3 -m http.server 19091 --bind 127.0.0.1 --directory "$root"
)
```

### Check alerts, downloads and installation

Keep the emulator online and watch the server log for requests. On first
launch, check the installed version and copy diagnostics. Expect no request.
On Android 13 or later, deny notification permission, then grant it.
Enable alerts and leave About so Hyvel won’t mark the update as seen.
From another terminal targeting the same emulator, run the scheduled check
twice, waiting for each to finish. Expect one notification.
In this command, 115 is `UpdateJob.ID`.

```bash
adb shell cmd jobscheduler run -f supply.notes.devkeyboard.dev 115
```

To simulate withdrawal, edit `www/feed.json` in the printed test directory.
Change the code in both the asset name and `browser_download_url` to the
installed code (for example, replace `-116.apk` with `-115.apk` in both).
Run the job again and confirm the notification disappears. Hyvel checks
the notice only for newer builds. An empty feed counts as a failed check.

Block alerts in Android and confirm the job makes no request. Allow alerts
without reopening Hyvel and check that the next job makes a request.
Force-stop Hyvel, reopen it and check that the job returns. Turn off
alerts in Hyvel and confirm Android drops the job.

With the offer gone, copy `original.json` back to `www/feed.json` before
each test. Remove the notice, duplicate it or change the digest, one at
a time. Each manual check should fail. Restore the original feed and
check again. Replace the served APK with corrupt or differently signed
bytes. Expect a failed download. Restore the original APK before continuing.

Cancel a download, then retry. Hold **Cancel download** until verification
finishes. Lifting must leave you on About. Resize the display and confirm
the download is still ready. If **Allow updates from Hyvel** appears,
grant that permission and return to About. Only **Install update** should
open Android’s installer. Cancel once in the installer, then upgrade and
verify the new build number and retained settings.

Press Ctrl+C to stop the server. The subshell removes the temporary
directory and its reverse port mapping.
