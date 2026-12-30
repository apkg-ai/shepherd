use super::*;
use crate::model::{LifecycleRecord, Revision};

fn ts(value: &str) -> DateTime<Utc> {
    value.parse().unwrap()
}

fn now() -> DateTime<Utc> {
    ts("2026-09-14T00:00:00Z")
}

fn person(kind: ActorKind) -> Actor {
    Actor {
        id: ActorId::generate(now()),
        kind,
        label: kind.as_str().to_string(),
        revoked: false,
        created_at: now(),
    }
}

fn task() -> Task {
    Task {
        id: TaskId::generate(now()),
        revision: Revision::INITIAL,
        created_at: now(),
        updated_at: now(),
        project_id: ProjectId::generate(now()),
        epic_id: EpicId::generate(now()),
        title: "T".to_string(),
        description: String::new(),
        type_key: "code".to_string(),
        status: TaskStatus::Open,
        phase: TaskPhase::Execution,
        planning_required: false,
        plan_review: ReviewPolicy::Human,
        work_review: ReviewPolicy::Human,
        archived: false,
        attempt_count: 0,
        block: None,
        waiver: None,
        archive: None,
        cancellation: None,
    }
}

fn snapshot(task: Task) -> TaskSnapshot {
    TaskSnapshot {
        task,
        epic_status: EpicStatus::Open,
        epic_blocked: false,
        epic_archived: false,
        goal_id: GoalId::generate(now()),
        goal_archived: false,
        project_archived: false,
        active_claim: None,
        pending_submission: None,
        selected_plan_revision_id: None,
        accepted_plan_submission_id: None,
        accepted_plan_revision_ids: Vec::new(),
        task_prereqs: Vec::new(),
        epic_prereqs: Vec::new(),
        runs_last: false,
        runs_last_ready: false,
    }
}

fn block() -> LifecycleRecord {
    LifecycleRecord {
        actor_id: ActorId::generate(now()),
        reason: "hold".to_string(),
        created_at: now(),
    }
}

fn claim(expires_at: DateTime<Utc>) -> ClaimSnapshot {
    ClaimSnapshot {
        id: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        actor_id: ActorId::generate(now()),
        phase: "execute".to_string(),
        expires_at,
    }
}

fn submission(kind: &str, policy: ReviewPolicy, producer: ActorId) -> SubmissionSnapshot {
    SubmissionSnapshot {
        id: Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)),
        kind: kind.to_string(),
        producer_id: producer,
        policy,
    }
}

fn codes(eligibility: &Eligibility) -> Vec<&'static str> {
    eligibility
        .reasons
        .iter()
        .map(|reason| reason.code.as_str())
        .collect()
}

#[test]
fn open_execution_task_with_no_gates_is_executable() {
    let verdict = evaluate_task(&snapshot(task()), &person(ActorKind::Agent), now());
    assert!(!verdict.can_plan);
    assert!(verdict.can_execute);
    assert!(!verdict.can_review);
    assert!(verdict.reasons.is_empty());
    assert_eq!(
        verdict.allowed_actions,
        vec!["updateTask", "blockTask", "claimTask", "createDependency"]
    );
}

#[test]
fn owner_actions_extend_the_agent_set() {
    let verdict = evaluate_task(&snapshot(task()), &person(ActorKind::Human), now());
    assert_eq!(
        verdict.allowed_actions,
        vec![
            "updateTask",
            "blockTask",
            "cancelTask",
            "claimTask",
            "createDependency"
        ]
    );
}

#[test]
fn terminal_task_exits_early_with_a_single_reason() {
    let mut task = task();
    task.status = TaskStatus::Done;
    task.phase = TaskPhase::Complete;
    let expected = task.id.as_uuid();
    let verdict = evaluate_task(&snapshot(task), &person(ActorKind::Human), now());
    assert!(!verdict.can_plan && !verdict.can_execute && !verdict.can_review);
    assert_eq!(codes(&verdict), vec!["terminal"]);
    assert_eq!(verdict.reasons[0].resource_id, expected);
    assert_eq!(verdict.allowed_actions, vec!["archiveTask"]);
}

