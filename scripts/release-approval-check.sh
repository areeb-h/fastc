#!/usr/bin/env bash
# Defense in depth: the protected environment must exist and the owner
# must have approved this run. Never mint a write token on a missing policy.
set -euo pipefail
[[ "$GITHUB_REPOSITORY" == areeb-h/fastc && "$GITHUB_REF" == refs/heads/main &&
   "$GITHUB_EVENT_NAME" == workflow_dispatch && "$GITHUB_RUN_ID" =~ ^[0-9]+$ && "${GITHUB_RUN_ATTEMPT:-}" == 1 ]]
env_path="repos/$GITHUB_REPOSITORY/environments/production-release"
configured=$(gh api "$env_path" --jq '
  [.protection_rules[] | select(.type == "required_reviewers") | .reviewers[] | {type, id: .reviewer.id}] == [{type:"User",id:68281597}]
  and .deployment_branch_policy.custom_branch_policies == true
  and .deployment_branch_policy.protected_branches == false')
[[ $configured == true ]]
branches=$(gh api "$env_path/deployment-branch-policies" --jq '.total_count == 1 and .branch_policies[0].name == "main" and .branch_policies[0].type == "branch"')
[[ $branches == true ]]
approved=$(gh api "repos/$GITHUB_REPOSITORY/actions/runs/$GITHUB_RUN_ID/approvals" --jq '
  any(.[]; .state == "approved" and .user.id == 68281597 and any(.environments[]; .name == "production-release"))')
[[ $approved == true ]]
