import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

from tools.ci import sharing_check as sharing


class SharingCheck(unittest.TestCase):
    def test_only_changes_that_affect_the_offline_client_prompt_review(self):
        def changed(path, **extra):
            return sharing.changed({"status": "ahead", "files": [{"filename": path, **extra}]})

        self.assertFalse(sharing.changed({"status": "identical"}))
        self.assertFalse(changed("src/render/canvas.rs"))
        self.assertTrue(changed("links/src/lib.rs"))
        self.assertTrue(changed("assets/languages.txt"))
        self.assertTrue(changed("src/providers/translation.rs"))
        self.assertTrue(changed("new/path", previous_filename="links/src/old.rs"))
        self.assertTrue(sharing.changed({"status": "ahead", "files": [{"filename": "other"}] * 300}))

    @patch("builtins.print")
    @patch("subprocess.check_output")
    def test_release_queries_the_pin_and_warns_if_it_cannot_check(self, get, output):
        revision = sharing.pin(Path(sharing.MANIFEST).read_text())
        get.return_value = json.dumps({"base_commit": {"sha": revision}, "status": "identical"})
        sharing.report(revision)
        self.assertIn(revision + "...main", get.call_args.args[0][-1])
        self.assertIn("current", output.call_args.args[0])
        get.side_effect = subprocess.TimeoutExpired("gh", 15)
        sharing.report(revision)
        self.assertTrue(output.call_args.args[0].startswith("::warning::"))
