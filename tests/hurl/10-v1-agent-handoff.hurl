# The rules docs/agent-guide.md states, over live HTTP with distinct owner, planner,
# reviewer and executor credentials. Run by scripts/v1-agent-handoff-e2e.sh.

# distinct_agent_identities
GET {{base_url}}/api/v1/principal
Authorization: Bearer {{planner_token}}
HTTP 200
[Captures]
planner_id: jsonpath "$.id"
[Asserts]
jsonpath "$.kind" == "agent"

GET {{base_url}}/api/v1/principal
Authorization: Bearer {{reviewer_token}}
HTTP 200
[Captures]
reviewer_id: jsonpath "$.id"
[Asserts]
jsonpath "$.kind" == "agent"
jsonpath "$.id" != "{{planner_id}}"

GET {{base_url}}/api/v1/principal
Authorization: Bearer {{executor_token}}
HTTP 200
[Asserts]
jsonpath "$.kind" == "agent"
jsonpath "$.id" != "{{planner_id}}"
jsonpath "$.id" != "{{reviewer_id}}"

# agent_cannot_issue_credentials
POST {{base_url}}/api/v1/agents
Authorization: Bearer {{planner_token}}
{
  "label": "impostor"
}
HTTP 403
[Asserts]
jsonpath "$.code" == "forbidden"

# Owner setup: Targeting depends on Combat foundation; its task needs an agent-reviewed
# plan and human-reviewed work.
POST {{base_url}}/api/v1/projects
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1001
{
  "name": "Space Game handoff",
  "settings": {
    "proposal_gate": true,
    "planning_required": false,
    "plan_review": "human",
    "work_review": "human",
    "memory": false
  }
}
HTTP 201
[Captures]
project: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/goals
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1002
{
  "title": "Combat prototype"
}
HTTP 201
[Captures]
goal: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/epics
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1003
{
  "goal_id": "{{goal}}",
  "title": "Combat foundation"
}
HTTP 201
[Captures]
foundation: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/epics
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1004
{
  "goal_id": "{{goal}}",
  "title": "Targeting"
}
HTTP 201
[Captures]
targeting: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/dependencies
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1005
{
  "level": "epic",
  "dependent_id": "{{targeting}}",
  "prerequisite_id": "{{foundation}}"
}
HTTP 201

POST {{base_url}}/api/v1/projects/{{project}}/tasks
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1006
{
  "epic_id": "{{foundation}}",
  "title": "Define combat fixtures",
  "type_key": "research",
  "work_review": "none"
}
HTTP 201
[Captures]
fixtures: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/tasks
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1007
{
  "epic_id": "{{targeting}}",
  "title": "Implement targeting",
  "type_key": "code",
  "planning_required": true,
  "plan_review": "agent",
  "work_review": "human"
}
HTTP 201
[Captures]
target: jsonpath "$.id"

POST {{base_url}}/api/v1/projects/{{project}}/tasks
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1008
{
  "epic_id": "{{targeting}}",
  "title": "Tune targeting",
  "type_key": "code",
  "work_review": "none"
}
HTTP 201
[Captures]
tune: jsonpath "$.id"

# agent_task_stays_proposed
POST {{base_url}}/api/v1/projects/{{project}}/tasks
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a1009
{
  "epic_id": "{{targeting}}",
  "title": "Target priority rules",
  "type_key": "code"
}
HTTP 201
[Asserts]
jsonpath "$.status" == "proposed"

# early_plan_not_execute
GET {{base_url}}/api/v1/projects/{{project}}/work?phase=plan
Authorization: Bearer {{planner_token}}
HTTP 200
[Asserts]
jsonpath "$.items[?(@.id == '{{target}}')].id" == "{{target}}"

GET {{base_url}}/api/v1/projects/{{project}}/work?phase=execute
Authorization: Bearer {{executor_token}}
HTTP 200
[Asserts]
jsonpath "$.items[?(@.id == '{{target}}')]" not exists

