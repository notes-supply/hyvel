import json
from pathlib import Path
import subprocess
import unittest
from unittest.mock import patch

from tools.ci import sharing_check as sharing


def locked(commit):
    return f"""    LockedDep {{
      name: "links"
      url: "https://github.com/{sharing.UPSTREAM}.git"
      version: "0.1.0"
      ref: "refs/heads/main"
      commit: "{commit}"
    }}
"""


class SharingCheck(unittest.TestCase):
    def test_only_changes_that_affect_the_offline_client_prompt_review(self):
        def changed(path, **extra):
            return sharing.changed({"status": "ahead", "files": [{"filename": path, **extra}]})

        self.assertFalse(sharing.changed({"status": "identical"}))
        self.assertFalse(changed("src/render/canvas.rs"))
        self.assertTrue(changed("links/google.blood"))
        self.assertTrue(changed("words/links.blood"))
        self.assertTrue(changed("assets/languages.txt"))
        self.assertTrue(changed("src/providers/translation.rs"))
        self.assertTrue(changed("new/path", previous_filename="links/src/old.rs"))
        self.assertTrue(sharing.changed({"status": "ahead", "files": [{"filename": "other"}] * 300}))

    @patch("builtins.print")
    @patch("subprocess.check_output")
    def test_release_queries_the_pin_and_warns_if_it_cannot_check(self, get, output):
        revision = sharing.pin(Path(sharing.LOCK).read_text())
        get.return_value = json.dumps({"base_commit": {"sha": revision}, "status": "identical"})
        sharing.report()
        self.assertIn(revision + "...main", get.call_args.args[0][-1])
        self.assertIn("current", output.call_args.args[0])
        get.side_effect = subprocess.TimeoutExpired("gh", 15)
        sharing.report()
        self.assertTrue(output.call_args.args[0].startswith("::warning::"))

    @patch("builtins.print")
    @patch("subprocess.check_output")
    def test_unavailable_tagged_pin_only_warns_and_never_queries_another_source(self, get, output):
        for result in (subprocess.CalledProcessError(1, ["git"]),
                       "Lock { deps: [] }",
                       locked("main"),
                       locked("b" * 40).replace(sharing.UPSTREAM, "someone-else/sharing-is-caring"),
                       locked("b" * 40) + locked("c" * 40)):
            with self.subTest(result=result):
                get.reset_mock()
                output.reset_mock()
                get.side_effect = [result]
                sharing.report("a" * 40)
                self.assertEqual(get.call_count, 1)
                self.assertEqual(get.call_args.args[0], ["git", "show", "a" * 40 + ":" + sharing.LOCK])
                self.assertTrue(output.call_args.args[0].startswith("::warning::"))

    @patch("builtins.print")
    @patch("subprocess.check_output")
    def test_release_uses_the_tagged_pin(self, get, output):
        revision = "b" * 40
        get.side_effect = [locked(revision), json.dumps({"base_commit": {"sha": revision}, "status": "identical"})]
        sharing.report("a" * 40)
        self.assertIn(revision + "...main", get.call_args.args[0][-1])
        self.assertIn("current", output.call_args.args[0])
