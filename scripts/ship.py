"""Take one finished change through a protected squash merge and public release."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import re
import subprocess
import time

from scripts import release, updaters, version
from scripts.release import git, gh
from scripts.version import REPO, MANIFEST


def commit(title):
    branch = git("branch", "--show-current")
    if not branch or branch == "main":
        raise SystemExit("Use a topic branch based on public main")
    current = version.read(MANIFEST.read_text())
    text = current.notes.read_text().split("## Install", 1)[0].strip()
    if not text or release.MARKER in text:
        raise SystemExit(f"Write the changes above ## Install in {current.notes}")
    if git("status", "--porcelain"):
        git("add", "-A", "--", ":/")
        subprocess.run(["blood/tools/commit.sh", title], check=True)
    if git("status", "--porcelain"):
        raise SystemExit("Checkout changed while committing. Review it before shipping")
    return branch, git("rev-parse", "HEAD"), current, text


def pull_request(branch, head, title, text, base):
    pulls = json.loads(gh("pr", "list", "--base", "main", "--head", branch, "--state", "all",
                          "--json", "number,state,headRefOid,isCrossRepository,mergeCommit,url"))
    for pr in pulls:
        if not pr["isCrossRepository"] and pr["state"] == "MERGED" and pr["headRefOid"] == head:
            return pr["url"], pr["mergeCommit"]["oid"]
    if subprocess.run(["git", "merge-base", "--is-ancestor", base, head]).returncode or head == base:
        raise SystemExit("Update the topic branch with public main and resolve any conflicts before shipping")
    git("push", release.push_url(), f"{head}:refs/heads/{branch}")
    for pr in pulls:
        if not pr["isCrossRepository"] and pr["state"] == "OPEN":
            return pr["url"], None
    body = Path(".reports/ship.md")
    body.parent.mkdir(parents=True, exist_ok=True)
    body.write_text(text + "\n")
    url = gh("pr", "create", "--base", "main", "--head", branch, "--title", title, "--body-file", body)
    return url, None


class Unsettled(SystemExit):
    pass


def settled(url, head, final=False):
    for wait in (1, 2, 4, 8, 15):
        try:
            return review(url, head, final)
        except Unsettled:
            time.sleep(wait)
    review(url, head, final)


def review(url, head, final=False):
    number = int(url.rsplit("/", 1)[1])
    query = """
    query($number: Int!, $endCursor: String) {
      repository(owner: "notes-supply", name: "hyvel") {
        pullRequest(number: $number) {
          state isDraft baseRefName headRefOid mergeStateStatus reviewDecision
          reviewThreads(first: 100, after: $endCursor) {
            pageInfo { hasNextPage endCursor }
            nodes { isResolved comments(first: 1) { nodes { url } } }
          }
        }
      }
    }"""
    pages = json.loads(gh("api", "graphql", "--paginate", "--slurp", "-F", f"number={number}", "-f", f"query={query}"))
    if not pages:
        raise SystemExit(f"Could not read reviews of {url}")
    for page in pages:
        pr = page["data"]["repository"]["pullRequest"]
        if pr["state"] != "OPEN" or pr["isDraft"] or pr["baseRefName"] != "main":
            raise SystemExit(f"PR is closed, a draft or not for main. Check {url}")
        if pr["headRefOid"] != head:
            raise Unsettled(f"PR has another commit than the checked one. Check {url}")
        for thread in pr["reviewThreads"]["nodes"]:
            if not thread["isResolved"]:
                comments = thread["comments"]["nodes"]
                raise SystemExit(f"Resolve the review thread and rerun ship: {comments[0]['url'] if comments else url}")
        if pr["reviewDecision"] in ("CHANGES_REQUESTED", "REVIEW_REQUIRED"):
            raise SystemExit(f"Review needs attention on {url}")
        status = pr["mergeStateStatus"]
        if status in ("DIRTY", "BEHIND") or (final and status not in ("CLEAN", "UNSTABLE", "HAS_HOOKS")):
            raise (Unsettled if status in ("BLOCKED", "UNKNOWN") else SystemExit)(f"Merge state {status}. Check branch protection and conflicts on {url}")


def watch(sha, event):
    run = str(release.ci_run(sha, event, patience=90)["databaseId"])
    if subprocess.run(["gh", "run", "watch", run, "--exit-status", "--compact"],
                      env=dict(os.environ, GH_REPO=REPO)).returncode:
        raise SystemExit(f"CI failed or disconnected. Inspect {release.URL}/actions/runs/{run} and rerun ship")


def codex(url, head, begin=180, finish=900):
    number = url.rsplit("/", 1)[1]
    print("Waiting for Codex to review", head[:9], flush=True)
    start = time.monotonic()
    while True:
        begun = False
        for comment in sum(json.loads(gh("api", "--paginate", "--slurp", f"repos/{REPO}/issues/{number}/comments?per_page=100")), []):
            state = re.search(r"<!-- codex-review-state:v1 (\{.*\}) -->", comment["body"])
            if comment["user"]["login"] != "chatgpt-codex-connector[bot]" or not state:
                continue
            seen = json.loads(state[1])["code_review"]
            if seen["commit_sha"] != head:
                continue
            if seen["status"] == "completed":
                return
            if seen["status"] == "failed":
                raise SystemExit(f"Codex could not review this commit, perhaps because its limit is used up. Comment @codex review on {url}, "
                                 "or merge it yourself, and rerun ship")
            begun = True
        if time.monotonic() - start >= (finish if begun else begin):
            raise SystemExit(f"Codex has not {'finished' if begun else 'begun'} its review. Comment @codex review on {url} and rerun ship")
        time.sleep(5)


def ready(url, head):
    print(url, flush=True)
    settled(url, head)
    codex(url, head)
    settled(url, head)
    watch(head, "pull_request")
    checks = json.loads(gh("pr", "checks", url, "--required", "--json", "name,state,workflow"))
    if (not any(c["name"] == "CI gate" and c["workflow"] == "CI" for c in checks)
            or any(c["state"] != "SUCCESS" for c in checks)):
        raise SystemExit(f"All required checks including CI gate must pass on {url}")
    settled(url, head, final=True)


def merge(url, head):
    ready(url, head)
    gh("pr", "merge", url, "--squash", "--match-head-commit", head)
    merged = json.loads(gh("pr", "view", url, "--json", "state,mergeCommit,headRefOid"))
    if merged["state"] != "MERGED" or merged["headRefOid"] != head:
        raise SystemExit(f"Could not confirm the merge of {url}")
    return merged["mergeCommit"]["oid"]


def ship(title):
    release.credentials()
    if not os.getenv("HYVEL_GIPHY_API_KEY"):
        release.setting("HYVEL_GIPHY_KEY_FILE")
    remote = release.refs()
    base = remote["refs/heads/main"]
    release.fetch([base])
    branch, head, current, text = commit(title)
    feed = json.loads(gh("api", f"repos/{REPO}/releases?per_page=30"))
    builds = release.updater_refs(remote, current, head, feed)
    if git("rev-parse", f"{base}^{{tree}}") != git("rev-parse", f"{head}^{{tree}}"):
        current.follows(release.at(base))
        if release.tag_commit(remote, current.tag):
            raise SystemExit(f"Tag {current.tag} already exists. Run mise run version X.Y.Z")
    url, merged = pull_request(branch, head, title, text, base)
    with ThreadPoolExecutor(1) as pool:
        warm = pool.submit(updaters.compile_all, builds, release.cache_dir())
        if not merged:
            merged = merge(url, head)
        release.fetch([merged])
        if git("rev-parse", f"{merged}^{{tree}}") != git("rev-parse", f"{head}^{{tree}}"):
            raise SystemExit("The merged tree differs from the checked branch. Inspect main before releasing")
        watch(merged, "push")
        warm.result()
    release.release("ship", Path(".reports/releases"), expected=merged)


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("title")
    ship(parser.parse_args().title)