# stale_revision_claim: the planner's claim moves the task on, so the old revision is stale
# and the current one is no longer eligible.
GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{planner_token}}
HTTP 200
[Captures]
old_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2001
If-Match: "{{old_rev}}"
{
  "phase": "plan",
  "ttl_seconds": 300
}
HTTP 201
[Captures]
plan_claim: jsonpath "$.claim.id"
plan_lease: jsonpath "$.lease_token"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
claimed_rev: jsonpath "$.revision"
[Asserts]
jsonpath "$.status" == "active"
jsonpath "$.phase" == "planning"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2002
If-Match: "{{old_rev}}"
{
  "phase": "plan"
}
HTTP 412
[Asserts]
jsonpath "$.code" == "revision_conflict"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2003
If-Match: "{{claimed_rev}}"
{
  "phase": "plan"
}
HTTP 409
[Asserts]
jsonpath "$.code" == "not_eligible"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{claimed_rev}}

# plan_report_needs_selected_plan
POST {{base_url}}/api/v1/projects/{{project}}/documents
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2004
{
  "owner_kind": "task",
  "owner_id": "{{target}}",
  "kind": "plan",
  "title": "Targeting plan",
  "body": "Choose the nearest valid target; break ties deterministically; test no candidates.",
  "links": []
}
HTTP 201
[Captures]
plan_rev: jsonpath "$.latest_revision_id"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{plan_claim}}/report
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2005
X-Lease-Token: {{plan_lease}}
{
  "outcome": "succeeded",
  "summary": "Plan drafted",
  "document_revision_ids": ["{{plan_rev}}"],
  "links": []
}
HTTP 409
[Asserts]
jsonpath "$.code" == "invalid_state"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{claimed_rev}}
jsonpath "$.phase" == "planning"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/sessions
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.items" count == 0

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/plan
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2006
If-Match: "{{claimed_rev}}"
{
  "document_revision_id": "{{plan_rev}}"
}
HTTP 200

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{plan_claim}}/report
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2007
X-Lease-Token: {{plan_lease}}
{
  "outcome": "succeeded",
  "summary": "Plan drafted",
  "document_revision_ids": ["{{plan_rev}}"],
  "links": []
}
HTTP 201
[Captures]
plan_session: jsonpath "$.id"

# retry_same_key_replays
POST {{base_url}}/api/v1/projects/{{project}}/claims/{{plan_claim}}/report
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2007
X-Lease-Token: {{plan_lease}}
{
  "outcome": "succeeded",
  "summary": "Plan drafted",
  "document_revision_ids": ["{{plan_rev}}"],
  "links": []
}
HTTP 201
[Asserts]
jsonpath "$.id" == "{{plan_session}}"

# same_key_changed_body
POST {{base_url}}/api/v1/projects/{{project}}/claims/{{plan_claim}}/report
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2007
X-Lease-Token: {{plan_lease}}
{
  "outcome": "succeeded",
  "summary": "Plan drafted, second thoughts",
  "document_revision_ids": ["{{plan_rev}}"],
  "links": []
}
HTTP 409
[Asserts]
jsonpath "$.code" == "idempotency_conflict"

# report_after_lease_end: the report ended the claim.
POST {{base_url}}/api/v1/projects/{{project}}/claims/{{plan_claim}}/report
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a2008
X-Lease-Token: {{plan_lease}}
{
  "outcome": "succeeded",
  "summary": "Plan drafted again",
  "document_revision_ids": ["{{plan_rev}}"],
  "links": []
}
HTTP 409
[Asserts]
jsonpath "$.code" == "lease_invalid"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/sessions
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.items" count == 1

# producer_cannot_review_own_plan
GET {{base_url}}/api/v1/projects/{{project}}/submissions?task_id={{target}}&status=pending
Authorization: Bearer {{reviewer_token}}
HTTP 200
[Captures]
plan_sub: jsonpath "$.items[0].id"
plan_sub_rev: jsonpath "$.items[0].revision"
[Asserts]
jsonpath "$.items" count == 1
jsonpath "$.items[0].kind" == "plan"
jsonpath "$.items[0].policy" == "agent"

