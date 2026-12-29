use super::super::test_support::*;
use super::*;

#[tokio::test]
async fn create_task_snapshots_policy_and_validates_type() {
    let f = fixture().await;
    let project = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock, None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    proposal_gate: false,
                    planning_required: true,
                    plan_review: ReviewPolicy::Agent,
                    work_review: ReviewPolicy::Human,
                    memory: true,
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;

    let t = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "T".to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert!(t.planning_required);
    assert_eq!(t.plan_review, ReviewPolicy::Agent);
    assert_eq!(t.work_review, ReviewPolicy::Human);
    assert_eq!(t.phase, crate::model::TaskPhase::Planning);
    assert_eq!(t.status, crate::model::TaskStatus::Open);

    let err = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "Bad".to_string(),
                type_key: "nonexistent".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "type_key",
            ..
        }
    ));
}

#[tokio::test]
async fn update_task_enforces_revision_and_policy() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t = task(&f, project.id, e.id, "T").await;

    let err = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(9)),
            project.id,
            t.id,
            TaskPatch {
                title: Some("X".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::RevisionConflict { .. }));

    f.clock.advance(chrono::TimeDelta::seconds(1));
    let updated = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            t.id,
            TaskPatch {
                title: Some("Renamed".to_string()),
                description: Some("new desc".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert_eq!(updated.revision.value(), 2);
    assert_eq!(updated.title, "Renamed");
    assert_eq!(updated.description, "new desc");
}

#[tokio::test]
async fn accept_task_checks_status_and_transitions() {
    let f = fixture().await;
    let project = f
        .store
        .create_project(
            ctx(&f.owner, &f.clock, None),
            ProjectCreate {
                name: "P".to_string(),
                settings: Some(ProjectSettings {
                    proposal_gate: true,
                    ..Default::default()
                }),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;
    let t = f
        .store
        .create_task(
            ctx(&agent, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "T".to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert_eq!(t.status, crate::model::TaskStatus::Proposed);

    f.clock.advance(chrono::TimeDelta::seconds(1));
    let accepted = f
        .store
        .accept_task(ctx(&f.owner, &f.clock, Some(1)), project.id, t.id)
        .await
        .unwrap()
        .value;
    assert_eq!(accepted.status, crate::model::TaskStatus::Open);
    assert_eq!(accepted.revision.value(), 2);
}

#[tokio::test]
async fn task_mutations_check_archived_and_terminal_scope() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t = task(&f, project.id, e.id, "T").await;

    // Archive the epic.
    sqlx::query(
        "UPDATE epics SET archived = 1, archive_actor_id = ?1, \
         archive_reason = 'done', archive_created_at = ?2 WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(e.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let err = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            t.id,
            TaskPatch {
                title: Some("X".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));

    // Restore epic, cancel it.
    sqlx::query(
        "UPDATE epics SET archived = 0, archive_actor_id = NULL, \
         archive_reason = NULL, archive_created_at = NULL, \
         status = 'cancelled', cancellation_actor_id = ?1, \
         cancellation_reason = 'done', cancellation_created_at = ?2 WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(e.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let err = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            t.id,
            TaskPatch {
                title: Some("X".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
}

#[tokio::test]
async fn create_task_rejects_archived_and_terminal_epic() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;

    sqlx::query(
        "UPDATE epics SET archived = 1, archive_actor_id = ?1, \
         archive_reason = 'done', archive_created_at = ?2 WHERE id = ?3",
    )
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(e.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let err = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "T".to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));

    sqlx::query(
        "UPDATE epics SET archived = 0, archive_actor_id = NULL, \
         archive_reason = NULL, archive_created_at = NULL, \
         status = 'done' WHERE id = ?1",
    )
    .bind(e.id.to_string())
    .execute(f.store.pool())
    .await
    .unwrap();

    let err = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "T".to_string(),
                type_key: "code".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
}

#[tokio::test]
async fn create_task_rejects_archived_type_key() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;

    sqlx::query("UPDATE task_types SET archived = 1 WHERE project_id = ?1 AND key = 'design'")
        .bind(project.id.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();

    let err = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            project.id,
            e.id,
            TaskCreate {
                title: "T".to_string(),
                type_key: "design".to_string(),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "type_key",
            ..
        }
    ));
}

#[tokio::test]
async fn update_task_empty_patch_and_policy_change_require_owner() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t = task(&f, project.id, e.id, "T").await;

    let err = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            t.id,
            TaskPatch::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "patch", .. }
    ));

    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;
    let err = f
        .store
        .update_task(
            ctx(&agent, &f.clock, Some(1)),
            project.id,
            t.id,
            TaskPatch {
                plan_review: Some(ReviewPolicy::None),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));
}

