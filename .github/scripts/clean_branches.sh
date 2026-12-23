#!/usr/bin/env bash
# Deletes the branches nobody needs any more. A branch goes when
#   - everything on it is on main, or its pull request was merged as it stands now, and
#   - nobody has pushed to it for IDLE_HOURS hours,
# or when .github/finished-branches.txt names it with the commit it is at.
# main, protected branches and branches with an open pull request always stay, and a branch
# that somebody pushes to meanwhile stays, too.
#
# Needs a full checkout (all branches), gh and GITHUB_REPOSITORY. DRY_RUN=1 only tells.
# Any error ends the run before the next branch is touched.
set -euo pipefail

idle=$(( ${IDLE_HOURS:-24} * 3600 ))
api() { gh api "repos/$GITHUB_REPOSITORY/$1" "${@:2}"; }

git fetch --quiet --prune origin '+refs/heads/*:refs/remotes/origin/*'
now=$(date +%s)
protected=$(api 'branches?protected=true&per_page=100' --paginate --jq '.[].name')
open=$(api 'pulls?state=open&per_page=100' --paginate --jq '.[] | .head.ref, .base.ref')
merged=$(api 'pulls?state=closed&per_page=100' --paginate \
  --jq '.[] | select(.merged_at) | "\(.head.ref) \(.head.sha)"')
finished=$(grep -v '^#' "$(dirname "$0")/../finished-branches.txt" || true)

gone=0 kept=0
while read -r sha branch; do
  if [ "$branch" = main ] || grep -qxF -- "$branch" <<<"$protected"; then continue; fi
  why=
  if grep -qxF -- "$branch" <<<"$open"; then
    :
  elif grep -qxF -- "$branch $sha" <<<"$finished"; then
    why='listed as finished'
  elif git merge-base --is-ancestor "$sha" origin/main; then
    why='all of it is on main'
  elif grep -qxF -- "$branch $sha" <<<"$merged"; then
    why='its pull request was merged'
  fi
  if [ -n "$why" ] && [ "$why" != 'listed as finished' ]; then
    # When it was last pushed to: the commits themselves may be older.
    pushed=$(api activity -X GET -f "ref=refs/heads/$branch" -f per_page=1 --jq '.[0].timestamp // empty')
    if [ -z "$pushed" ] || (( now - $(date -d "$pushed" +%s) < idle )); then why=; fi
  fi
  if [ -z "$why" ]; then
    kept=$((kept + 1))
    continue
  fi
  gone=$((gone + 1))
  echo "$branch was at $sha: $why"
  if [ -z "${DRY_RUN:-}" ]; then
    # (Only if it is still where it was looked at.)
    git push --quiet --force-with-lease="refs/heads/$branch:$sha" origin ":refs/heads/$branch"
  fi
done < <(git for-each-ref refs/remotes/origin --format='%(objectname) %(refname:lstrip=3)' | grep -v ' HEAD$')

echo "$gone ${DRY_RUN:+would be }deleted, $kept kept."
echo 'To bring one back: git push origin <commit>:refs/heads/<branch>'