GET {{base_url}}/api/v1/projects/{{project}}/work?phase=review
Authorization: Bearer {{reviewer_token}}
HTTP 200
[Asserts]
jsonpath "$.items[?(@.id == '{{target}}')].id" == "{{target}}"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
review_rev: jsonpath "$.revision"
[Asserts]
jsonpath "$.phase" == "plan_review"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a3001
If-Match: "{{review_rev}}"
{
  "phase": "review",
  "submission_id": "{{plan_sub}}"
}
HTTP 403
[Asserts]
jsonpath "$.code" == "producer_cannot_review"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{review_rev}}

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a3002
If-Match: "{{review_rev}}"
{
  "phase": "review",
  "submission_id": "{{plan_sub}}"
}
HTTP 201
[Captures]
review_claim: jsonpath "$.claim.id"
review_lease: jsonpath "$.lease_token"

POST {{base_url}}/api/v1/projects/{{project}}/submissions/{{plan_sub}}/reviews
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a3003
If-Match: "{{plan_sub_rev}}"
X-Lease-Token: {{review_lease}}
{
  "decision": "approve",
  "reason": "Cases cover empty and tied candidates.",
  "claim_id": "{{review_claim}}"
}
HTTP 201
[Asserts]
jsonpath "$.decision" == "approve"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.phase" == "execution"
jsonpath "$.eligibility.can_execute" == false

# failed_report_needs_reason and execute_report_needs_output, on the prerequisite task.
GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{fixtures}}
Authorization: Bearer {{executor_token}}
HTTP 200
[Captures]
fixtures_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{fixtures}}/claims
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a4001
If-Match: "{{fixtures_rev}}"
{
  "phase": "execute"
}
HTTP 201
[Captures]
fixtures_claim: jsonpath "$.claim.id"
fixtures_lease: jsonpath "$.lease_token"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{fixtures}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
fixtures_claimed_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{fixtures_claim}}/report
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a4002
X-Lease-Token: {{fixtures_lease}}
{
  "outcome": "failed",
  "summary": "Could not finish",
  "document_revision_ids": [],
  "links": []
}
HTTP 422
[Asserts]
jsonpath "$.code" == "validation_error"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{fixtures_claim}}/report
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a4003
X-Lease-Token: {{fixtures_lease}}
{
  "outcome": "succeeded",
  "summary": "Fixtures defined",
  "document_revision_ids": [],
  "links": []
}
HTTP 422
[Asserts]
jsonpath "$.code" == "validation_error"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{fixtures}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{fixtures_claimed_rev}}
jsonpath "$.status" == "active"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{fixtures}}/sessions
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.items" count == 0

POST {{base_url}}/api/v1/projects/{{project}}/documents
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a4004
{
  "owner_kind": "task",
  "owner_id": "{{fixtures}}",
  "kind": "finding",
  "title": "Combat fixtures",
  "body": "Fixtures for empty, single and tied candidate sets.",
  "links": []
}
HTTP 201
[Captures]
fixtures_out: jsonpath "$.latest_revision_id"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{fixtures_claim}}/report
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a4005
X-Lease-Token: {{fixtures_lease}}
{
  "outcome": "succeeded",
  "summary": "Fixtures defined",
  "document_revision_ids": ["{{fixtures_out}}"],
  "links": []
}
HTTP 201