#[test]
fn terminal_epic_exits_early_with_the_epic_resource() {
    let task = task();
    let expected = task.epic_id.as_uuid();
    let mut snapshot = snapshot(task);
    snapshot.epic_status = EpicStatus::Cancelled;
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["terminal"]);
    assert_eq!(verdict.reasons[0].resource_id, expected);
    // A nonterminal task under a terminal epic offers no mutations.
    assert!(verdict.allowed_actions.is_empty());
}

#[test]
fn cancelled_task_offers_waive_and_archive_to_the_owner() {
    let mut task = task();
    task.status = TaskStatus::Cancelled;
    task.phase = TaskPhase::Complete;
    let verdict = evaluate_task(&snapshot(task), &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["terminal"]);
    assert_eq!(verdict.allowed_actions, vec!["waiveTask", "archiveTask"]);
}

#[test]
fn archived_chain_exits_early_and_empties_actions() {
    for (task_archived, epic_archived, goal_archived, project_archived) in [
        (true, false, false, false),
        (false, true, false, false),
        (false, false, true, false),
        (false, false, false, true),
    ] {
        let mut task = task();
        task.archived = task_archived;
        let mut snapshot = snapshot(task);
        snapshot.epic_archived = epic_archived;
        snapshot.goal_archived = goal_archived;
        snapshot.project_archived = project_archived;
        let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
        assert_eq!(codes(&verdict), vec!["archived"]);
        // The reason points at the archived resource itself.
        let expected = if task_archived {
            snapshot.task.id.as_uuid()
        } else if epic_archived {
            snapshot.task.epic_id.as_uuid()
        } else if goal_archived {
            snapshot.goal_id.as_uuid()
        } else {
            snapshot.task.project_id.as_uuid()
        };
        assert_eq!(verdict.reasons[0].resource_id, expected);
        assert!(verdict.allowed_actions.is_empty());
    }
}

#[test]
fn archived_terminal_records_report_the_archived_gate() {
    // Valid archived records are always terminal (plan/03); the archived
    // gate must win so archived and live terminal work stay distinct.
    let mut task = task();
    task.status = TaskStatus::Done;
    task.phase = TaskPhase::Complete;
    task.archived = true;
    let snapshot = snapshot(task);
    let expected = snapshot.task.id.as_uuid();
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["archived"]);
    assert_eq!(verdict.reasons[0].resource_id, expected);
    assert!(verdict.allowed_actions.is_empty());

    let mut epic = epic();
    epic.status = EpicStatus::Done;
    epic.archived = true;
    let verdict = evaluate_epic(&epic_snapshot(epic), &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["archived"]);
}

#[test]
fn gates_report_in_contract_order() {
    let mut task = task();
    task.status = TaskStatus::Proposed;
    task.block = Some(block());
    let mut snapshot = snapshot(task);
    snapshot.epic_status = EpicStatus::Proposed;
    snapshot.epic_blocked = true;
    snapshot.epic_prereqs = vec![(EpicId::generate(now()), EpicStatus::Open)];
    snapshot.task_prereqs = vec![(TaskId::generate(now()), TaskStatus::Active)];
    snapshot.runs_last = true;
    snapshot.runs_last_ready = false;
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert_eq!(
        codes(&verdict),
        vec![
            "proposal_required",
            "epic_proposal_required",
            "explicit_block",
            "epic_block",
            "epic_prerequisite",
            "task_prerequisite",
            "runs_last",
        ]
    );
    assert!(!verdict.can_plan && !verdict.can_execute && !verdict.can_review);
}

