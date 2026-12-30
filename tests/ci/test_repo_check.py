import hashlib
import io
import re
import tempfile
import zipfile
from pathlib import Path
import unittest
from unittest.mock import patch

from tools.ci import repo_check as ci


class PlanTest(unittest.TestCase):
    def setUp(self):
        self.tag = re.search(r'refs/tags/([^"]+)', (ci.root / "blood/package.lock").read_text())[1]
        repo = {"id": 1}
        self.base = {"sha": "base", "repo": repo, "ref": "main"}
        self.pr = {"merge_commit_sha": "merge", "merged_at": "today", "base": self.base,
                   "head": {"repo": repo, "sha": "head"}}
        self.payload = {"before": "base", "repository": repo, "pull_request": self.pr, "ref": "refs/heads/main"}
        self.run = {"id": 2, "path": ".github/workflows/ci.yml", "repository": repo, "head_repository": repo,
                    "event": "pull_request", "conclusion": "success", "head_sha": "head"}
        self.artifact = {"id": 3, "name": f"native-tree-{self.tag}-" + "b" * 64 + "-" + "c" * 64, "expired": False, "digest": "sha256:" + "a" * 64}
        self.responses = {
            "commits/merge/pulls": [self.pr],
            "git/commits/head": {"tree": {"sha": "tree"}},
            "actions/workflows/ci.yml/runs?event=pull_request&status=success&head_sha=head": {"workflow_runs": [self.run]},
            "actions/workflows/ci.yml/runs?event=push&status=success&head_sha=base": {"workflow_runs": [
                dict(self.run, head_sha="base", event="push", head_branch="main")
            ]},
            "actions/runs/2/artifacts": {"artifacts": [self.artifact]},
        }
        self.enterContext(patch.object(ci, "git", return_value="unproven"))
        self.api = self.enterContext(patch.object(ci, "api", side_effect=self.responses.__getitem__))

    def mode(self, event="push"):
        return ci.plan(event, self.payload, "merge", "tree", self.tag)[0]

    def test_same_repository_squash(self):
        self.assertEqual(self.mode(), "package")
        self.responses["git/commits/head"]["tree"]["sha"] = "elsewhere"
        self.assertEqual(self.mode(), "all")

    def test_fork_pr_and_fork_run_cannot_supply_a_build(self):
        for record, field in [(self.pr["head"], "repo"), (self.run, "head_repository")]:
            for repo in [None, {"id": 4}]:
                with self.subTest(field=field, repo=repo), patch.dict(record, {field: repo}):
                    self.assertEqual(self.mode(), "all")

    def test_proof_must_match_the_event_source_and_toolchain(self):
        for record, changes in [
            (self.payload, {"ref": "refs/heads/topic"}),
            (self.base, {"ref": "topic"}),
            (self.pr, {"merge_commit_sha": "old", "merged_at": None}),
            (self.run, {"event": "workflow_dispatch", "path": "other", "head_sha": "old", "conclusion": "failure"}),
            (self.artifact, {"expired": True, "name": "native-other", "digest": None}),
        ]:
            for field, value in changes.items():
                with self.subTest(field=field), patch.dict(record, {field: value}):
                    self.assertEqual(self.mode(), "all")
        self.assertEqual(ci.plan("push", self.payload, "merge", "tree", "new"), ("all", None))

    def test_other_events_always_do_all_work(self):
        for event in ["workflow_dispatch", "merge_group"]:
            self.assertEqual(self.mode(event), "all")
        self.api.assert_not_called()

    def test_only_a_proven_base_can_cover_non_app_changes(self):
        with patch.object(ci, "git", side_effect=["base\n", "docs/story.md\0CONTRIBUTING.md\0"]):
            self.assertEqual(self.mode("pull_request"), "repository")
        with patch.object(ci, "git", return_value="other\n"):
            self.assertEqual(self.mode("pull_request"), "all")
        self.api.return_value = {"workflow_runs": []}
        self.api.side_effect = None
        with patch.object(ci, "git", side_effect=["base\n", "README.md\0"]):
            self.assertEqual(self.mode("pull_request"), "all")

    def test_non_app_push_still_builds_an_official_apk(self):
        self.responses["commits/merge/pulls"] = []
        with patch.object(ci, "git", side_effect=["base\n", "docs/new\0"]):
            self.assertEqual(self.mode(), "package")
        with patch.object(ci, "git", side_effect=["base\n", "releases/new.md\0"]):
            self.assertEqual(self.mode(), "all")

    def test_only_main_stores_for_this_toolchain_warm_future_prs(self):
        stores = [{"ref": "refs/heads/main", "key": f"store-v2-{lane}-{self.tag}-lock-tree"}
                  for lane in ("Blood", "Robolectric")]
        self.responses["actions/caches?ref=refs/heads/main&per_page=100"] = {"actions_caches": stores}
        self.assertTrue(ci.warm_tests(self.tag, "lock"))
        self.assertFalse(ci.warm_tests("new", "lock"))
        self.assertFalse(ci.warm_tests(self.tag, "other"))
        stores[0]["ref"] = "refs/pull/42/merge"
        self.assertFalse(ci.warm_tests(self.tag, "lock"))

    def test_removed_renamed_and_unfamiliar_inputs_are_built(self):
        for name in ["releases/version.md", "licenses/README.md", "blood/keyboard/key.blood", "mise.toml",
                     "data/words", ".github/workflows/ci.yml", "third_party/hex/cpp/pin", "new\nREADME.md/input"]:
            with self.subTest(name=name), patch.object(ci, "git", side_effect=["base\n", f"{name}\0docs/new\0"]) as git:
                self.assertEqual(self.mode("pull_request"), "all")
                git.assert_called_with("diff", "--no-renames", "--name-only", "-z", "base", "HEAD")


class ArchiveTest(unittest.TestCase):
    def archive(self, *names):
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as archive:
            for name in names:
                archive.writestr(name, "test")
        return data.getvalue(), "sha256:" + hashlib.sha256(data.getvalue()).hexdigest()

    def test_only_the_bound_libraries_and_checksums(self):
        native, speech = "b" * 64, "c" * 64
        entries = [f"native/{native}/.sums", f"native/{native}/libhyvel.so",
                   f"speech/{speech}/.sums", f"speech/{speech}/libspeech.so",
                   f"speech/{speech}/libtiny.so", f"speech/{speech}/libwhistle.so"]
        with tempfile.TemporaryDirectory() as folder:
            cache = Path(folder) / "hyvel"
            data, digest = self.archive(*entries)
            with self.assertRaises(SystemExit):
                ci.unpack_native(data + b"x", digest, cache, native, speech)
            with self.assertRaises(SystemExit):
                ci.unpack_native(data, digest, cache, speech, native)
            for names in [entries[1:], entries + ["../unexpected"], entries + ["classes.dex"]]:
                with self.subTest(names=names), self.assertRaises(SystemExit):
                    ci.unpack_native(*self.archive(*names), cache, native, speech)
            self.assertFalse(cache.exists())
            ci.unpack_native(data, digest, cache, native, speech)
            for name in entries:
                self.assertEqual((cache / name).read_text(), "test")
