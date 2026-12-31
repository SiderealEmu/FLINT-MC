#!/usr/bin/env bash
# Puts a numbered release together as a draft: the files of the development build, as they are,
# with the notes of docs/releases. Nobody sees a draft but who may write to the repository, and
# it sets no tag. The owner reads it on the Releases page and presses "Publish" (or deletes it).
#   .github/scripts/draft_release.sh 0.9.0 [commit]
# With a commit it takes the files of the development build that was made from that one, so main
# can go on while somebody tries it. (GitHub keeps them for 90 days.) A release with only repairs
# is made beside main, on a branch whose ci.yml checks and builds it as main is, and is merged into
# main before this: its job "release build" stands for the development build.
# The files are not built anew: those of a development build have passed every check on all
# systems. A number is given once: with a tag, a release or a draft of that number there
# already, nothing happens.
#
# Needs GH_TOKEN (contents: write, and actions: read for a commit) and GITHUB_REPOSITORY, on Linux
# with an x86-64 processor. For a commit also Rust and all of main's history.
# DRY_RUN=1 does all of it but the draft, and prints the notes.
# PUBLISH=1 also publishes the draft, once GitHub is seen to hold the files that were checked. GitHub
# lets no workflow set a tag on a commit whose workflow files are not main's, so that is looked at first.
set -euo pipefail
version="${1:-}"
[[ "$version" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "Which version? Like this: $0 0.9.0"; exit 1; }
wanted="${2:-}"
[[ -z "$wanted" || "$wanted" =~ ^[0-9a-f]{7,40}$ ]] || { echo "Which commit? Like this: $0 0.9.0 58e783eb"; exit 1; }
tag="v$version"
notes="docs/releases/${version%.0}-notes.md"
page="https://github.com/$GITHUB_REPOSITORY"
api() { gh api "repos/$GITHUB_REPOSITORY/$1" "${@:2}"; }
stop() { echo "::error::$*"; exit 1; }

[ -f "$notes" ] || stop "There is no $notes."
[ -z "$(api "git/matching-refs/tags/$tag" --jq ".[] | select(.ref == \"refs/tags/$tag\") | .ref")" ] || stop "The tag $tag is there already."
[ -z "$(api 'releases?per_page=100' --jq ".[] | select(.tag_name == \"$tag\") | .html_url")" ] || stop "There is a release or a draft of $tag already."

work="$(mktemp -d)"
mkdir "$work/files"
sums() { (cd "$work/files" && sha256sum -- * | awk '{print "sha256:" $1, $2}' | sort); }
if [ -z "$wanted" ]; then
  # The development build of now, and the commit it was made from.
  commit="$(api git/ref/tags/dev-build --jq .object.sha)"
  api releases/tags/dev-build --jq '.assets[] | "\(.digest) \(.name)"' | sort > "$work/held"
  while read -r _ name; do
    curl -fsSL --retry 5 -o "$work/files/$name" "$page/releases/download/dev-build/$name"
  done < "$work/held"
  sums | diff - "$work/held" || stop "The files are not those of the development build. Was a new one published just now? Try again."
else
  # An earlier one: what the run of main has kept that published it.
  commit="$(git rev-parse --verify -q "$wanted^{commit}")" || stop "There is no commit $wanted."
  git merge-base --is-ancestor "$commit" HEAD || stop "$wanted is not a commit of main."
  [ -z "${PUBLISH:-}" ] || git diff --quiet "$commit" HEAD -- .github/workflows \
    || stop "The workflow files of $wanted are not main's: GitHub would not let this publish it."
  run=
  for id in $(api "actions/workflows/ci.yml/runs?head_sha=$commit&event=push" --jq '.workflow_runs[].id'); do
    [ "$(api "actions/runs/$id/jobs?per_page=100" --jq 'any(.jobs[]; (.name == "development build" or .name == "release build") and .conclusion == "success")')" != true ] || run=$id
  done
  [ -n "$run" ] || stop "No development or release build was made from $wanted: not every check has passed there."
  gh run download "$run" --repo "$GITHUB_REPOSITORY" --pattern 'flint-*' --dir "$work/builds"
  for system in linux-x86_64 linux-arm64 macos-arm64; do
    install -m 755 "$work/builds/flint-$system/flint" "$work/files/flint-$system"
  done
  install -m 755 "$work/builds/flint-windows-x86_64/flint.exe" "$work/files/flint-windows-x86_64.exe"
  git worktree add -q --detach "$work/source" "$commit"
  # (Until December 31, 2026 the two pages were beside LICENSE, not in docs/.)
  (cd "$work/source" && { [ ! -f docs/LICENSING.md ] || cd docs; } && cp "$work/source/LICENSE" LICENSING.md "$work/files/" \
    && { cat THIRD_PARTY_NOTICES.md; echo; "$work/source/.github/scripts/library_licenses.py"; } > "$work/files/THIRD_PARTY_NOTICES.md")
  git worktree remove --force "$work/source"
  sums > "$work/held"
  later="$(git log --no-merges --format='  %h %s' "$commit..HEAD" -- "$notes" docs/getting-started.md)"
  [ -z "$later" ] || echo "--- The notes or the guide have changed since that build. Do they tell of something it has not got?
$later
---"
fi
for name in flint-windows-x86_64.exe flint-macos-arm64 flint-linux-x86_64 flint-linux-arm64 LICENSE LICENSING.md THIRD_PARTY_NOTICES.md; do
  [ -s "$work/files/$name" ] || stop "The build has no $name."
done
# (Each server names the commit it was made from.)
for server in "$work"/files/flint-*; do
  grep -qaF "${commit:0:8}" "$server" || stop "$(basename "$server") was not made from ${commit:0:8}."
done
chmod +x "$work"/files/flint-linux-x86_64
says="$("$work/files/flint-linux-x86_64" --version)"
[[ "$says" == "Flint $version (commit ${commit:0:8},"* ]] || stop "The build of ${commit:0:8} says it is: $says"

# The notes: what is filled in on release day, and links that also work outside the repository.
grep -qi 'draft' "$notes" && final=no || final=yes
checksums="$(cd "$work/files" && sha256sum -- flint-*)"
python3 - "$notes" "$page" "$commit" "$checksums" > "$work/notes.md" <<'END'
import os, re, sys
path, page, commit, sums = sys.argv[1:]
text = open(path, encoding="utf-8").read()
# (The release has its title already.)
text = re.sub(r"\A# .*\n+", "", text)
def link(m):
    to = m.group(1)
    if re.match(r"[a-z]+:|#", to):
        return m.group(0)
    file, _, part = to.partition("#")
    file = os.path.normpath(os.path.join(os.path.dirname(path), file))
    if not os.path.exists(file):
        sys.exit(f"{path} links to {to}, which does not exist")
    return f"]({page}/blob/main/{file}{'#' + part if part else ''})"
text = re.sub(r"\]\(([^)\s]+)\)", link, text)
for name, value in {"[commit]": f"[`{commit[:8]}`]({page}/tree/{commit})", "[checksums]": f"```\n{sums}\n```"}.items():
    if name not in text:
        sys.exit(f"{path} has no {name} to fill in")
    text = text.replace(name, value)
# (A release page breaks a line wherever the file does: every paragraph on one line.)
lines, code = [], False
for line in text.split("\n"):
    fence = line.startswith("```")
    goes_on = lines and lines[-1] and line and not (code or fence) and not re.match(r"\s*([-*] |\d+\. |[|>#])", line) and not re.match(r"[|#`]", lines[-1])
    if goes_on:
        lines[-1] += " " + line.strip()
    else:
        lines.append(line)
    code ^= fence
print("\n".join(lines), end="")
END
title="$(sed -n '1s/^# //p' "$notes")"

if [ -n "${DRY_RUN:-}" ]; then
  cat "$work/notes.md"
  echo "--- Only a try: no draft was made. It would be \"$title\", $tag at $commit, with:"
  cat "$work/held"
  [ "$final" = yes ] || echo "--- $notes still says that it is a draft: that has to go first."
  exit 0
fi
[ "$final" = yes ] || stop "$notes still says that it is a draft."

gh release create "$tag" --repo "$GITHUB_REPOSITORY" --draft --latest --target "$commit" \
  --title "$title" --notes-file "$work/notes.md" "$work"/files/*
# What GitHub holds must be what was checked.
gh release view "$tag" --repo "$GITHUB_REPOSITORY" --json assets --jq '.assets[] | "\(.digest) \(.name)"' | sort | diff "$work/held" -
if [ -z "${PUBLISH:-}" ]; then
  echo "The draft of $title is on $page/releases. It is out once somebody presses Publish there."
  exit 0
fi
gh release edit "$tag" --repo "$GITHUB_REPOSITORY" --draft=false --latest
[ "$(api "git/ref/tags/$tag" --jq .object.sha)" = "$commit" ] || stop "$title is out, but the tag $tag does not name $commit."
[ "$(api releases/latest --jq .tag_name)" = "$tag" ] || stop "$title is out, but it is not the latest release."
echo "$title is out: $page/releases/tag/$tag"
