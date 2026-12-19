from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from zipfile import ZipFile

from tools.ci.public_release import compare


class ReleasePayload(unittest.TestCase):
    def test_signing_must_preserve_every_entry(self):
        with TemporaryDirectory() as root:
            original, signed = (Path(root) / name for name in ("before", "after"))
            entries = [("AndroidManifest.xml", b"manifest"), ("classes.dex", b"code")]

            def write(path, contents):
                with ZipFile(path, "w") as archive:
                    for name, body in contents:
                        archive.writestr(name, body)

            write(original, entries)
            write(signed, entries)
            compare(original, signed)
            for changed in (entries[:1], entries[::-1], entries + [("unexpected", b"")],
                            [entries[0], ("classes.dex", b"edit")]):
                with self.subTest(changed=changed):
                    write(signed, changed)
                    with self.assertRaises(SystemExit):
                        compare(original, signed)

            with self.assertWarns(UserWarning):
                write(signed, entries * 2)
            with self.assertRaises(SystemExit):
                compare(signed, signed)
