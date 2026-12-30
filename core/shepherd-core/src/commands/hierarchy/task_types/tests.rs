use super::super::test_support::*;
use super::*;

#[tokio::test]
async fn task_type_commands_enforce_key_rules_and_revisions() {
    let f = fixture().await;
    let project = project(&f, "P").await;

    let err = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            project.id,
            TaskTypeCreate {
                key: "Bad".to_string(),
                label: "Bad".to_string(),
                requires_pull_request: None,
                runs_last: None,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Validation { field: "key", .. }));

    let custom = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            project.id,
            TaskTypeCreate {
                key: "ops".to_string(),
                label: "Ops".to_string(),
                requires_pull_request: None,
                runs_last: None,
            },
        )
        .await
        .unwrap()
        .value;
    assert!(!custom.builtin);

    for key in ["code", "ops"] {
        let err = f
            .store
            .create_task_type(
                ctx(&f.owner, &f.clock, None),
                project.id,
                TaskTypeCreate {
                    key: key.to_string(),
                    label: "Again".to_string(),
                    requires_pull_request: None,
                    runs_last: None,
                },
            )
            .await
            .unwrap_err();
        assert!(matches!(err, DomainError::DuplicateTaskTypeKey { key: dup } if dup == key));
    }

    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            TaskTypeId::generate(f.clock.now()),
            TaskTypePatch::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::NotFound));
    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(5)),
            project.id,
            custom.id,
            TaskTypePatch::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::RevisionConflict { .. }));

    let renamed = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            project.id,
            custom.id,
            TaskTypePatch {
                label: Some("Operations".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert_eq!(renamed.revision.value(), 2);
    assert_eq!(renamed.label, "Operations");
    assert_eq!(renamed.key, "ops");
    assert!(!renamed.archived);

    // Archived registry entries are frozen; the flag is one-way.
    sqlx::query("UPDATE task_types SET archived = 1 WHERE id = ?1")
        .bind(custom.id.to_string())
        .execute(f.store.pool())
        .await
        .unwrap();
    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(2)),
            project.id,
            custom.id,
            TaskTypePatch::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::ArchivedScope));
}

#[tokio::test]
async fn update_task_type_rejects_archive_reversal_and_validates_label() {
    let f = fixture().await;
    let p = project(&f, "P").await;
    let custom = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            p.id,
            TaskTypeCreate {
                key: "ops".to_string(),
                label: "Ops".to_string(),
                requires_pull_request: None,
                runs_last: None,
            },
        )
        .await
        .unwrap()
        .value;

    // Clearing the archive flag is rejected: archival is one-way.
    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            p.id,
            custom.id,
            TaskTypePatch {
                archived: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation {
            field: "archived",
            ..
        }
    ));

    // Blank label is rejected.
    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            p.id,
            custom.id,
            TaskTypePatch {
                label: Some("   ".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "label", .. }
    ));
}

#[tokio::test]
async fn create_task_type_rejects_agents() {
    let f = fixture().await;
    let p = project(&f, "P").await;
    let agent = person(&f.clock, ActorKind::Agent, "agent");
    register(&f.store, &agent).await;

    let err = f
        .store
        .create_task_type(
            ctx(&agent, &f.clock, None),
            p.id,
            TaskTypeCreate {
                key: "ops".to_string(),
                label: "Ops".to_string(),
                requires_pull_request: None,
                runs_last: None,
            },
        )
        .await
        .unwrap_err();
    assert!(matches!(err, DomainError::Forbidden(_)));
}

#[tokio::test]
async fn create_task_type_stores_the_pull_request_flag() {
    let f = fixture().await;
    let p = project(&f, "P").await;

    let plain = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            p.id,
            TaskTypeCreate {
                key: "ops".to_string(),
                label: "Ops".to_string(),
                requires_pull_request: None,
                runs_last: None,
            },
        )
        .await
        .unwrap()
        .value;
    assert!(!plain.requires_pull_request);

    let flagged = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            p.id,
            TaskTypeCreate {
                key: "ship".to_string(),
                label: "Ship".to_string(),
                requires_pull_request: Some(true),
                runs_last: None,
            },
        )
        .await
        .unwrap()
        .value;
    assert!(flagged.requires_pull_request);
}

#[tokio::test]
async fn patching_the_flag_bumps_revision_and_other_patches_keep_it() {
    let f = fixture().await;
    let p = project(&f, "P").await;
    // Builtin types are patchable like labels; find the seeded code type.
    let code_id: String =
        sqlx::query_scalar("SELECT id FROM task_types WHERE project_id = ?1 AND key = 'code'")
            .bind(p.id.to_string())
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    let code_id = TaskTypeId::from_uuid(code_id.parse().unwrap());

    // A patch carrying only the flag passes the at-least-one-field guard.
    let flagged = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            p.id,
            code_id,
            TaskTypePatch {
                requires_pull_request: Some(true),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert!(flagged.requires_pull_request);
    assert_eq!(flagged.revision.value(), 2);

    // A label-only patch keeps the stored flag.
    let renamed = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(2)),
            p.id,
            code_id,
            TaskTypePatch {
                label: Some("Code".to_string()),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert!(renamed.requires_pull_request);
    assert_eq!(renamed.revision.value(), 3);

    // The flag clears again through the same patch field.
    let cleared = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(3)),
            p.id,
            code_id,
            TaskTypePatch {
                requires_pull_request: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert!(!cleared.requires_pull_request);

    // An empty patch still fails the guard on an existing type.
    let err = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(4)),
            p.id,
            code_id,
            TaskTypePatch::default(),
        )
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        DomainError::Validation { field: "patch", .. }
    ));
}

#[tokio::test]
async fn runs_last_round_trips_and_only_memory_built_in_runs_last() {
    let f = fixture().await;
    let p = project(&f, "P").await;

    // A new project has seven built-ins; only memory runs last.
    let builtins: Vec<(String, i64)> = sqlx::query_as(
        "SELECT key, runs_last FROM task_types WHERE project_id = ?1 AND builtin = 1 ORDER BY key",
    )
    .bind(p.id.to_string())
    .fetch_all(f.store.pool())
    .await
    .unwrap();
    assert_eq!(builtins.len(), 7);
    let running: Vec<&str> = builtins
        .iter()
        .filter(|(_, runs_last)| *runs_last == 1)
        .map(|(key, _)| key.as_str())
        .collect();
    assert_eq!(running, ["memory"]);

    // Create with runs_last and read it back through the list.
    let created = f
        .store
        .create_task_type(
            ctx(&f.owner, &f.clock, None),
            p.id,
            TaskTypeCreate {
                key: "wrap".to_string(),
                label: "Wrap".to_string(),
                requires_pull_request: None,
                runs_last: Some(true),
            },
        )
        .await
        .unwrap()
        .value;
    assert!(created.runs_last);
    let page = f
        .store
        .list_task_types(&p.id, &crate::queries::ListParams::default())
        .await
        .unwrap();
    let listed = page
        .items
        .iter()
        .find(|t| t.id == created.id)
        .expect("the created type is listed");
    assert!(listed.runs_last);

    // A patch carrying only runs_last passes the guard and bumps the revision.
    let patched = f
        .store
        .update_task_type(
            ctx(&f.owner, &f.clock, Some(1)),
            p.id,
            created.id,
            TaskTypePatch {
                runs_last: Some(false),
                ..Default::default()
            },
        )
        .await
        .unwrap()
        .value;
    assert!(!patched.runs_last);
    assert_eq!(patched.revision.value(), 2);
}
