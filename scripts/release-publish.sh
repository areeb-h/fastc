#!/usr/bin/env bash
# Run only in the environment-approved publish job, with its temporary App token.
set -euo pipefail
[[ "$GITHUB_REPOSITORY" == areeb-h/fastc && "$GITHUB_REF" == refs/heads/main &&
   "$GITHUB_EVENT_NAME" == workflow_dispatch && "$EXPECTED_SHA" == "$GITHUB_SHA" ]]
[[ -n "$RELEASE_TOKEN" ]]
bash scripts/release-qualify.sh "$TAG" "$GITHUB_SHA" --allow-missing-tag
[[ $(GH_TOKEN="$RELEASE_TOKEN" gh api -H "X-GitHub-Api-Version: 2026-03-10" "repos/$GITHUB_REPOSITORY/immutable-releases" --jq .enabled) == true ]]

# Fail closed on API errors. The App's write token can also see draft releases.
existing=$(GH_TOKEN="$RELEASE_TOKEN" gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" --jq '.[].tag_name')
if grep -Fxq -- "$TAG" <<<"$existing"; then
    echo "A release or draft already exists; inspect it before proceeding." >&2
    exit 1
fi

assets=(fastc-linux-x86_64.tar.gz fastc-language.vsix fastc-linux-x86_64.tar.gz.sha256 fastc-language.vsix.sha256 footprint.json)
for asset in "${assets[@]}"; do [[ -s "dist/$asset" ]]; done
(cd dist && sha256sum -c fastc-linux-x86_64.tar.gz.sha256 fastc-language.vsix.sha256)

# A pre-existing tag can be reused only if it already points at this commit.
# Never force or delete a tag. A race to create the ref fails rather than overwrites.
refs=$(git ls-remote --tags origin "refs/tags/$TAG" "refs/tags/$TAG^{}")
if [[ -z $refs ]]; then
    tag_object=$(GH_TOKEN="$RELEASE_TOKEN" gh api --method POST "repos/$GITHUB_REPOSITORY/git/tags" \
        -f tag="$TAG" -f message="Fastc $TAG" -f object="$GITHUB_SHA" -f type=commit --jq .sha)
    [[ $tag_object =~ ^[0-9a-f]{40}$ ]]
    GH_TOKEN="$RELEASE_TOKEN" gh api --method POST "repos/$GITHUB_REPOSITORY/git/refs" \
        -f ref="refs/tags/$TAG" -f sha="$tag_object" >/dev/null
fi
bash scripts/release-qualify.sh "$TAG" "$GITHUB_SHA"

# Draft first: release immutability activates at publication. A failed upload
# leaves a draft for the owner to inspect, never a partially published release.
CHECK_TOKEN=$GH_TOKEN
export GH_TOKEN="$RELEASE_TOKEN"
unset RELEASE_TOKEN
kind=--prerelease
[[ "$TAG" == *-preview.* ]] || kind=--latest
(cd dist && gh release create "$TAG" "${assets[@]}" --repo "$GITHUB_REPOSITORY" --verify-tag --draft "$kind" --generate-notes)
# Compare exact names and SHA-256 digests of all uploaded files before publishing.
uploaded=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases?per_page=100" --jq ".[] | select(.tag_name == \"$TAG\") | .assets[] | [.name, .size, .digest] | @tsv")
expected=$(cd dist; for asset in "${assets[@]}"; do printf '%s\t%s\tsha256:%s\n' "$asset" "$(wc -c < "$asset" | tr -d ' ')" "$(sha256sum "$asset" | cut -d ' ' -f1)"; done)
[[ $(sort <<<"$uploaded") == "$(sort <<<"$expected")" ]]
# Use the read/check credential for the final qualification.
GH_TOKEN="$CHECK_TOKEN" bash scripts/release-qualify.sh "$TAG" "$GITHUB_SHA"
[[ $(gh api -H "X-GitHub-Api-Version: 2026-03-10" "repos/$GITHUB_REPOSITORY/immutable-releases" --jq .enabled) == true ]]
gh release edit "$TAG" --repo "$GITHUB_REPOSITORY" --draft=false "$kind" --verify-tag
[[ $(gh api "repos/$GITHUB_REPOSITORY/releases/tags/$TAG" --jq '.immutable and (.draft | not)') == true ]]