GET {{base_url}}/api/v1/projects/{{project}}/epics/{{foundation}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.status" == "done"

# blocking_revokes_lease and agent_cannot_unblock, on a second Targeting task.
GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}
Authorization: Bearer {{executor_token}}
HTTP 200
[Captures]
tune_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}/claims
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a5001
If-Match: "{{tune_rev}}"
{
  "phase": "execute"
}
HTTP 201
[Captures]
tune_claim: jsonpath "$.claim.id"
tune_lease: jsonpath "$.lease_token"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}
Authorization: Bearer {{planner_token}}
HTTP 200
[Captures]
tune_claimed_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}/block
Authorization: Bearer {{planner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a5002
If-Match: "{{tune_claimed_rev}}"
{
  "reason": "Waiting for the art team's hit boxes"
}
HTTP 200
[Captures]
tune_blocked_rev: jsonpath "$.revision"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{tune_claim}}/renew
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a5003
X-Lease-Token: {{tune_lease}}
{}
HTTP 409
[Asserts]
jsonpath "$.code" == "lease_invalid"

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}/unblock
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a5004
If-Match: "{{tune_blocked_rev}}"
{}
HTTP 403
[Asserts]
jsonpath "$.code" == "forbidden"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{tune_blocked_rev}}

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{tune}}/unblock
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a5005
If-Match: "{{tune_blocked_rev}}"
{}
HTTP 200

# The executor works from the approved plan; an agent cannot approve human-reviewed work.
GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{executor_token}}
HTTP 200
[Captures]
exec_rev: jsonpath "$.revision"
[Asserts]
jsonpath "$.eligibility.can_execute" == true

POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6001
If-Match: "{{exec_rev}}"
{
  "phase": "execute"
}
HTTP 201
[Captures]
exec_claim: jsonpath "$.claim.id"
exec_lease: jsonpath "$.lease_token"
[Asserts]
jsonpath "$.context.selected_plan[0].id" == "{{plan_rev}}"

POST {{base_url}}/api/v1/projects/{{project}}/documents
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6002
{
  "owner_kind": "task",
  "owner_id": "{{target}}",
  "kind": "handoff",
  "title": "Targeting handoff",
  "body": "Followed the selected plan; nearest-target tests pass.",
  "links": []
}
HTTP 201
[Captures]
exec_out: jsonpath "$.latest_revision_id"

POST {{base_url}}/api/v1/projects/{{project}}/claims/{{exec_claim}}/report
Authorization: Bearer {{executor_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6003
X-Lease-Token: {{exec_lease}}
{
  "outcome": "succeeded",
  "summary": "Targeting implemented",
  "document_revision_ids": ["{{exec_out}}"],
  "links": []
}
HTTP 201

GET {{base_url}}/api/v1/projects/{{project}}/submissions?task_id={{target}}&status=pending
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
work_sub: jsonpath "$.items[0].id"
work_sub_rev: jsonpath "$.items[0].revision"
[Asserts]
jsonpath "$.items" count == 1
jsonpath "$.items[0].kind" == "work"
jsonpath "$.items[0].policy" == "human"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Captures]
work_review_rev: jsonpath "$.revision"
[Asserts]
jsonpath "$.phase" == "work_review"

# agent_cannot_approve_human_review: the reviewer is not the producer, so only the policy refuses it.
POST {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}/claims
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6006
If-Match: "{{work_review_rev}}"
{
  "phase": "review",
  "submission_id": "{{work_sub}}"
}
HTTP 403
[Asserts]
jsonpath "$.code" == "reviewer_policy"

POST {{base_url}}/api/v1/projects/{{project}}/submissions/{{work_sub}}/reviews
Authorization: Bearer {{reviewer_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6004
If-Match: "{{work_sub_rev}}"
{
  "decision": "approve",
  "reason": "Looks done to me"
}
HTTP 403
[Asserts]
jsonpath "$.code" == "forbidden"

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.revision" == {{work_review_rev}}
jsonpath "$.phase" == "work_review"

POST {{base_url}}/api/v1/projects/{{project}}/submissions/{{work_sub}}/reviews
Authorization: Bearer {{owner_token}}
Idempotency-Key: 00000000-0000-7000-8000-0000000a6005
If-Match: "{{work_sub_rev}}"
{
  "decision": "approve",
  "reason": "Handoff verified"
}
HTTP 201

GET {{base_url}}/api/v1/projects/{{project}}/tasks/{{target}}
Authorization: Bearer {{owner_token}}
HTTP 200
[Asserts]
jsonpath "$.status" == "done"
jsonpath "$.phase" == "complete"