#[test]
fn prerequisite_reasons_carry_blocking_resource_ids() {
    let first = TaskId::generate(now());
    let second = TaskId::generate(ts("2026-09-15T00:00:00Z"));
    let mut snapshot = snapshot(task());
    snapshot.task_prereqs = vec![(first, TaskStatus::Open), (second, TaskStatus::Cancelled)];
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert_eq!(
        codes(&verdict),
        vec!["task_prerequisite", "task_prerequisite"]
    );
    assert_eq!(verdict.reasons[0].resource_id, first.as_uuid());
    assert_eq!(verdict.reasons[1].resource_id, second.as_uuid());
    assert!(!verdict.can_execute);
}

#[test]
fn prerequisite_reasons_stay_within_the_contract_bound() {
    // Nothing caps stored links, so unmet prerequisites are capped at
    // emit time to keep Eligibility.reasons inside the openapi maxItems.
    let mut snapshot = snapshot(task());
    snapshot.task_prereqs = (0..MAX_REASONS as i64 + 200)
        .map(|i| {
            (
                TaskId::generate(ts("2026-09-15T00:00:00Z") + chrono::Duration::seconds(i)),
                TaskStatus::Open,
            )
        })
        .collect();
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(!verdict.can_execute);
    assert!(verdict.reasons.len() <= MAX_REASONS);
    assert_eq!(verdict.reasons.len(), PREREQ_REASON_BUDGET);
    assert!(
        verdict
            .reasons
            .iter()
            .all(|reason| reason.code == GateCode::TaskPrerequisite)
    );

    let mut epic_snapshot = epic_snapshot(epic());
    epic_snapshot.epic_prereqs = snapshot
        .task_prereqs
        .iter()
        .map(|(id, _)| (EpicId::from_uuid(id.as_uuid()), EpicStatus::Open))
        .collect();
    let verdict = evaluate_epic(&epic_snapshot, &person(ActorKind::Human), now());
    assert_eq!(verdict.reasons.len(), PREREQ_REASON_BUDGET);
}

#[test]
fn runs_last_waits_until_the_epics_other_tasks_are_done() {
    // Not ready: execution is refused with exactly one reason on the epic id.
    let mut not_ready = snapshot(task());
    not_ready.runs_last = true;
    not_ready.runs_last_ready = false;
    let verdict = evaluate_task(&not_ready, &person(ActorKind::Agent), now());
    assert!(!verdict.can_execute);
    assert_eq!(codes(&verdict), ["runs_last"]);
    assert_eq!(
        verdict.reasons[0].resource_id,
        not_ready.task.epic_id.as_uuid()
    );
    assert_eq!(
        verdict.reasons[0].message,
        "runs last: waits until the epic's other tasks are done"
    );

    // Ready: eligible like any other execution task.
    let mut ready = snapshot(task());
    ready.runs_last = true;
    ready.runs_last_ready = true;
    let verdict = evaluate_task(&ready, &person(ActorKind::Agent), now());
    assert!(verdict.can_execute);
    assert!(verdict.reasons.is_empty());

    // Not runs-last: unaffected whatever the readiness flag says.
    let mut plain = snapshot(task());
    plain.runs_last_ready = false;
    let verdict = evaluate_task(&plain, &person(ActorKind::Agent), now());
    assert!(verdict.can_execute);
    assert!(verdict.reasons.is_empty());
}

#[test]
fn the_prerequisite_budget_reserves_every_bounded_gate_code() {
    // 16 gate codes minus the two unbounded prerequisite codes.
    assert_eq!(PREREQ_REASON_BUDGET, MAX_REASONS - 14);
}

#[test]
fn cancelled_prerequisites_stay_unmet_and_done_satisfies() {
    let mut snapshot = snapshot(task());
    snapshot.task_prereqs = vec![(TaskId::generate(now()), TaskStatus::Cancelled)];
    assert!(!evaluate_task(&snapshot, &person(ActorKind::Human), now()).can_execute);
    snapshot.task_prereqs = vec![(TaskId::generate(now()), TaskStatus::Done)];
    assert!(evaluate_task(&snapshot, &person(ActorKind::Human), now()).can_execute);
}

