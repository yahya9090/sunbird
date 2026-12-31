#!/usr/bin/env bash
set -euo pipefail

# Dynamically rebase/re-apply patches/*.patch onto upstream/main (sunbird-tools/sunbird).
# Usage:
#   ./scripts/sync-patches.sh           # fetch upstream, rebuild 'patched' branch locally
#   ./scripts/sync-patches.sh --push    # also force-push 'patched' to origin

UPSTREAM_URL="${UPSTREAM_URL:-https://github.com/sunbird-tools/sunbird.git}"
UPSTREAM_BRANCH="${UPSTREAM_BRANCH:-main}"
PATCHED_BRANCH="${PATCHED_BRANCH:-patched}"
DO_PUSH=0
[[ "${1:-}" == "--push" ]] && DO_PUSH=1

ROOT="$(git rev-parse --show-toplevel)"
cd "$ROOT"

if ! git remote get-url upstream >/dev/null 2>&1; then
  git remote add upstream "$UPSTREAM_URL"
fi

echo "[sync] Fetching upstream/$UPSTREAM_BRANCH..."
git fetch upstream "$UPSTREAM_BRANCH"

mapfile -t PATCHES < <(find patches -maxdepth 1 -type f -name '*.patch' | sort)
if [[ ${#PATCHES[@]} -eq 0 ]]; then
  echo "[sync] No patches found in patches/" >&2
  exit 1
fi

echo "[sync] Resetting $PATCHED_BRANCH to upstream/$UPSTREAM_BRANCH..."
git checkout -B "$PATCHED_BRANCH" "upstream/$UPSTREAM_BRANCH"

for patch in "${PATCHES[@]}"; do
  echo "[sync] Applying $patch..."
  if ! git am --3way "$patch"; then
    echo "[sync] CONFLICT applying $patch" >&2
    git am --abort || true
    exit 1
  fi
done

echo "[sync] Applied ${#PATCHES[@]} patches cleanly on $(git rev-parse --short upstream/$UPSTREAM_BRANCH)."

if [[ "$DO_PUSH" -eq 1 ]]; then
  echo "[sync] Pushing $PATCHED_BRANCH to origin..."
  git push --force-with-lease origin "$PATCHED_BRANCH"
fi
