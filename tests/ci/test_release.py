from contextlib import chdir
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

from scripts import version


class VersionTest(unittest.TestCase):
    def setUp(self):
        manifest = version.MANIFEST.read_text()
        self.enterContext(chdir(self.enterContext(TemporaryDirectory())))
        version.MANIFEST.parent.mkdir(parents=True)
        version.MANIFEST.write_text(manifest)
        self.old = version.read(manifest)
        Path("releases").mkdir()
        self.git = self.enterContext(patch("subprocess.check_output", return_value=b""))

    def test_next_build_and_install(self):
        version.bump("10.0.0")
        new = version.read(version.MANIFEST.read_text())
        self.assertEqual(new, version.Version("10.0.0-alpha", self.old.code + 1))
        self.assertIn(f"**{new.apk}**", new.notes.read_text())
        self.assertEqual(new.notes.read_text().count("## Install"), 1)

    def test_can_be_tried_again_after_a_failed_write(self):
        with patch.object(Path, "write_text", side_effect=PermissionError), self.assertRaises(PermissionError):
            version.bump("10.0.0")
        self.assertEqual(self.old, version.read(version.MANIFEST.read_text()))
        version.bump("10.0.0")
        self.assertEqual(version.read(version.MANIFEST.read_text()).name, "10.0.0-alpha")

    def test_refuses_invalid_or_existing_versions_without_edits(self):
        for number in ("0.1.0", "1.01.2", "1.2", "1.2.3-beta", "1.2.3/../x", self.old.name.split("-")[0]):
            with self.subTest(number=number), self.assertRaises(SystemExit):
                version.bump(number)
        self.git.side_effect = [b"", b"tag"]
        with self.assertRaises(SystemExit):
            version.bump("10.0.0")
        notes = Path("releases/10.0.0-alpha.md")
        notes.write_text("keep")
        with self.assertRaises(SystemExit):
            version.bump("10.0.0")
        self.assertEqual(notes.read_text(), "keep")
        self.assertEqual(self.old, version.read(version.MANIFEST.read_text()))