#[test]
fn early_planning_ignores_dependency_waits_but_not_blocks() {
    let mut task = task();
    task.phase = TaskPhase::Planning;
    task.planning_required = true;
    let mut waiting = snapshot(task.clone());
    waiting.task_prereqs = vec![(TaskId::generate(now()), TaskStatus::Open)];
    let verdict = evaluate_task(&waiting, &person(ActorKind::Agent), now());
    assert!(verdict.can_plan, "dependency waits do not gate planning");
    assert!(!verdict.can_execute);
    assert_eq!(codes(&verdict), vec!["task_prerequisite", "plan_required"]);

    let mut blocked = waiting.clone();
    blocked.task.block = Some(block());
    assert!(!evaluate_task(&blocked, &person(ActorKind::Agent), now()).can_plan);

    let mut proposed = waiting.clone();
    proposed.task.status = TaskStatus::Proposed;
    assert!(!evaluate_task(&proposed, &person(ActorKind::Agent), now()).can_plan);
}

#[test]
fn claim_expiry_is_compared_to_now() {
    let mut snapshot = snapshot(task());
    // Expiring exactly now is inactive (plan/04: expiration is <= now).
    snapshot.active_claim = Some(claim(now()));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.can_execute);
    assert!(codes(&verdict).is_empty());

    snapshot.active_claim = Some(claim(ts("2026-09-14T00:05:00Z")));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(!verdict.can_execute);
    assert_eq!(codes(&verdict), vec!["claimed"]);
    assert_eq!(
        verdict.reasons[0].resource_id,
        snapshot.active_claim.as_ref().unwrap().id
    );
}

#[test]
fn plan_gate_requires_selected_and_accepted_revision() {
    let mut task = task();
    task.planning_required = true;
    let selected = Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext));
    let mut snapshot = snapshot(task);
    assert!(!evaluate_task(&snapshot, &person(ActorKind::Human), now()).can_execute);

    snapshot.selected_plan_revision_id = Some(selected);
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(!verdict.can_execute, "selection without acceptance");
    assert_eq!(codes(&verdict), vec!["plan_required"]);

    snapshot.accepted_plan_revision_ids = vec![Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext))];
    assert!(!evaluate_task(&snapshot, &person(ActorKind::Human), now()).can_execute);

    snapshot.accepted_plan_revision_ids = vec![selected];
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.can_execute);
    assert!(codes(&verdict).is_empty());
}

#[test]
fn human_review_uses_can_review_directly() {
    let producer = ActorId::generate(now());
    let mut task = task();
    task.phase = TaskPhase::WorkReview;
    let mut snapshot = snapshot(task);
    snapshot.pending_submission = Some(submission("work", ReviewPolicy::Human, producer));
    let human = person(ActorKind::Human);
    let verdict = evaluate_task(&snapshot, &human, now());
    assert!(verdict.can_review);
    assert_eq!(codes(&verdict), vec!["work_review_required"]);
    assert!(verdict.allowed_actions.contains(&"reviewSubmission"));
    assert!(!verdict.allowed_actions.contains(&"claimTask"));

    let agent = person(ActorKind::Agent);
    let verdict = evaluate_task(&snapshot, &agent, now());
    assert!(!verdict.can_review);
    assert_eq!(
        codes(&verdict),
        vec!["work_review_required", "reviewer_policy"]
    );
    assert_eq!(
        verdict.reasons[1].message,
        "the submission needs human review"
    );
}

#[test]
fn agent_review_excludes_the_producer() {
    let producer = person(ActorKind::Agent);
    let reviewer = person(ActorKind::Agent);
    let mut task = task();
    task.phase = TaskPhase::PlanReview;
    let mut snapshot = snapshot(task);
    snapshot.pending_submission = Some(submission("plan", ReviewPolicy::Agent, producer.id));

    let verdict = evaluate_task(&snapshot, &reviewer, now());
    assert!(verdict.can_review);
    assert_eq!(codes(&verdict), vec!["plan_review_required"]);
    assert!(verdict.allowed_actions.contains(&"claimTask"));
    assert!(!verdict.allowed_actions.contains(&"reviewSubmission"));

    let verdict = evaluate_task(&snapshot, &producer, now());
    assert!(!verdict.can_review);
    assert_eq!(
        codes(&verdict),
        vec!["plan_review_required", "producer_cannot_review"]
    );

    let human = person(ActorKind::Human);
    let verdict = evaluate_task(&snapshot, &human, now());
    assert!(!verdict.can_review, "human does not match agent policy");
}

