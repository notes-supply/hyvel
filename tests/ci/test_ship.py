from contextlib import chdir
import json
from pathlib import Path
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from zipfile import ZipFile

from scripts import release, ship, version
from tools.ci import release_verify


class Promotion(unittest.TestCase):
    def setUp(self):
        self.folder = Path(self.enterContext(TemporaryDirectory()))
        self.current = version.Version("1.2.3-alpha", 200)
        assets = self.folder / "assets"
        assets.mkdir()
        (self.folder / "notes.md").write_text("Notes\n")
        for name in (self.current.apk, "manifest.json", "SHA256SUMS", "from-199.patch", "from-198.patch", "from-197.patch", "full.patch"):
            (assets / name).write_text(name)
        entry = json.loads(release.simulate(self.folder, self.current, []).read_text())[0]
        self.draft = dict(tagName=self.current.tag, name="Hyvel 1.2.3-alpha for Android",
                          isDraft=True, isPrerelease=True, body=entry["body"], assets=entry["assets"])

    def test_resume_only_missing_uploads_then_check_public(self):
        missing = self.draft["assets"][0]["name"]
        partial = dict(self.draft, assets=self.draft["assets"][1:])
        published = dict(self.draft, isDraft=False)
        with patch.object(release, "view", side_effect=[partial, self.draft, published, published]), \
                patch.object(release, "gh", return_value=json.dumps([self.draft])) as gh:
            release.publish(self.folder, self.current)
            gh.assert_any_call("release", "upload", self.current.tag, self.folder / "assets" / missing)
            gh.assert_any_call("release", "edit", self.current.tag, "--draft=false", "--prerelease")
            gh.reset_mock()
            release.publish(self.folder, self.current)
            self.assertEqual([c.args[:2] for c in gh.call_args_list], [("release", "list")])

    def test_refuse_mismatched_draft_before_publishing(self):
        bad = dict(self.draft["assets"][0], digest="sha256:incorrect")
        for change in (dict(assets=[bad]), dict(body="changed"), dict(isPrerelease=False),
                       dict(assets=self.draft["assets"] * 2), dict(tagName="another")):
            with self.subTest(change=change), patch.object(release, "view", return_value=dict(self.draft, **change)), \
                    patch.object(release, "gh", return_value=json.dumps([self.draft])) as gh:
                with self.assertRaises(SystemExit):
                    release.publish(self.folder, self.current)
                self.assertEqual(gh.call_count, 1)

    def test_resume_an_empty_starter_left_by_an_interrupted_upload(self):
        asset = dict(self.draft["assets"][0], state="starter", size=0, digest=None, apiUrl="https://example.org/1")
        partial = dict(self.draft, assets=[asset])
        with patch.object(release, "view", side_effect=[partial, self.draft, dict(self.draft, isDraft=False)]), \
                patch.object(release, "gh", return_value=json.dumps([self.draft])) as gh:
            release.publish(self.folder, self.current)
            gh.assert_any_call("api", "--method", "DELETE", f"repos/{release.REPO}/releases/assets/1")

    def test_every_field_read_by_the_updater_must_match(self):
        actual = release.entry(self.folder, self.current)
        actual["assets"].reverse()
        release.check_feed(self.folder, self.current, actual)
        for key in ("draft", "prerelease", "tag_name", "body"):
            with self.subTest(key=key), self.assertRaises(SystemExit):
                release.check_feed(self.folder, self.current, dict(actual, **{key: "changed"}))
        for key in ("name", "state", "size", "digest", "browser_download_url"):
            with self.subTest(key=key), patch.dict(actual["assets"][0], {key: "changed"}), self.assertRaises(SystemExit):
                release.check_feed(self.folder, self.current, actual)

    def test_patches_follow_the_last_three_public_builds_even_on_retry(self):
        def previous(code):
            version_name = f"1.0.{code}-alpha"
            apk = f"hyvel-{version_name}-{code}.apk"
            return dict(tag_name="v" + version_name, draft=False, assets=[dict(name=apk, state="uploaded", size=123,
                        browser_download_url=f"{release.URL}/releases/download/v{version_name}/{apk}")])

        feed = [release.entry(self.folder, self.current), dict(previous(201), draft=True),
                *(previous(n) for n in range(199, 195, -1))]
        bases = release.patches.bases(feed, self.current)
        self.assertEqual(set(bases), {"from-199.patch", "from-198.patch", "from-197.patch", "full.patch"})
        with patch.dict(feed[2]["assets"][0], browser_download_url="https://example.org/other"), self.assertRaises(SystemExit):
            release.patches.bases(feed, self.current)

    def test_remote_tag_never_moves(self):
        remote = {"refs/heads/main": "main", "refs/tags/" + self.current.tag: "wrong"}
        with patch.object(release, "refs", return_value=remote), patch.object(release, "git") as git:
            with self.assertRaises(SystemExit):
                release.ensure_tag(self.current, "main")
            git.assert_not_called()

    def test_archive_must_match_github_and_contain_only_the_apk(self):
        source = dict(repository=release.REPO, run="42", commit="a", tag=self.current.tag, artifact_id=1)
        archive = self.folder / "source-artifact.zip"
        for extra, digest in [(False, "bad"), (True, None)]:
            with ZipFile(archive, "w") as zipped:
                zipped.writestr("app-release-unsigned.apk", b"bytes")
                if extra:
                    zipped.writestr("unexpected", b"")
            source["artifact_digest"] = digest or "sha256:" + release.sha256(archive)
            with self.assertRaises(SystemExit):
                release_verify.download(source, self.folder, keep=True)
            self.assertFalse((self.folder / "apks").exists())

    def test_wrong_workflow_event_or_commit(self):
        candidate = dict(path=".github/workflows/ci.yml", head_branch="main", event="push", conclusion="success",
                         head_repository={"full_name": release.REPO}, head_sha="sha")
        for change in (dict(path="different"), dict(event="pull_request"), dict(head_branch="topic"),
                       dict(conclusion="failure"), dict(head_sha="other"), dict(head_repository={"full_name": "fork"})):
            with self.subTest(change=change), patch("subprocess.check_output", return_value=json.dumps(dict(candidate, **change))):
                with self.assertRaises(SystemExit):
                    release_verify.source(release.REPO, "42", self.current.tag, "sha", "sha")

    def test_simulation_omits_drafts_and_the_current_release_on_retry(self):
        feed = [{"tag_name": self.current.tag, "draft": False}, {"tag_name": "other", "draft": True}]
        feed.extend({"tag_name": str(i), "draft": False} for i in range(30))
        result = json.loads(release.simulate(self.folder, self.current, feed).read_text())
        self.assertEqual(result[0]["assets"], self.draft["assets"])
        self.assertEqual(result[1:], feed[2:31])

    def test_public_download_mismatch_fails(self):
        def download(url, dest):
            dest.write_text(json.dumps([release.entry(self.folder, self.current)]))

        with patch.object(release, "download", download), patch.object(release.updaters, "check"):
            with self.assertRaisesRegex(SystemExit, "Public download differs"):
                release.consumer(self.folder, self.current, {})

    def test_the_public_feed_may_take_a_moment_to_lead_with_the_release(self):
        ours = release.entry(self.folder, self.current)
        old = dict(ours, tag_name="v0.0.1-alpha")
        feeds = iter([[old], [old], [ours, old]])
        files = {a.name: a.read_bytes() for a in (self.folder / "assets").iterdir()}

        def download(url, dest):
            if dest.name == "feed.json":
                dest.write_text(json.dumps(next(feeds)))
            else:
                dest.write_bytes(files[dest.name])

        with patch.object(release, "download", download), patch.object(release.time, "sleep") as slept, \
                patch.object(release.updaters, "check") as checked:
            release.consumer(self.folder, self.current, {})
        self.assertEqual(slept.call_count, 2)
        checked.assert_called_once()

    def test_a_run_may_take_a_moment_to_register(self):
        run = json.dumps([{"databaseId": 7, "conclusion": ""}])
        with patch.object(release, "gh", side_effect=["[]", "[]", run]) as gh, patch.object(release.time, "sleep"):
            self.assertEqual(release.ci_run("a", patience=60)["databaseId"], 7)
            self.assertEqual(gh.call_count, 3)
            self.assertIn("main", gh.call_args.args)
        with patch.object(release, "gh", return_value="[]") as gh, self.assertRaisesRegex(SystemExit, "not registered"):
            release.ci_run("a", "pull_request")
        self.assertNotIn("main", gh.call_args.args)


