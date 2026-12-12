use chrono::TimeDelta;
use shepherd_core::model::{
    Actor, ClaimGrant, ClaimInput, ClaimPhase, Clock, DependencyCreate, DocumentKind,
    DocumentOwner, EpicId, GoalId, ProjectId, ReviewDecision, ReviewPolicy, SessionOutcome, TaskId,
};
use uuid::Uuid;

use crate::fixtures::*;

/// One project touching every exported table: archived and blocked work,
/// both dependency levels, multi-revision documents, a rejected then
/// accepted plan, agent-approved work, pending plan and work submissions, an
/// active claim and a revoked historical reviewer.
pub struct Rich {
    pub project: ProjectId,
    pub archived_goal: GoalId,
    pub blocked_epic: EpicId,
    pub done_task: TaskId,
    pub pending_task: TaskId,
    pub active_task: TaskId,
    pub cancelled_task: TaskId,
    pub plan_review_task: TaskId,
    pub worker: Actor,
    pub reviewer: Actor,
    pub bystander: Actor,
    pub active_claim: ClaimGrant,
    pub reported_claims: Vec<Uuid>,
}

pub async fn rich_project(s: &Setup) -> Rich {
    let project = create_project(s, "Portable").await.id;
    let goal = create_goal(s, project, "Ship").await;
    let archived_goal = create_goal(s, project, "Parked").await;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .archive_goal(
            ctx(&s.owner, s.clock.now(), Some(1)),
            project,
            archived_goal,
            "parked for now".into(),
        )
        .await
        .unwrap();
    let epic = create_epic(s, project, goal, "Build").await;
    let blocked = create_epic(s, project, goal, "Later").await;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .block_epic(
            ctx(&s.owner, s.clock.now(), Some(blocked.revision.value())),
            project,
            blocked.id,
            "waiting on a vendor".into(),
        )
        .await
        .unwrap();
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_dependency(
            ctx(&s.owner, s.clock.now(), None),
            project,
            DependencyCreate::Epic {
                dependent_id: blocked.id,
                prerequisite_id: epic.id,
            },
        )
        .await
        .unwrap();
    let worker = agent(s, "worker").await;
    let reviewer = agent(s, "reviewer").await;
    let bystander = agent(s, "bystander").await;
    let mut reported_claims = Vec::new();

    let done_task = create_task_full(
        s,
        project,
        epic.id,
        "Planned",
        true,
        ReviewPolicy::Human,
        ReviewPolicy::Agent,
    )
    .await
    .id;
    // Created before the first task completes, which would close the epic.
    let pending_task = create_task_full(
        s,
        project,
        epic.id,
        "Awaiting review",
        false,
        ReviewPolicy::None,
        ReviewPolicy::Human,
    )
    .await
    .id;
    let active_task = create_task_full(
        s,
        project,
        epic.id,
        "In progress",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await
    .id;
    let cancelled_task = create_task_full(
        s,
        project,
        epic.id,
        "Dropped",
        false,
        ReviewPolicy::None,
        ReviewPolicy::None,
    )
    .await
    .id;
    let plan_review_task = create_task_full(
        s,
        project,
        epic.id,
        "Plan pending",
        true,
        ReviewPolicy::Human,
        ReviewPolicy::None,
    )
    .await
    .id;
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .create_dependency(
            ctx(&s.owner, s.clock.now(), None),
            project,
            DependencyCreate::Task {
                dependent_id: pending_task,
                prerequisite_id: done_task,
            },
        )
        .await
        .unwrap();
    let plan = create_document(
        s,
        project,
        DocumentOwner::Task(done_task),
        DocumentKind::Plan,
        "plan v1",
    )
    .await;
    let first_plan = plan.latest_revision_id.as_uuid();
    select_plan(s, project, done_task, first_plan).await;
    reported_claims
        .push(report_success(s, &worker, project, done_task, ClaimPhase::Plan, first_plan).await);
    let submission = pending_submission_id(&s.store, done_task).await;
    review(
        s,
        &s.owner,
        project,
        submission,
        ReviewDecision::Reject,
        "too vague",
        None,
    )
    .await;
    let second_plan = add_revision(s, &worker, project, &plan, 1, "plan v2")
        .await
        .id
        .as_uuid();
    select_plan(s, project, done_task, second_plan).await;
    reported_claims.push(
        report_success(
            s,
            &worker,
            project,
            done_task,
            ClaimPhase::Plan,
            second_plan,
        )
        .await,
    );
    let submission = pending_submission_id(&s.store, done_task).await;
    review(
        s,
        &s.owner,
        project,
        submission,
        ReviewDecision::Approve,
        "clear",
        None,
    )
    .await;
    let finding = create_document(
        s,
        project,
        DocumentOwner::Task(done_task),
        DocumentKind::Finding,
        "found it",
    )
    .await
    .latest_revision_id
    .as_uuid();
    reported_claims
        .push(report_success(s, &worker, project, done_task, ClaimPhase::Execute, finding).await);
    let submission = pending_submission_id(&s.store, done_task).await;
    let review_claim = claim_review(s, &reviewer, project, done_task, submission).await;
    review(
        s,
        &reviewer,
        project,
        submission,
        ReviewDecision::Approve,
        "verified",
        Some((review_claim.claim.id, &review_claim.lease_token)),
    )
    .await;

    let handoff = create_document(
        s,
        project,
        DocumentOwner::Task(pending_task),
        DocumentKind::Handoff,
        "handoff",
    )
    .await
    .latest_revision_id
    .as_uuid();
    reported_claims.push(
        report_success(
            s,
            &worker,
            project,
            pending_task,
            ClaimPhase::Execute,
            handoff,
        )
        .await,
    );

    let draft = create_document(
        s,
        project,
        DocumentOwner::Task(plan_review_task),
        DocumentKind::Plan,
        "draft plan",
    )
    .await
    .latest_revision_id
    .as_uuid();
    select_plan(s, project, plan_review_task, draft).await;
    reported_claims.push(
        report_success(
            s,
            &worker,
            project,
            plan_review_task,
            ClaimPhase::Plan,
            draft,
        )
        .await,
    );

    let active_claim = claim(s, &worker, project, active_task, ClaimPhase::Execute).await;

    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .cancel_task(
            ctx(
                &s.owner,
                s.clock.now(),
                Some(task_revision(&s.store, cancelled_task).await),
            ),
            project,
            cancelled_task,
            "out of scope".into(),
        )
        .await
        .unwrap();

    let brief = create_document(
        s,
        project,
        DocumentOwner::Project(project),
        DocumentKind::Brief,
        "brief v1",
    )
    .await;
    add_revision(s, &s.owner, project, &brief, 1, "brief v2").await;
    create_document(
        s,
        project,
        DocumentOwner::Epic(epic.id),
        DocumentKind::Note,
        "note",
    )
    .await;

    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .revoke_agent(
            ctx(&s.owner, s.clock.now(), None),
            reviewer.id,
            "rotated".into(),
            "revoke-hash",
        )
        .await
        .unwrap();

    Rich {
        project,
        archived_goal,
        blocked_epic: blocked.id,
        done_task,
        pending_task,
        active_task,
        cancelled_task,
        plan_review_task,
        worker,
        reviewer,
        bystander,
        active_claim,
        reported_claims,
    }
}

/// Claims `phase` and reports success citing one revision; returns the claim id.
async fn report_success(
    s: &Setup,
    who: &Actor,
    project: ProjectId,
    task: TaskId,
    phase: ClaimPhase,
    revision: Uuid,
) -> Uuid {
    let grant = claim(s, who, project, task, phase).await;
    report(
        s,
        who,
        project,
        grant.claim.id,
        &grant.lease_token,
        SessionOutcome::Succeeded,
        "done",
        vec![revision],
    )
    .await
    .unwrap();
    grant.claim.id
}

async fn claim_review(
    s: &Setup,
    who: &Actor,
    project: ProjectId,
    task: TaskId,
    submission: Uuid,
) -> ClaimGrant {
    s.clock.advance(TimeDelta::milliseconds(2));
    s.store
        .claim_task(
            ctx(
                who,
                s.clock.now(),
                Some(task_revision(&s.store, task).await),
            ),
            project,
            task,
            ClaimInput {
                phase: ClaimPhase::Review,
                submission_id: Some(submission),
                ttl_seconds: None,
            },
            "review-claim",
        )
        .await
        .unwrap()
        .into_inner()
}