#[test]
fn review_claimant_keeps_the_review_submission_action() {
    let producer = person(ActorKind::Agent);
    let reviewer = person(ActorKind::Agent);
    let mut task = task();
    task.phase = TaskPhase::WorkReview;
    let mut snapshot = snapshot(task);
    snapshot.pending_submission = Some(submission("work", ReviewPolicy::Agent, producer.id));
    let mut held = claim(ts("2026-09-14T00:05:00Z"));
    held.phase = "review".to_string();
    held.actor_id = reviewer.id;
    snapshot.active_claim = Some(held);

    // plan/04 FLOW-02: acquisition eligibility is false for the claimant,
    // yet deciding stays allowed; other actors gain nothing.
    let verdict = evaluate_task(&snapshot, &reviewer, now());
    assert!(!verdict.can_review);
    assert!(verdict.allowed_actions.contains(&"reviewSubmission"));
    assert!(!verdict.allowed_actions.contains(&"claimTask"));

    let other = person(ActorKind::Agent);
    let verdict = evaluate_task(&snapshot, &other, now());
    assert!(!verdict.allowed_actions.contains(&"reviewSubmission"));

    let owner = person(ActorKind::Human);
    let verdict = evaluate_task(&snapshot, &owner, now());
    assert!(!verdict.allowed_actions.contains(&"reviewSubmission"));
}

#[test]
fn mismatched_pending_submission_reports_wrong_phase() {
    let mut task = task();
    task.phase = TaskPhase::Execution;
    let mut snapshot = snapshot(task);
    snapshot.pending_submission = Some(submission(
        "plan",
        ReviewPolicy::Human,
        ActorId::generate(now()),
    ));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(!verdict.can_review);
    assert_eq!(codes(&verdict), vec!["wrong_phase"]);
}

#[test]
fn review_phase_without_submission_still_reports_the_gate() {
    let mut task = task();
    task.phase = TaskPhase::PlanReview;
    let expected = task.id.as_uuid();
    let verdict = evaluate_task(&snapshot(task), &person(ActorKind::Human), now());
    assert!(!verdict.can_review);
    assert_eq!(codes(&verdict), vec!["plan_review_required"]);
    assert_eq!(verdict.reasons[0].resource_id, expected);
}

#[test]
fn select_task_plan_respects_claims_and_pending_reviews() {
    let mut task = task();
    task.planning_required = true;
    task.phase = TaskPhase::Planning;
    let owner = person(ActorKind::Human);
    let base = snapshot(task);
    assert!(
        evaluate_task(&base, &owner, now())
            .allowed_actions
            .contains(&"selectTaskPlan")
    );

    let mut plan_claimed = base.clone();
    let mut plan_claim = claim(ts("2026-09-14T00:05:00Z"));
    plan_claim.phase = "plan".to_string();
    plan_claim.actor_id = owner.id;
    plan_claimed.active_claim = Some(plan_claim);
    assert!(
        evaluate_task(&plan_claimed, &owner, now())
            .allowed_actions
            .contains(&"selectTaskPlan"),
        "plan claimant may save/select its own output"
    );
    // Only the claimant gets the button while the plan claim is active.
    let bystander = person(ActorKind::Human);
    assert!(
        !evaluate_task(&plan_claimed, &bystander, now())
            .allowed_actions
            .contains(&"selectTaskPlan")
    );

    let mut execute_claimed = base.clone();
    execute_claimed.active_claim = Some(claim(ts("2026-09-14T00:05:00Z")));
    assert!(
        !evaluate_task(&execute_claimed, &owner, now())
            .allowed_actions
            .contains(&"selectTaskPlan")
    );

    let mut pending_review = base.clone();
    pending_review.pending_submission = Some(submission(
        "plan",
        ReviewPolicy::Human,
        ActorId::generate(now()),
    ));
    assert!(
        !evaluate_task(&pending_review, &owner, now())
            .allowed_actions
            .contains(&"selectTaskPlan")
    );
}

