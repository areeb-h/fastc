# Owner-approved release requests

This workflow is inactive for publishing until the owner has configured
the release environment and private App. Do not create repository-level
secrets with the names below. Keep existing protections until the new workflow
is reviewed and merged, and complete setup before dispatch.

## One-time setup (repository owner)

1. In Settings → Environments, create `production-release`. Require the
   reviewer `areeb-h` (user ID 68281597), disable administrator protection
   bypass, and select custom deployment branches with exactly the **branch**
   `main` (no tags). If a distinct requester identity is available, enable
   prevent self-review. If the owner's browser dispatches the run, leave
   prevent self-review off so the sole maintainer can approve it manually.
2. Register a private GitHub App under the owner's account, install it on
   **only areeb-h/fastc**, disable webhooks, and grant Contents: read/write,
   Administration: read (for the immutable-release setting), Metadata: read
   (mandatory). No other permissions. These are repository-scoped, not
   account-wide. The App can perform other contents writes allowed by
   rulesets; it is not a tag-only credential.
3. In that environment ONLY, set variable `RELEASE_APP_CLIENT_ID` and
   secret `RELEASE_APP_PRIVATE_KEY`. Generate the key in the GitHub App
   settings, store it directly in the environment, remove temporary local
   copies, and rotate/revoke it if exposed. Do not paste it into an assistant,
   pull request, or repository. Installation tokens expire in an hour.
4. Ensure there is an active **no-bypass** tag ruleset matching `v*` that
   blocks updates, deletions, and force pushes. Create this first. In a
   separate active creation-only ruleset targeting `v*`, retain the owner
   bypass and add only the installed release App. Do not grant it bypass
   privileges on main or the immutability rule. Keep existing main rules,
   and enable repository release immutability.
5. Test with a real approved release after the full gate passes. No App
   credentials are available on pull requests or build-only dispatches.

## Every release

- Bump the version and add the changelog entry as an ordinary, reviewed PR.
- Wait for all required checks on the merged main commit, including the gate.
- In Actions → Binary distribution → Run workflow, select main, enter
  `release_tag` and `expected_sha` (the full 40-character current main SHA).
  An empty tag is a build-only rehearsal; it cannot obtain the App token.
- Verify the request's version and commit and approve the pending
  `production-release` deployment in GitHub yourself. An assistant can
  dispatch and monitor, but must not approve on your behalf.
- The publish job verifies owner approval, requalifies, mints the restricted
  token, creates or validates the exact tag, verifies the draft assets,
  requalifies once more and publishes. It verifies release immutability.
- If the run fails after a draft is created, inspect the draft and its
  assets. Do not delete or replace an existing tag or published release.
  Recovery from a partial draft requires a deliberate owner decision.
- A main change or failed check invalidates an outstanding release request.
  Dispatch again against the new qualified commit. Do not rerun a previous release attempt: a fresh request requires fresh approval. No code changes to main
  should be merged during the final publication step.
- Before enabling the App, verify that earlier official tags already have
  their releases and that no other actor has write access unnecessarily.

The owner remains the trust boundary. A repository administrator can change
rules and environments. An App key stored as an environment secret is still
a long-lived secret; the installation token created from it is short-lived.
If Fastc later moves to an organization, evaluate workload federation to
remove the stored key. GitHub's environment UI and rulesets enforce the
approval and tag permissions; the scripts provide additional checks.
