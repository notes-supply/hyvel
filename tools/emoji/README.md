# Emoji sources

The original three-column catalogue came from Unicode’s rolling
`emoji-test.txt` snapshot labelled 18.0. Its SHA-256 is
`c093e2da8d8e84c3c56168fed6a6f06553298364d6228f4766fb9ddbbb78e122`.

[gen.py](gen.py) keeps the base rows and pins the tone sequences to
Unicode 17 and the English and Swedish annotations to CLDR 48.2 under
the [Unicode License v3](../../licenses/Unicode-License-v3.txt).

```sh
python3 tools/emoji/gen.py --sources android/app/build/emoji-source --fetch
```