#[test]
fn agents_cannot_link_proposed_dependents() {
    let mut task = task();
    task.status = TaskStatus::Proposed;
    let snapshot = snapshot(task);
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Agent), now());
    assert!(!verdict.allowed_actions.contains(&"createDependency"));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.allowed_actions.contains(&"createDependency"));
    assert!(verdict.allowed_actions.contains(&"acceptTask"));
}

#[test]
fn agents_cannot_link_dependents_under_proposed_epics() {
    // create_dependency rejects agents when the owning epic is proposed
    // (task_endpoint), so the action must not be advertised either.
    let mut snapshot = snapshot(task());
    snapshot.epic_status = EpicStatus::Proposed;
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Agent), now());
    assert!(!verdict.allowed_actions.contains(&"createDependency"));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.allowed_actions.contains(&"createDependency"));
}

#[test]
fn blocked_task_offers_unblock_to_the_owner_only() {
    let mut task = task();
    task.block = Some(block());
    let snapshot = snapshot(task);
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.allowed_actions.contains(&"unblockTask"));
    assert!(!verdict.allowed_actions.contains(&"blockTask"));
    let verdict = evaluate_task(&snapshot, &person(ActorKind::Agent), now());
    assert!(!verdict.allowed_actions.contains(&"unblockTask"));
}

fn epic() -> Epic {
    Epic {
        id: EpicId::generate(now()),
        revision: Revision::INITIAL,
        created_at: now(),
        updated_at: now(),
        project_id: ProjectId::generate(now()),
        goal_id: crate::model::GoalId::generate(now()),
        title: "E".to_string(),
        description: String::new(),
        status: EpicStatus::Open,
        archived: false,
        task_counts: Counts::ZERO,
        block: None,
        archive: None,
        cancellation: None,
    }
}

fn epic_snapshot(epic: Epic) -> EpicSnapshot {
    EpicSnapshot {
        epic,
        goal_archived: false,
        project_archived: false,
        active_descendant_work: false,
        epic_prereqs: Vec::new(),
    }
}

#[test]
fn open_epic_with_no_gates_plans_and_executes() {
    let verdict = evaluate_epic(&epic_snapshot(epic()), &person(ActorKind::Human), now());
    assert!(verdict.can_plan);
    assert!(verdict.can_execute);
    assert!(!verdict.can_review);
    assert!(verdict.reasons.is_empty());
    // Empty epic: explicit completion is offered to the owner (plan/04).
    assert_eq!(
        verdict.allowed_actions,
        vec![
            "updateEpic",
            "blockEpic",
            "cancelEpic",
            "completeEpic",
            "createDependency"
        ]
    );
}

#[test]
fn epic_prerequisites_gate_execute_but_not_plan() {
    let mut snapshot = epic_snapshot(epic());
    snapshot.epic_prereqs = vec![(EpicId::generate(now()), EpicStatus::Active)];
    let verdict = evaluate_epic(&snapshot, &person(ActorKind::Human), now());
    assert!(verdict.can_plan);
    assert!(!verdict.can_execute);
    assert_eq!(codes(&verdict), vec!["epic_prerequisite"]);
    assert!(!verdict.allowed_actions.contains(&"completeEpic"));
}