#[tokio::test]
async fn update_task_rejects_active_claims_and_pending_reviews() {
    let f = fixture().await;
    let project = project(&f, "P").await;
    let goal = goal(&f, project.id, "G").await;
    let e = epic(&f, project.id, goal.id, "E").await;
    let t = task(&f, project.id, e.id, "T").await;
    let patch = TaskPatch {
        title: Some("Renamed".to_string()),
        ..Default::default()
    };
    // Direct-SQL fixture: claim and submission commands land in steps 009/011.
    sqlx::query(
        "INSERT INTO claims (id, task_id, actor_id, phase, acquired_at, expires_at, \
         status, task_revision, lease_hash, project_id) VALUES (?1, ?2, ?3, 'execute', ?4, ?5, \
         'active', 1, 'hash', \
             (SELECT project_id FROM tasks WHERE id = ?2))",
    )
    .bind(Uuid::new_v7(uuid::Timestamp::now(uuid::NoContext)).to_string())
    .bind(t.id.to_string())
    .bind(f.owner.id.to_string())
    .bind(format_ts(&f.clock.now()))
    .bind(format_ts(&(f.clock.now() + chrono::Duration::minutes(30))))
    .execute(f.store.pool())
    .await
    .unwrap();
    let err = f
        .store
        .update_task(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            t.id,
            patch.clone(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ActiveWork(_)));

    // Expiring exactly now is inactive (plan/04): the edit goes through.
    sqlx::query("UPDATE claims SET expires_at = ?1 WHERE task_id = ?2")
        .bind(format_ts(&f.clock.now()))
        .bind(t.id.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();
    let updated = f
        .store
        .update_task(ctx(&f.owner, &f.clock, Some(1)), project.id, t.id, patch)
        .await
        .unwrap();
    assert_eq!(updated.value.title, "Renamed");
}

#[tokio::test]
async fn block_task_blocks_revokes_claim_and_keeps_submission() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;
    let claim = seed_claim_row(&f, s.task.id).await;
    seed_submission_row(&f, s.task.id).await;

    let blocked = f
        .store
        .block_task(
            ctx(&agent, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "  scope changed  ".to_string(),
        )
        .await
        .unwrap();
    let block = blocked.value.block.expect("block record");
    assert_eq!(block.reason, "scope changed");
    assert_eq!(block.actor_id, agent.id);
    assert_eq!(blocked.value.revision.value(), 2);
    assert_eq!(
        claim_state(&f, &claim).await,
        ("revoked".into(), "scope changed".into())
    );
    let pending: String = sqlx::query_scalar("SELECT status FROM submissions WHERE task_id = ?1")
        .bind(s.task.id.to_string())
        .fetch_one(f.store.pool())
        .await
        .unwrap();
    assert_eq!(pending, "pending");
    let rows = event_rows(&f, &blocked.events).await;
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|(_, _, _, action, reason)| action == "blockTask" && reason == "scope changed")
    );
    assert!(
        rows.iter()
            .any(|(kind, _, _, _, _)| kind == "claim.changed")
    );
    assert!(
        rows.iter()
            .any(|(kind, id, revision, _, _)| kind == "task.changed"
                && *id == s.task.id.to_string()
                && *revision == 2)
    );

    let err = f
        .store
        .block_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "again".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
}

