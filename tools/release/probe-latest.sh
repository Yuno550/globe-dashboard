#!/usr/bin/env bash
# What the app's update check sees now: GitHub's newest published release of
# the repo named in crates/server/src/update.rs (REPO), or "no release yet".
# Fails only when the answer can't be read; a 404 (no release) is fine.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
repo=$(grep -m1 '^pub const REPO' "$here/../../crates/server/src/update.rs" | sed 's/.*"\(.*\)".*/\1/')
url="https://api.github.com/repos/$repo/releases/latest"
echo "update check: $url"
auth=()
if [ -n "${GITHUB_TOKEN:-}" ]; then auth=(-H "Authorization: Bearer $GITHUB_TOKEN"); fi
code=$(curl -s -o latest.json -w '%{http_code}' -m 30 -H 'Accept: application/vnd.github+json' -H 'X-GitHub-Api-Version: 2022-11-28' "${auth[@]}" "$url")
echo "answer: $code"
case "$code" in
  404) echo "no published release yet: the app shows no update note"; exit 0 ;;
  200) ;;
  403|429)
    # GitHub's limit for unsigned asks is shared by everyone on the runner's address.
    if grep -qi 'rate limit' latest.json; then
      echo "::warning::GitHub's rate limit answered, not the release list; nothing to check this time"
      exit 0
    fi
    head -c 300 latest.json; echo; exit 1 ;;
  *) head -c 300 latest.json; echo; exit 1 ;;
esac
python3 - <<'PY'
import json, re
d = json.load(open("latest.json"))
tag = d.get("tag_name", "")
ver = tag.lstrip("vV")
print("newest release:", tag, "·", d.get("published_at"), "·", d.get("html_url"))
names = [a["name"] for a in d.get("assets", [])]
for a in d.get("assets", []):
    print("  ", a["name"], a.get("size"), a.get("digest", ""))
assert re.match(r"^\d+(\.\d+){0,2}(-[0-9A-Za-z.-]+)?$", ver), f"tag {tag!r} isn't a version the app can read"
want = [f"northern-lights-{ver}-windows-x64-setup.exe", f"northern-lights-full-{ver}-windows-x64-setup.exe", "SHA256SUMS.txt"]
missing = [n for n in want if n not in names]
print("missing for the in-app update:", missing or "nothing")
PY