#[test]
fn proposed_and_blocked_epics_gate_everything() {
    let mut proposed = epic();
    proposed.status = EpicStatus::Proposed;
    let verdict = evaluate_epic(&epic_snapshot(proposed), &person(ActorKind::Agent), now());
    assert!(!verdict.can_plan && !verdict.can_execute);
    assert_eq!(codes(&verdict), vec!["proposal_required"]);
    assert!(!verdict.allowed_actions.contains(&"createDependency"));

    let mut blocked = epic();
    blocked.block = Some(block());
    let verdict = evaluate_epic(&epic_snapshot(blocked), &person(ActorKind::Human), now());
    assert!(!verdict.can_plan && !verdict.can_execute);
    assert_eq!(codes(&verdict), vec!["explicit_block"]);
    assert!(verdict.allowed_actions.contains(&"unblockEpic"));
}

#[test]
fn terminal_and_archived_epics_exit_early() {
    let mut done = epic();
    done.status = EpicStatus::Done;
    let verdict = evaluate_epic(&epic_snapshot(done), &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["terminal"]);
    assert_eq!(verdict.allowed_actions, vec!["archiveEpic"]);

    let mut archived = epic_snapshot(epic());
    archived.goal_archived = true;
    let expected = archived.epic.goal_id.as_uuid();
    let verdict = evaluate_epic(&archived, &person(ActorKind::Human), now());
    assert_eq!(codes(&verdict), vec!["archived"]);
    assert_eq!(verdict.reasons[0].resource_id, expected);
    assert!(verdict.allowed_actions.is_empty());
}

#[test]
fn descendant_work_blocks_epic_dependency_and_archive_buttons() {
    let mut busy = epic_snapshot(epic());
    busy.active_descendant_work = true;
    let verdict = evaluate_epic(&busy, &person(ActorKind::Human), now());
    assert!(!verdict.allowed_actions.contains(&"createDependency"));

    let mut done_busy = busy.clone();
    done_busy.epic.status = EpicStatus::Done;
    let verdict = evaluate_epic(&done_busy, &person(ActorKind::Human), now());
    assert!(!verdict.allowed_actions.contains(&"archiveEpic"));
}

#[test]
fn complete_epic_is_offered_for_all_waived_work_only() {
    let mut all_waived = epic_snapshot(epic());
    all_waived.epic.task_counts = Counts {
        total: 2,
        done: 0,
        cancelled: 2,
        waived: 2,
    };
    let verdict = evaluate_epic(&all_waived, &person(ActorKind::Human), now());
    assert!(verdict.allowed_actions.contains(&"completeEpic"));

    let mut in_progress = epic_snapshot(epic());
    in_progress.epic.task_counts = Counts {
        total: 2,
        done: 1,
        cancelled: 0,
        waived: 0,
    };
    let verdict = evaluate_epic(&in_progress, &person(ActorKind::Human), now());
    assert!(!verdict.allowed_actions.contains(&"completeEpic"));

    let agent = person(ActorKind::Agent);
    let verdict = evaluate_epic(&all_waived, &agent, now());
    assert!(!verdict.allowed_actions.contains(&"completeEpic"));
}

#[test]
fn gate_codes_render_contract_strings() {
    let expected = [
        (GateCode::ProposalRequired, "proposal_required"),
        (GateCode::EpicProposalRequired, "epic_proposal_required"),
        (GateCode::ExplicitBlock, "explicit_block"),
        (GateCode::EpicBlock, "epic_block"),
        (GateCode::EpicPrerequisite, "epic_prerequisite"),
        (GateCode::TaskPrerequisite, "task_prerequisite"),
        (GateCode::PlanRequired, "plan_required"),
        (GateCode::PlanReviewRequired, "plan_review_required"),
        (GateCode::WorkReviewRequired, "work_review_required"),
        (GateCode::Claimed, "claimed"),
        (GateCode::Terminal, "terminal"),
        (GateCode::Archived, "archived"),
        (GateCode::WrongPhase, "wrong_phase"),
        (GateCode::ReviewerPolicy, "reviewer_policy"),
        (GateCode::ProducerCannotReview, "producer_cannot_review"),
    ];
    for (code, text) in expected {
        assert_eq!(code.as_str(), text);
    }
}
