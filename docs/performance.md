# Performance

## On-phone diagnostics

The development APK is an optimised, dev-signed **release** variant, not a
debugger-enabled APK. Diagnostics are available in that variant without making
it debuggable. Open **Settings → About → Share a diagnostic report** after reproducing
an issue; no ADB connection is required. The report is local and sharing is
explicit. There is no automatic upload.

The content-free report includes:

- app version/code/package and the actual `debuggable` flag, device model/API/ABIs;
- p50/p95/p99/max for input-to-effects, touch handling, snapshot refresh, drawing,
  editor IPC reads, prediction work and opening the clipboard (last 512 samples
  per metric, plus total count). `clipboard_first_draw_us` runs from the toolbar
  or recent-dictations action through drawing the panel's children, before
  display presentation.
- the latest transcription/cleanup outcome and queue/preparation/request/parsing/total timings;
- the last 64 lifecycle, guarded-edit, recording failure, insertion and Paste events;
- vibrator primitive capabilities and the last requested haptic kind, strength and path;
- up to three Android process-exit records (reason/status/time/memory), useful for
  distinguishing a crash, native crash, ANR or system termination.

Only keyboard-hide and voice-stage checkpoints save the bounded measurements
to app-private storage, not each touch/draw. A recording failure also saves a
checkpoint. The last checkpoint remains available after a process restart;
its own version/time distinguish it from live measurements. Abrupt termination
can lose events since that checkpoint. **Clear collected metrics** clears our
samples/events/checkpoint, not Android's system-owned process-exit history.

No typed text, transcript, audio, clipboard contents, surrounding text, vocabulary,
keys, endpoint URLs, destination packages, exception messages or trace streams
are collected by this report. It is not a raw logcat or configuration export.
The report does not include a native/Java crash stack, live frame-deadline/jank
trace, power measurement or provider TTFT; use authorised device profiling when
those are needed. Paste/insertion event acknowledgements are IPC observations,
not proof that the application visibly inserted the text. Numeric event fields
are described in the report itself.

`HyvelPerf` logcat summaries still work for developer/device profiling. There
is no per-draw log write or idle diagnostics polling loop.

## Haptics

Rust requests feedback through `HapticKind` on a key press, when a hold
menu opens, at each cursor step on the space bar and for each whole word
Backspace deletes. A key that types on release also gets a release tick
if you held it for at least 200 ms. In **Key feel**, you can turn off
**Tick on release** and **Gesture feedback** separately.

Hyvel's `Haptics` class uses the **Vibration** setting for each request.

| Style | Press | Release |
|---|---|---|
| Hyvel click, the default | Click | Tick |
| Soft tick | Tick | Tick |
| Deep tap | Thud | Tick |
| Phone default | `KEYBOARD_PRESS` | `KEYBOARD_RELEASE` |
| Off | None | None |

Hyvel click follows Hex's `KeyHaptics.kt`. For all three Hyvel styles,
`Haptics` scales the vibration primitive by the strength setting. If the
phone lacks that primitive, Hyvel requests the predefined effect. If the
phone lacks both, Hyvel requests a single pulse of 20 ms for a click,
12 ms for a tick or 30 ms for a thud. Diagnostics show which method
Hyvel last requested.

**Phone default** calls `View.performHapticFeedback`. The phone controls
the effect and strength. Android's touch feedback and intensity settings
apply to all styles. **Key sound** works independently of vibration.

## PR regression gate

`mise run perf:compare <full-base-sha>` measures five representative CPU paths:

- one ordinary key down/up plus effects JSON;
- a complete keyboard snapshot plus JSON;
- default configuration JSON parsing;
- English and Swedish emoji searches over the shipped corpus.

[Gungraun](https://github.com/gungraun/gungraun) uses Valgrind Callgrind counters.
The gate rejects an increase of **more than 10% executed instructions** in any
scenario. Shared-runner wall-clock jitter is not a pass/fail metric.

Both source revisions run on **the same runner**, with the candidate's identical
harness, corpus, Rust toolchain and production-like release optimisation.
For a core dependency update, each revision keeps its own committed
benchmark lockfile. A changed benchmark manifest takes its matching
lockfile to both builds. If the pins are incompatible the comparison fails.
Run `mise run perf:fetch <full-base-sha>`
to fetch both locked dependency sets before the offline comparison.
The isolated bench profile includes full debug symbols (`debug = true`), as
required by Gungraun for reliable measured-region collection. Line-table-only
information is insufficient for this harness on the hosted runner. This does
not change the APK's native build profile or relax the counter checks.
The base is extracted into a temporary directory; the developer's branch is not
checked out or modified. Cargo's target directory is shared for reusable compilation.
A fresh measurement directory ensures a restored/stale result cannot become the base.

The harness lives in an isolated Cargo workspace so benchmark dependencies stay
out of the APK and ordinary host compilation. Setup and fixture construction are
outside measured functions; live session/catalogue destruction is not treated as
per-key/search work.

The comparison rejects missing/duplicate scenarios, non-positive counters,
missing base values, process errors and framework-reported regressions. An API
change that makes the base uncompilable is a failed comparison, not an automatic
skip. Adapt the harness deliberately while preserving equivalent base coverage.

CI compares the PR base with the checked-out merge candidate, or the merge-group
base with the actual queue candidate. Main pushes compare their previous commit.
The initial publication/self-test compares one revision against itself.

## Inspect a result

Reports under `.reports/performance` contain:

- raw base and candidate JSONL counters;
- both compilation/profiling logs;
- function-level Callgrind profiles retained before temporary cleanup, including
  when the framework reports a regression;
- a compact summary binding revisions, tool versions, limit and measured counters.

CI uploads these even after a failure. `mise run perf` runs an interactive local
profile. Callgrind output can be examined with Valgrind tools; use
`mise run perf --help` for the pinned harness's options.

## What this does not measure

Instruction count is a CPU-work regression proxy, not a phone latency claim.
These scenarios do not measure JNI crossing, Java JSON decoding, Android drawing,
allocation pauses, typing-model decoding, recording/storage throughput,
power consumption, the network, provider queueing or time to first model token.

The existing boundary-cost example is a **rough host wall-clock estimate**:
`mise exec -- cargo run -p hyvel-core --release --example boundary_cost`.
It does not provide statistical confidence or replace device profiling.

For a proposed optimisation, profile the owning path on a real phone, name the
bottleneck, change one cause, and compare the same workload/artifact. Add a new
representative benchmark when it protects an important path; avoid a large matrix
of implementation-detail microbenchmarks.

## Dictation latency

Existing stage timings separate queue/preparation/request/parsing and total
transcription/cleanup. The request measurement includes transport plus provider
processing; it is **not TTFT**. Cleanup currently requests a completed response,
so the UI cannot observe the model's first token.

To evaluate providers, use the same synthetic corpus/style/context, endpoint
region, connection reuse and output limits. Measure p50/p95 time to first useful
output and total result, plus quality failures. Streaming can expose TTFT, but
insert only a validated final result: metadata leakage, late-result rewriting
and recovery correctness must remain covered.

A Rust port cannot remove provider queue/TTFT latency. Choose a faster provider
or streaming path only after comparable measurements, not from tokens/second
marketing figures.
