"""Repository contracts that generic workflow/secret/link linters do not cover."""
import hashlib
import re
import subprocess
import tomllib
from pathlib import Path

def require(condition, message):
    if not condition:
        raise SystemExit(message)


root = Path(__file__).resolve().parents[2]
config = tomllib.loads((root / "mise.toml").read_text())
require(config["tool_config"]["locked"], "Locked project tools required")
require(f'toolchain: "{config["tools"]["github:anomalyco/blood"]}"' in (root / "blood/workspace.blood").read_text(),
        "mise.toml and blood/workspace.blood name different versions of Blood")
typing = root / "data/typing"
sums = {path.name: hashlib.sha256(path.read_bytes()).hexdigest() for path in typing.iterdir() if path.name != "SHA256SUMS"}
require(sums == {name: digest for digest, name in map(str.split, (typing / "SHA256SUMS").read_text().splitlines())},
        "data/typing/SHA256SUMS has other files")
for workflow in (root / ".github/workflows").glob("*.yml"):
    for action in re.findall(r"uses:\s*([^\s#]+)", workflow.read_text()):
        require(re.fullmatch(r"[\w./-]+@[0-9a-f]{40}", action), f"Unpinned action: {action}")
private = subprocess.check_output(
    ["git", "ls-files", "--cached", "--ignored", "--exclude-from=.gitignore"], cwd=root, text=True
)
require(not private, f"Tracked files excluded by .gitignore:\n{private}")
paths = subprocess.check_output(["git", "ls-files", "-z"], cwd=root).decode().split("\0")
for relative in filter(None, paths):
    path = root / relative
    require(path.name not in {"Makefile", "justfile", "Justfile"}, relative)
    try:
        text = path.read_text()
    except UnicodeError:
        continue
    require(not re.search(r"discord(?:app)?\.com/channels/\d+/\d+", text), relative)
    require(not re.search(r"(?i)message[_ ]id[=: ]+\d{17,20}", text), relative)
    private = re.search(r"/home/(?!runner/)\w+/|/Users/\w+/|~/(?:work|worktrees|repos)/|~/\.local/share/hyvel", text)
    require(not private, f"{relative} names a folder of one computer: {private and private[0]}")
print("Repository contracts passed")