#[tokio::test]
async fn block_task_validates_reason_and_terminal_scope() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    for reason in ["   ", &"x".repeat(REASON_MAX_CHARS + 1)] {
        let err = f
            .store
            .block_task(
                ctx(&f.owner, &f.clock, Some(1)),
                s.project,
                s.task.id,
                reason.to_string(),
            )
            .await
            .unwrap_err();
        assert!(matches!(
            err,
            DomainError::Validation {
                field: "reason",
                ..
            }
        ));
    }
    f.store
        .cancel_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "obsolete".into(),
        )
        .await
        .unwrap();
    let err = f
        .store
        .block_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "late".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
}

#[tokio::test]
async fn unblock_task_is_owner_only_and_preserves_the_cleared_reason() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;

    let err = f
        .store
        .unblock_task(ctx(&f.owner, &f.clock, Some(1)), s.project, s.task.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));

    f.store
        .block_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "waiting on design".into(),
        )
        .await
        .unwrap();
    let err = f
        .store
        .unblock_task(ctx(&agent, &f.clock, Some(2)), s.project, s.task.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));

    let unblocked = f
        .store
        .unblock_task(ctx(&f.owner, &f.clock, Some(2)), s.project, s.task.id)
        .await
        .unwrap();
    assert!(unblocked.value.block.is_none());
    assert_eq!(unblocked.value.revision.value(), 3);
    let rows = event_rows(&f, &unblocked.events).await;
    // The unblock event preserves the cleared block reason (plan/08).
    assert!(
        rows.iter()
            .all(|(_, _, _, action, reason)| action == "unblockTask"
                && reason == "waiting on design")
    );
}

#[tokio::test]
async fn cancel_task_completes_phase_revokes_claims_and_withdraws_submissions() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    let claim = seed_claim_row(&f, s.task.id).await;
    let submission = seed_submission_row(&f, s.task.id).await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;

    let err = f
        .store
        .cancel_task(
            ctx(&agent, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "nope".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));

    let cancelled = f
        .store
        .cancel_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "superseded".into(),
        )
        .await
        .unwrap();
    assert_eq!(
        task_state(&f, s.task.id).await,
        ("cancelled".into(), "complete".into(), 2)
    );
    let record = cancelled.value.cancellation.expect("cancellation record");
    assert_eq!(record.reason, "superseded");
    assert_eq!(
        claim_state(&f, &claim).await,
        ("revoked".into(), "superseded".into())
    );
    let (status, withdraw_reason): (String, String) =
        sqlx::query_as("SELECT status, withdraw_reason FROM submissions WHERE id = ?1")
            .bind(&submission)
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(
        (status.as_str(), withdraw_reason.as_str()),
        ("withdrawn", "superseded")
    );
    let rows = event_rows(&f, &cancelled.events).await;
    assert!(
        rows.iter()
            .any(|(kind, _, _, _, _)| kind == "submission.changed")
    );

    let err = f
        .store
        .cancel_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "twice".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::TerminalScope));
}

#[tokio::test]
async fn waive_task_needs_owner_a_cancelled_task_and_no_prior_waiver() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;

    let err = f
        .store
        .waive_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "early".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));

    f.store
        .cancel_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "obsolete".into(),
        )
        .await
        .unwrap();
    let err = f
        .store
        .waive_task(
            ctx(&agent, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "nope".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));

    let waived = f
        .store
        .waive_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "not needed".into(),
        )
        .await
        .unwrap();
    assert_eq!(waived.value.waiver.expect("waiver").reason, "not needed");
    // The waiver changes the epic's completion denominator: one epic bump.
    assert_eq!(epic_state(&f, s.epic.id).await.1, 2);

    let err = f
        .store
        .waive_task(
            ctx(&f.owner, &f.clock, Some(3)),
            s.project,
            s.task.id,
            "twice".into(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
}

#[tokio::test]
async fn waiving_the_last_cancelled_task_completes_the_epic_once() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    let done = task(&f, s.project, s.epic.id, "Done work").await;
    f.store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(1)), s.project, done.id)
        .await
        .unwrap();
    f.store
        .cancel_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "obsolete".into(),
        )
        .await
        .unwrap();
    assert_eq!(epic_state(&f, s.epic.id).await.0, "open");

    let waived = f
        .store
        .waive_task(
            ctx(&f.owner, &f.clock, Some(2)),
            s.project,
            s.task.id,
            "not needed".into(),
        )
        .await
        .unwrap();
    // Auto-completion fires in the same command and reuses the waiver's
    // epic bump: exactly one epic.changed with the final revision.
    assert_eq!(epic_state(&f, s.epic.id).await, ("done".into(), 2));
    let rows = event_rows(&f, &waived.events).await;
    let epic_events: Vec<_> = rows
        .iter()
        .filter(|(kind, _, _, _, _)| kind == "epic.changed")
        .collect();
    assert_eq!(epic_events.len(), 1);
    assert_eq!(epic_events[0].2, 2);
}

