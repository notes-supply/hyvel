# Dictation

Voice input is off by default. In **Dictation → Transcription**, tap a
model, then choose **Download** or **From file**. Once it’s ready, tap
the model, choose **Turn on** and allow microphone access. If voice
input is already on, choose **Use model** to switch.

| Model file | Languages | Storage |
|---|---|---|
| [Whistle](https://huggingface.co/Cactus-Compute/whistle/resolve/88cb00eeb8928ddbcd410b491584f938ba030b07/whistle.cact) | English, German, French, Spanish, Italian, Dutch and Polish. Requires arm64. | 16.9 MB |
| [Whisper Tiny](https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-tiny-q5_1.bin) | 99 languages | 32.2 MB |
| [Parakeet TDT-CTC 110M](https://huggingface.co/handy-computer/parakeet-tdt_ctc-110m-gguf/resolve/1c3f0d5378fdd358905cc410a93ed9e64f52d170/parakeet-tdt_ctc-110m-Q8_0.gguf) | English | 135.4 MB |
| [Whisper Small](https://huggingface.co/ggerganov/whisper.cpp/resolve/5359861c739e955e79d9a303bcbc70fb988958b1/ggml-small-q5_1.bin) | 99 languages | 190.1 MB |

**Upgrading from bundled Whisper Tiny?** The smaller APK leaves out
speech weights. Install Tiny once to keep using it. To do that offline,
choose **Whisper Tiny → From file** and select an older Hyvel APK that
includes Tiny, such as 0.7.46-alpha. Hyvel reads only the model into its
private storage. It never installs or runs the older app.

All four models work in airplane mode after setup. If detection misses
words in a short recording, try setting **Spoken language** manually.
For Whistle, Hyvel sends audio and the model to an isolated local
process. The process ends after transcription or cancellation. A local
failure keeps your draft on the phone. Hyvel never switches to a cloud
provider automatically. When you switch engines, Hyvel discards the
unfinished recording and cancels outstanding requests. A spoken
language the new engine doesn't support resets to automatic detection.

If the microphone supplies a flat signal (at
most 16 counts peak to peak in 16-bit audio), Hyvel keeps the draft and
skips transcription. You can resume recording. This check can’t tell
speech from background noise.

Downloads contact Hugging Face when you request them. For an offline
install, transfer the exact file linked above. Both paths verify its size
and SHA-256 digest before installing it with an atomic rename. Android
excludes these files from backups. To free space, tap an installed model
and choose **Remove**. Switch away from the active model first.

Turning off voice input deletes the draft and recent dictations but
keeps downloaded models. An engine switch keeps recent dictations.
If Android stops Hyvel during deletion, Hyvel finishes that work
before reading any saved dictation on the next launch.

## Record and insert text

Tap the microphone in the suggestion strip. You can still type and move
the cursor. The dots show volume in your theme's accent colour. They shift
to a cooler colour during transcription and the error colour on failure.

- **Pause** stops the microphone. **Resume** continues the recording.
  Hiding the keyboard, locking the phone or switching fields pauses
  capture. The close button discards the recording in one tap.
- Tap **Stop** while recording or **Finish** while paused. Hyvel
  transcribes the entire recording, including audio saved before a
  restart. At 120 seconds, transcription starts automatically.
- If you stay in the same field, Hyvel inserts the transcript at the
  current cursor. After an interruption or restart, check the text and
  tap **Insert** in your chosen field.
- When the microphone is idle, tap the status line to open the panel.
  **Back** returns to the keys. Tap a transcript to edit it privately.
  You can switch between the original, cleaned and edited versions.
  **Insert** sends the text to the app. **Copy** puts it on the clipboard.
  The trash button asks before discarding it.

**Recent dictations** opens the [clipboard](clipboard.md). **Recent** lists
copies and dictations together, newest first. **Voice** shows up to 20
dictations, including those you inserted. Tap a transcript to reuse it.
You can also copy or dismiss it. Hyvel excludes its own transcript copies
from clipboard history.

## Cloud cleanup

Your cloud provider receives the audio after you stop recording.
**Clean up** sends a second request with the transcript and any available
destination details. These include the app's package name, field type and
whether you're writing prose or code. Hyvel excludes surrounding text.

You can choose a cleanup model and supply a prompt. Hyvel uses the
original transcript if you tap **Skip**, cleanup fails or eight seconds
pass. Local models skip cleanup.

## When dictation stops

Tap the status line for details. Hyvel keeps the draft. It never sends
empty audio, retries a paid request or reopens the microphone on its own.

| Problem | Next step |
|---|---|
| Empty recording | Tap **Speak again**. |
| No speech detected | Tap **Speak again** or **Finish**. |
| Local transcription failed | Check the selected model and tap **Retry**. |
| Cloud request failed | Check the connection and provider key. Retry or resume speaking. |
| Call in progress | Resume after the call or finish with the audio you have. |
| Microphone unavailable | Check microphone access in **Dictation**, then tap **Resume**. |
| Draft at the 120-second limit | Retry transcription. You cannot add more audio. |
| Insertion or save failed | Tap **Insert** or **Copy** while the draft is open. |

## During a call

Android can send silence to Hyvel while another app uses the microphone
for a call. Hyvel uses `VOICE_RECOGNITION`. Android's `AudioPolicyService`
allows an input method to share a call's audio input under that source
during a real-time text call.

Every half second, Hyvel checks
`AudioRecord.getActiveRecordingConfiguration().isClientSilenced()`.
If Android reports silence, Hyvel stops recording and keeps the audio it
already captured. It never requests exclusive access to the microphone.
The Galaxy Z Fold7 still needs a test during a Discord or phone call to
check whether One UI silences Hyvel and how soon it reports the change.

## Design

### Draft and request lifetime

`crates/core/src/session/voice.rs` tracks one draft. It keeps the settings
from the start of recording across pauses and restarts. An interruption
clears the original destination field. Each job carries a ticket. The
session ignores results for any ticket except the current one. Session
timers cancel transcription after 60 seconds and cleanup after 8 seconds.

1. When transcription finishes, the session sends `voice_save`. Android
   must report `saved` before automatic insertion or cleanup. Hyvel saves
   the cleaned version the same way.
2. Before inserting text, `voice_insert` asks Android to observe the
   current editor. The session uses that observation to apply one edit
   with undo support.
3. `voice_insert_check` verifies that the editor applied the edit. On
   success the session closes the draft. On refusal it restores the editor
   mirror and undo history. Raw editors such as terminals get one literal
   commit. Hyvel never reads them as documents.

`voice_api.rs` builds and parses cloud requests. Transcription uses a
multipart upload with language settings. Cleanup uses `/responses`, except
for predicted output with OpenAI's `gpt-4.1-mini` on `/chat/completions`.
Hyvel requests the fast tier only for Luna on OpenAI. It rejects cleanup
results that echo destination metadata and never displays provider error
bodies.

### Android classes

| Class | Responsibility |
|---|---|
| `Dictation` | Controls capture, reads the journal, starts requests, saves and restores drafts and transcripts, observes the editor and handles copies. It checkpoints after each list of effects. |
| `VoiceRecorder` | Allows one recording per process. It holds a semaphore until the listener saves the final audio and releases the microphone on every exit. |
| `VoiceRecoveryFiles` | Writes the draft, audio journal and recent transcripts in order on one I/O thread. |
| `VoiceClient` | Runs local and cloud requests on one worker. Cancelling a ticket stops queued work or interrupts the active call and prevents delivery. |
| `SpeechModel` | Verifies downloads and loads the selected Hex recogniser through JNI. It cancels by job ID and frees the recogniser after each decode. |
| `DictationRow` | Shows elapsed time, the dot grid, status and controls in the suggestion strip. |
| `DictationPanel` | Shows recording controls and transcript review. `LocalKeyboard` edits the transcript without connecting to an app. |
| `VoiceSignal`, `DotScope`, `DotScopeView` | Measure the display level and draw the dots. They leave the recorded audio unchanged. |

The `dictation` effect updates `KeyboardService.lastDictation` with the
current state, problem and transcript. A new draft starts in the row
with `open: false`. `KeyboardService.dictationFeedback` receives elapsed
time and the level in dBFS for each 50 ms audio read.

| Operation | Session effects | Android commands |
|---|---|---|
| Capture and processing | `voice_record`, `voice_pause`, `voice_transcribe`, `voice_clean`, `voice_save`, `voice_cancel` | `voice_result` reports `text`, `failed`, `empty`, `full`, `limit`, `silenced` or `saved`. |
| Review and recovery | `dictation` | `voice_action`, `voice_recent`, `voice_pause`, `voice_close`, `voice_show`, `voice_restore`, `voice_transcripts` |
| Insert and copy | `voice_insert`, `voice_insert_check`, `copy_transcript` | `voice_insert_observed`, `voice_insert_checked`, `voice_copy_result` |

### Drawing the dots

Hyvel ports Hex's iPhone `DotScope.swift` simulation and Metal shader.
Two traces start in the centre and move outwards with the speaker's
volume. During gaps in speech, the dots pulse every 5.5 seconds.

`DotScope` adjusts the level against room noise and recent peaks. The
attack takes 0.04 seconds and the peak release takes 3 seconds. An
envelope with a 0.15-second release drives a critically damped spring at
240 Hz. Each dot's brightness depends on its distance from the traces
and fades over 0.6 seconds.

`DotScope.layout` precomputes the grid and lookup tables once per size.
`DotScope` groups dots into 16 brightness levels. `DotScopeView` calls
`drawPoints` once per level. It requests frames with `postOnAnimation`
only while visible and moving. After a pause or failure, frame requests
stop once the animation settles. With Android's animator scale at zero,
the dots show volume without movement or pulsing.

On the build host's JVM, `DotScopeTest` measured a 57 by 9 grid at about
20 microseconds per frame and zero bytes allocated over 1,200 frames.
Each frame included two simulation steps. Phone rendering still needs
device measurements.

## Privacy and recovery

Private mode and password fields disable recording, draft recovery and
recent dictations. Entering either cancels the draft.

Hyvel encrypts the draft settings, destination metadata, audio journal
and transcripts with AES-GCM under an Android Keystore key. Android
excludes these files from backups. The draft expires after 24 hours.
The files omit the API key, field text, cursor and field identity.
Hyvel stores the provider key separately and uses it only in the
Authorization header.

Hyvel saves audio in one-second blocks. A crash can lose the last
unsaved block. Hyvel saves transcript edits as you make them. If a
draft is unreadable, Hyvel waits for you to discard it. It sets aside
an unreadable transcript list.

## Tests and limits

| Contract | Tests |
|---|---|
| Local transcription never sends a cloud request, even on failure. Changing engines cancels the draft. | `typing_features::choosing_offline_is_not_cloud_consent_and_drafts_never_change_engine`, JVM `VoiceClientTest.offlineNeverRequestsCloudEvenOnFailureOrCleanup` |
| Hyvel installs only complete, verified downloads. | JVM `SpeechModelTest.onlyCompleteVerifiedWeightsBecomeAvailable` |
| Hyvel saves transcripts before insertion, hides them in private fields and deletes them when voice input is off. | `dictation_flow::a_transcript_is_saved_before_any_insertion_and_stays_recent_until_dismissed`, JVM `VoiceRecoveryFilesTest.recentTranscriptsAreKeptEncryptedAndAnUnreadableListIsSetAside` |
| Hyvel inserts text once and checks that the editor accepted it. | `the_draft_is_kept_until_the_editor_applied_all_of_it_and_inserts_once`, `a_changed_or_lost_field_never_receives_the_text_unasked` |
| You can type while recording. The transcript follows the cursor. | `typing_continues_while_recording_and_the_result_follows_the_cursor` |
| Hiding the keyboard pauses capture. Resuming adds to the same recording. | `hiding_pauses_and_resuming_appends_to_the_same_audio_as_a_new_job` |
| Hyvel keeps the draft after errors and skips empty uploads. | `every_failure_keeps_the_draft_says_why_and_offers_the_retry_that_fits`, JVM `VoiceClientTest.failuresAreNamedPlainly` |
| Restarting restores the draft without reopening the microphone or repeating a request. | `a_restart_restores_every_version_without_opening_the_mic_or_paying_again`, JVM `VoiceRecoveryFilesTest` |
| Cancelling, entering a private field or withdrawing consent stops pending work. | `a_cancel_at_any_point_a_private_field_and_withdrawn_consent_never_upload`, JVM `VoiceClientTest` |
| Hyvel keeps the original if cleanup fails, times out or arrives late. | `a_failed_skipped_timed_out_or_late_cleanup_keeps_the_saved_original`, `voice_api::tests::*` |
| Hyvel releases the microphone and reports when Android silences it. | JVM `VoiceRecorderTest` |
| Hyvel excludes password fields from cleanup metadata. | JVM `VoiceContextTest` |
| The grid responds to speech, settles without overshoot, stops requesting frames when idle and allocates nothing per frame. | JVM `DotScopeTest` |

The Rust tests use a synthetic editor. The JVM tests use fake microphones
and transports. They cannot verify Android's editor connection, keyboard
window, microphone policy, Keystore, provider responses or drawing.

## Phone checklist

1. Install and select Whisper Tiny, then enable airplane mode. Record a sentence, pause,
   resume and stop. Check that the transcript appears once at the cursor.
   Repeat with each installed model. Use English for Parakeet. On arm64,
   try Whistle with automatic detection and a specific language.
2. Change the theme. Check the dot colours while recording, transcribing
   and reporting an error. Check that the dots follow your voice.
3. Type while recording. Stop and check that the transcript follows the
   text you typed.
4. Hide the keyboard and reopen it. Check that the draft is paused.
   Resume and check that the new audio follows the first recording.
5. Record ten seconds, force-stop Hyvel and reopen a text field. Finish
   the restored draft. Check that it waits for review.
6. Switch fields during transcription. Check that **Insert** writes to
   the field you choose and that **Copy** works.
7. With clipboard history on, copy text, dictate and copy something else.
   Check **Recent** for the last copy, the dictation and the first copy,
   in that order. Open **Voice** from the panel and the dictation row.
   Insert, copy and dismiss a transcript.
8. Open a private or password field. Check that recording and recent
   dictations are unavailable.
9. During a Discord call, try dictation. Record whether Android silences
   the microphone and whether Hyvel reports it within a second.
10. If you have enabled cloud dictation, try a short test in airplane
    mode. Check for a connection error. Reconnect and tap **Retry** to
    transcribe the same audio. Check **Clean up** on and off, then check
    that **Skip** uses the original transcript.