class Driver(unittest.TestCase):
    url = release.URL + "/pull/1"

    def setUp(self):
        self.enterContext(patch.object(ship.time, "sleep"))
        self.enterContext(patch.object(release, "ci_run", return_value={"databaseId": 7}))
        self.codex = self.enterContext(patch.object(ship, "codex", wraps=ship.codex))
        self.codex.side_effect = lambda *_: None

    def page(self, **changes):
        pr = dict(state="OPEN", isDraft=False, baseRefName="main", headRefOid="head", reviewDecision=None,
                  reviewThreads={"nodes": []}, mergeStateStatus="CLEAN")
        return {"data": {"repository": {"pullRequest": dict(pr, **changes)}}}

    def test_no_merge_on_new_thread_changed_head_conflict_or_failed_review(self):
        threads = {"nodes": [{"isResolved": False, "comments": {"nodes": [{"url": "thread"}]}}]}
        gate = json.dumps([dict(workflow="CI", name="CI gate", state="SUCCESS")])
        for page in (self.page(reviewThreads=threads), self.page(headRefOid="new"), self.page(mergeStateStatus="DIRTY"),
                     self.page(reviewDecision="CHANGES_REQUESTED"), self.page(mergeStateStatus="BEHIND")):
            with self.subTest(page=page), patch("subprocess.run") as watch, patch.object(ship, "gh", side_effect=[
                    *[json.dumps([self.page()])] * 2, gate, *[json.dumps([self.page(), page])] * 6]) as gh:
                watch.return_value.returncode = 0
                with self.assertRaises(SystemExit):
                    ship.merge(self.url, "head")
                self.assertFalse(any(c.args[:2] == ("pr", "merge") for c in gh.call_args_list))

    def test_failed_checks_stop_before_merge(self):
        with patch("subprocess.run") as watch, patch.object(ship, "gh", return_value=json.dumps([self.page()])) as gh:
            watch.return_value.returncode = 1
            with self.assertRaisesRegex(SystemExit, "CI failed"):
                ship.merge(self.url, "head")
            self.assertEqual(gh.call_count, 2)

    def said(self, status, sha="head", login="chatgpt-codex-connector[bot]"):
        state = json.dumps({"code_review": {"commit_sha": sha, "status": status}, "security_review": {"status": None}})
        return json.dumps([[{"user": {"login": "someone"}, "body": "Hello"}],
                           [{"user": {"login": login}, "body": f"<!-- summary -->\n<!-- codex-review-state:v1 {state} -->\nText"}]])

    def test_codex_must_have_reviewed_exactly_this_commit(self):
        self.codex.side_effect = None
        with patch.object(ship, "gh", side_effect=["[[]]", self.said("completed", "old"), self.said("running"), self.said("completed")]) as gh:
            ship.codex(self.url, "head")
            self.assertEqual(gh.call_count, 4)
            self.assertIn("/issues/1/comments", gh.call_args.args[-1])

    def test_a_review_that_failed_never_came_or_is_not_from_codex_stops_the_merge(self):
        self.codex.side_effect = None
        for said, message, calls in ((self.said("failed"), "could not review", 1), ("[[]]", "has not begun", 4),
                                     (self.said("completed", login="someone"), "has not begun", 4),
                                     (self.said("completed", "old"), "has not begun", 4), (self.said("running"), "has not finished", 6)):
            with self.subTest(message), patch.object(ship, "gh", return_value=said) as gh, \
                    patch.object(ship.time, "monotonic", side_effect=range(0, 1000, 10)):
                with self.assertRaisesRegex(SystemExit, message):
                    ship.codex(self.url, "head", begin=40, finish=60)
                self.assertEqual(gh.call_count, calls)

    def test_what_codex_found_stops_the_merge_before_ci_is_waited_for(self):
        found = self.page(reviewThreads={"nodes": [{"isResolved": False, "comments": {"nodes": [{"url": "finding"}]}}]})
        with patch("subprocess.run") as watch, patch.object(ship, "gh", side_effect=[json.dumps([self.page()]), json.dumps([found])]):
            with self.assertRaisesRegex(SystemExit, "finding"):
                ship.merge(self.url, "head")
            self.codex.assert_called_once_with(self.url, "head")
            watch.assert_not_called()

    def test_green_pr_merges_only_checked_head(self):
        gate = [dict(workflow="CI", name="CI gate", state="SUCCESS")]
        merged = dict(state="MERGED", headRefOid="head", mergeCommit={"oid": "merged"})
        with patch("subprocess.run") as watch, patch.object(ship, "gh", side_effect=[
                json.dumps(v) for v in ([self.page()], [self.page()], gate, [self.page()], "", merged)]) as gh:
            watch.return_value.returncode = 0
            self.assertEqual(ship.merge(self.url, "head"), "merged")
            gh.assert_any_call("pr", "merge", self.url, "--squash", "--match-head-commit", "head")

    def test_the_run_of_the_checked_head_is_waited_for_and_then_its_gate_must_be_there(self):
        for gate in ([], [dict(workflow="CI", name="CI gate", state="FAILURE")], [dict(workflow="Other", name="CI gate", state="SUCCESS")]):
            with self.subTest(gate), patch("subprocess.run") as watch, patch.object(ship, "gh", side_effect=[
                    *[json.dumps([self.page()])] * 2, json.dumps(gate)]):
                watch.return_value.returncode = 0
                with self.assertRaisesRegex(SystemExit, "CI gate must pass"):
                    ship.merge(self.url, "head")
                release.ci_run.assert_called_with("head", "pull_request", patience=90)
                self.assertEqual(watch.call_args.args[0][:4], ["gh", "run", "watch", "7"])

    def test_github_may_need_a_moment_after_a_push_and_after_the_gate(self):
        late = [self.page(headRefOid="old")], [self.page(mergeStateStatus="UNKNOWN")], [self.page(mergeStateStatus="BLOCKED")], [self.page()]
        with patch.object(ship, "gh", side_effect=map(json.dumps, late)) as gh:
            ship.settled(self.url, "head", final=True)
            self.assertEqual(gh.call_count, 4)
        for page, calls in ((self.page(headRefOid="new"), 6), (self.page(mergeStateStatus="BLOCKED"), 6), (self.page(mergeStateStatus="DIRTY"), 1)):
            with self.subTest(page=page), patch.object(ship, "gh", return_value=json.dumps([page])) as gh:
                with self.assertRaises(SystemExit):
                    ship.settled(self.url, "head", final=True)
                self.assertEqual(gh.call_count, calls)

    def test_an_optional_check_that_still_runs_does_not_stop_the_merge(self):
        for status, merges in (("CLEAN", True), ("UNSTABLE", True), ("BLOCKED", False), ("BEHIND", False), ("UNKNOWN", False)):
            page = [{"data": {"repository": {"pullRequest": dict(
                state="OPEN", isDraft=False, baseRefName="main", headRefOid="a", reviewDecision=None,
                reviewThreads={"nodes": []}, mergeStateStatus=status)}}}]
            with self.subTest(status), patch.object(ship, "gh", return_value=json.dumps(page)):
                if merges:
                    ship.review("https://github.com/notes-supply/hyvel/pull/1", "a", final=True)
                else:
                    with self.assertRaises(SystemExit):
                        ship.review("https://github.com/notes-supply/hyvel/pull/1", "a", final=True)

    def test_new_pull_request_uses_a_body_file_and_explicit_public_remote(self):
        with chdir(self.enterContext(TemporaryDirectory())), patch.object(ship, "gh", side_effect=["[]", self.url]) as gh, \
                patch.object(release, "push_url", return_value=release.URL), patch.object(ship, "git") as git, \
                patch("subprocess.run") as check:
            check.return_value.returncode = 0
            self.assertEqual(ship.pull_request("topic", "head", "Title", "body", "main"), (self.url, None))
            git.assert_called_once_with("push", release.URL, "head:refs/heads/topic")
            self.assertEqual(gh.call_args.args[-2], "--body-file")
            self.assertEqual(gh.call_args.args[-1].read_text(), "body\n")

    def test_driver_resumes_a_merge_without_pushing_or_merging_again(self):
        old = {"state": "MERGED", "isCrossRepository": False, "headRefOid": "head", "url": self.url,
               "mergeCommit": {"oid": "merged"}}
        with patch.object(ship, "gh", return_value=json.dumps([old])) as gh, patch.object(ship, "git") as git:
            self.assertEqual(ship.pull_request("topic", "head", "Title", "body", "merged"), (self.url, "merged"))
            git.assert_not_called()
            self.assertEqual(gh.call_count, 1)

    def test_disabled_or_private_push_remote_is_not_used(self):
        with patch.object(release, "git", side_effect=["origin\npublic", "private", "disabled"]):
            with self.assertRaises(SystemExit):
                release.push_url()
        with patch.object(release, "git", side_effect=["origin\npublic", "private", release.URL]):
            self.assertEqual(release.push_url(), release.URL)
