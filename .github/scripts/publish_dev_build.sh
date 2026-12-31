#!/usr/bin/env bash
# Publishes the servers a full green run of main has built as the development build on the
# Releases page: one pre-release whose tag, dev-build, always names the commit it was made
# from. The new one is put together as a draft first and then takes the old one's place, so
# nobody downloads half of each.
#   .github/scripts/publish_dev_build.sh <folder of the run's artifacts>
# Needs GH_TOKEN (contents: write), GITHUB_REPOSITORY and GITHUB_SHA, and Rust for the licenses.
set -euo pipefail
TAG=dev-build
DRAFT=dev-build-next
export GH_REPO="$GITHUB_REPOSITORY"

# Fixed names, so that https://github.com/<repo>/releases/download/dev-build/<name> stays.
files="$(mktemp -d)"
for system in linux-x86_64 linux-arm64 macos-arm64; do
  install -m 755 "$1/flint-$system/flint" "$files/flint-$system"
done
install -m 755 "$1/flint-windows-x86_64/flint.exe" "$files/flint-windows-x86_64.exe"
cp LICENSE docs/LICENSING.md "$files/"
# With the licenses of the libraries inside the servers, which their authors ask to pass on.
{ cat docs/THIRD_PARTY_NOTICES.md; echo; .github/scripts/library_licenses.py; } > "$files/THIRD_PARTY_NOTICES.md"

# How the second commit stands to the first: ahead, behind, identical or diverged; none when
# GitHub does not know one of them or they have nothing in common. Any other error ends the job.
standing() {
  local said
  if said="$(gh api "repos/$GITHUB_REPOSITORY/compare/$1...$2" --jq .status 2>&1)"; then
    echo "$said"
  elif [[ "$said" == *"HTTP 404"* ]]; then
    echo none
  else
    echo "$said" >&2
    return 1
  fi
}

# Is the commit part of main as it is now? (After its history was rewritten, an old one is not.)
main="$(standing "$GITHUB_SHA" main)"
if [ "$main" != ahead ] && [ "$main" != identical ]; then
  echo "::warning::$GITHUB_SHA is not a commit of main any more ($main): nothing is published."
  exit 0
fi
# An old run that is started again must not replace a newer build. (A build of a commit that is
# no longer on main always makes way.)
if old="$(gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/$TAG" --jq .object.sha 2>/dev/null)"; then
  order="$(standing "$old" "$GITHUB_SHA")"
  if [ "$order" != ahead ] && [ "$order" != identical ]; then
    main="$(standing "$old" main)"
    if [ "$main" = ahead ] || [ "$main" = identical ]; then
      echo "The published build ($old) is not older than $GITHUB_SHA ($order): nothing to do."
      exit 0
    fi
  fi
fi

cat > "$files.md" <<END
The newest build of \`main\` that passed every check, replaced by each newer one. It is a
development build, not a stable version.

Commit: $GITHUB_SHA

| System | File |
| --- | --- |
| Linux, x86-64 | \`flint-linux-x86_64\` |
| Linux, ARM64 | \`flint-linux-arm64\` |
| Windows, x86-64 | \`flint-windows-x86_64.exe\` |
| macOS, Apple silicon | \`flint-macos-arm64\` |

On Linux and macOS, make the file runnable first: \`chmod +x flint-*\`. Flint downloads
Minecraft's official server files from Mojang at its first start; they are not part of these files.
Flint is under the GNU AGPL, version 3 (\`LICENSE\`; \`LICENSING.md\` has the details), and its source code
is at https://github.com/$GITHUB_REPOSITORY/tree/$GITHUB_SHA.
\`THIRD_PARTY_NOTICES.md\` has the licenses of the libraries inside Flint.
END

# (A draft can be left over from a run that broke off.)
gh release delete "$DRAFT" --yes 2>/dev/null || true
gh release create "$DRAFT" --draft --prerelease --target "$GITHUB_SHA" \
  --title "Development build ${GITHUB_SHA:0:8}" --notes-file "$files.md" "$files"/*

# What GitHub holds must be what was built.
(cd "$files" && sha256sum -- * | awk '{print "sha256:" $1, $2}' | sort) > "$files.built"
gh release view "$DRAFT" --json assets --jq '.assets[] | "\(.digest) \(.name)"' | sort > "$files.held"
diff "$files.built" "$files.held"

if gh release view "$TAG" > /dev/null 2>&1; then
  gh release delete "$TAG" --cleanup-tag --yes
fi
for try in 1 2 3; do
  if gh release edit "$DRAFT" --tag "$TAG" --target "$GITHUB_SHA" --prerelease --draft=false; then break; fi
  [ "$try" != 3 ] || exit 1
  sleep 10
done
now="$(gh api "repos/$GITHUB_REPOSITORY/git/ref/tags/$TAG" --jq .object.sha)"
[ "$now" = "$GITHUB_SHA" ] || { echo "The tag $TAG names $now, not $GITHUB_SHA"; exit 1; }
cat "$files.held"
