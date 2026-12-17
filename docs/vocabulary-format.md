Hyvel personal vocabulary JSON · schema version 2

This file covers Hyvel’s own words and rules. [Android’s personal dictionary](autocorrect.md#android-personal-dictionary)
stays separate. Export skips Android entries and shortcuts. Import, restore
and clear leave Android’s dictionary untouched.

Export always includes the full vocabulary and every independent rule, regardless of search/filter. The file is readable UTF-8 JSON. Sharing it with a model is your choice; Hyvel does not upload it. Personal words may be sensitive.

Suggested editing request:
“Edit this full Hyvel vocabulary JSON only as requested. Preserve names, Swedish words, slang, code terms, Unicode and apostrophe style unless I explicitly identify an error. Keep independent rules and real counts. Preserve missing origin as unknown legacy provenance. Do not invent metadata or add explanatory text. Return valid JSON in the same schema.”

Synthetic example (not user data):
{
  "version": 2,
  "accepted": {
    "github": {"display": "GitHub", "count": 1, "origin": "saved"},
    "räksmörgås": {"display": "räksmörgås", "count": 3, "origin": "learned"},
    "o’neill": {"display": "O’Neill", "count": 1}
  },
  "preferred": {"github": "GitHub"},
  "never_correct": ["kubectl"],
  "suppressed": ["exampletypo"],
  "pending": {"newslang": 1}
}

Keys are trimmed lowercase forms of their spelling, using Unicode lowercase. Straight and curly apostrophes are preserved as distinct file keys. Display/preferred spelling must lowercase to its key; preferred spelling cannot change one word into another. Keep count/origin unless you intentionally change familiarity or ownership. Missing origin means legacy/unknown; do not label it saved or learned without evidence. Saved/legacy count is not typing frequency. Learned entries require count at least 2; pending observations currently require count 1. Counts are positive unsigned 32-bit integers. Every collection is limited to 20,000 keys; displays are at most 48 Unicode characters; no whitespace/control characters in words. Unknown fields/versions and contradictory pending state are rejected. Hyvel accepts validated older version-1 files and exports version 2 while preserving unknown origin.

Each collection is independent. Removing an accepted entry does not remove preferred, never_correct or suppressed rules. Remove the corresponding entries separately only when requested. A word cannot be both accepted and pending; suppressed words cannot be pending. Version 2 permits saved words with blocked suggestions.

Import is FULL REPLACEMENT, not merge. Missing entries/rules are deleted after explicit Apply. The finite schema-derived file limit is 69,761,024 UTF-8 bytes (about 66.5 MiB), enough for every permitted full Hyvel export, including all five 20,000-entry collections. Larger files (including excessive padding/escape expansion) and invalid UTF-8 are rejected; all existing word/count/collection validation still applies. Review additions/removals/modifications and exact before/after data before applying. If vocabulary changes during review, refresh the preview and review again. Cancel and validation errors make no replacement.

Apply first saves the current full vocabulary to one durable app-private previous-import backup, then saves the replacement before publishing it. Restore previous import opens the same validated replacement preview. Applying restore saves the state being replaced as the next backup (one backup, not a history). The backup is local, not a public export, and is removed with app data/uninstall. Export separately if you need a portable copy. A storage failure is reported; no failed operation is reported as applied. Do not restart after a reported storage recovery failure until you restore the retained backup.