#[tokio::test]
async fn test_driver_rejects_a_blocked_task() {
    let f = fixture().await;
    let s = lifecycle_scope(&f).await;
    f.store
        .block_task(
            ctx(&f.owner, &f.clock, Some(1)),
            s.project,
            s.task.id,
            "hold".into(),
        )
        .await
        .unwrap();
    // A blocked task can never report done in production.
    let err = f
        .store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(2)), s.project, s.task.id)
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::InvalidState(_)));
}

#[tokio::test]
async fn completing_the_last_task_cascades_across_epic_dependencies() {
    let f = fixture().await;
    let p = project(&f, "P").await;
    let g = goal(&f, p.id, "G").await;
    let first = epic(&f, p.id, g.id, "First").await;
    let first_task = task(&f, p.id, first.id, "A").await;
    let second = epic(&f, p.id, g.id, "Second").await;
    let second_task = task(&f, p.id, second.id, "B").await;
    f.store
        .create_dependency(
            ctx(&f.owner, &f.clock, None),
            p.id,
            DependencyCreate::Epic {
                dependent_id: second.id,
                prerequisite_id: first.id,
            },
        )
        .await
        .unwrap();
    f.store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(1)), p.id, second_task.id)
        .await
        .unwrap();
    // Gated by the unmet epic prerequisite.
    assert_eq!(epic_state(&f, second.id).await.0, "open");

    let completed = f
        .store
        .complete_task_for_test(ctx(&f.owner, &f.clock, Some(1)), p.id, first_task.id)
        .await
        .unwrap();
    assert_eq!(task_state(&f, first_task.id).await.0, "done");
    assert_eq!(epic_state(&f, first.id).await.0, "done");
    assert_eq!(epic_state(&f, second.id).await.0, "done");
    // One transaction, one command: task + both epics, coalesced.
    let rows = event_rows(&f, &completed.events).await;
    assert_eq!(rows.len(), 3);
    assert_eq!(
        rows.iter()
            .filter(|(kind, _, _, _, _)| kind == "epic.changed")
            .count(),
        2
    );
}

#[tokio::test]
async fn create_task_validates_title_and_description() {
    let f = fixture().await;
    let p = project(&f, "P").await;
    let g = goal(&f, p.id, "G").await;
    let e = epic(&f, p.id, g.id, "E").await;

    for title in ["   ", &"x".repeat(NAME_MAX_CHARS + 1)] {
        let err = f
            .store
            .create_task(
                ctx(&f.owner, &f.clock, None),
                p.id,
                e.id,
                TaskCreate {
                    title: title.to_string(),
                    type_key: "code".to_string(),
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, DomainError::Validation { field: "title", .. }),
            "expected title validation error for {:?}",
            title
        );
    }

    let err = f
        .store
        .create_task(
            ctx(&f.owner, &f.clock, None),
            p.id,
            e.id,
            TaskCreate {
                title: "Valid".to_string(),
                type_key: "code".to_string(),
                description: Some("d".repeat(DESCRIPTION_MAX_CHARS + 1)),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "description",
            ..
        }
    ));
}
