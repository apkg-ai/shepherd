use std::fmt::Write as _;
use std::path::Path;
use std::process::ExitCode;

use anyhow::Context;
use shepherd_core::storage::StorageError;
use shepherd_core::storage::maintenance::{self, DoctorReport};

pub async fn run(data_dir: &Path, json: bool) -> anyhow::Result<ExitCode> {
    let report = match maintenance::doctor(data_dir, chrono::Utc::now()).await {
        Err(StorageError::DaemonLocked { .. }) => {
            anyhow::bail!(
                "the daemon is running in {}; stop it first",
                data_dir.display()
            )
        }
        other => other.context("doctor could not inspect the data directory")?,
    };
    let output = if json {
        serde_json::to_string_pretty(&report)? + "\n"
    } else {
        render(&report)
    };
    print!("{output}");
    Ok(if report.passed() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

fn render(report: &DoctorReport) -> String {
    let mut out = format!("doctor: {}\n", report.status);
    let paths = &report.paths;
    let _ = writeln!(out, "data directory  {}", paths.data_dir);
    let _ = writeln!(out, "database        {}", paths.database);
    if let Some(schema) = &report.schema {
        let version = schema.version.map_or("missing".into(), |v| v.to_string());
        let export = schema.export_version.as_deref().unwrap_or("missing");
        let _ = writeln!(
            out,
            "schema          version {version}, export {export}, {}/{} migrations applied",
            schema.migrations_applied, schema.migrations_known
        );
        if !schema.migrations_pending.is_empty() {
            let _ = writeln!(
                out,
                "                pending {:?}; the next start applies them",
                schema.migrations_pending
            );
        }
    }
    if let Some(storage) = &report.storage {
        let _ = writeln!(
            out,
            "storage         {} bytes, {} bytes of WAL, {} pages of {} bytes, {} free",
            storage.database_bytes,
            storage.wal_bytes,
            storage.page_count,
            storage.page_size,
            storage.freelist_pages
        );
    }
    if let Some(expired) = report.expired_claims.as_ref().filter(|e| e.count > 0) {
        let _ = writeln!(
            out,
            "expired claims  {}; the next start's sweeper closes them",
            expired.count
        );
        for claim in &expired.claims {
            let _ = writeln!(
                out,
                "  claim {} on task {} in project {}, expired {}",
                claim.id, claim.task_id, claim.project_id, claim.expires_at
            );
        }
    }
    for issue in &report.issues {
        let _ = writeln!(out, "FAIL {}\n     {}", issue.render(), issue.action);
    }
    out
}
