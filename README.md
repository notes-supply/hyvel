# Files that Hyvel fetches

Hyvel has only English built in. When someone chooses another language, it fetches that language's words from here, once, and checks
them against a SHA-256 that is built into the app. Nothing about the person or what they type is sent.

- `files/languages/CODE-DIGEST.pressed`: the words of a language, made from `android/app/src/main/assets/typing` on `main` and packed
  without loss. Their sources and licences are in the app under About › Licences and sources, and in `licenses/` on `main`.

Apps in use point at the commits of this branch, so it is only ever added to, never rewritten.
