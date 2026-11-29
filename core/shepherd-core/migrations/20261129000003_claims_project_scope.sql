-- Rebuilt rather than altered so project_id is NOT NULL; no table references claims.
ALTER TABLE claims RENAME TO claims_unscoped;

CREATE TABLE claims (
  id TEXT PRIMARY KEY NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects(id) DEFERRABLE INITIALLY DEFERRED,
  task_id TEXT NOT NULL REFERENCES tasks(id) DEFERRABLE INITIALLY DEFERRED,
  actor_id TEXT NOT NULL REFERENCES actors(id) DEFERRABLE INITIALLY DEFERRED,
  phase TEXT NOT NULL CHECK (phase IN ('plan','execute','review')),
  submission_id TEXT REFERENCES submissions(id) DEFERRABLE INITIALLY DEFERRED,
  acquired_at TEXT NOT NULL,
  expires_at TEXT NOT NULL,
  status TEXT NOT NULL CHECK (status IN ('active','released','expired','revoked','reported')),
  task_revision INTEGER NOT NULL,
  plan_revision_id TEXT REFERENCES document_revisions(id) DEFERRABLE INITIALLY DEFERRED,
  lease_hash TEXT NOT NULL,
  closed_at TEXT,
  close_reason TEXT NOT NULL DEFAULT ''
) STRICT;

INSERT INTO claims (id, project_id, task_id, actor_id, phase, submission_id, acquired_at,
  expires_at, status, task_revision, plan_revision_id, lease_hash, closed_at, close_reason)
SELECT c.id, t.project_id, c.task_id, c.actor_id, c.phase, c.submission_id, c.acquired_at,
  c.expires_at, c.status, c.task_revision, c.plan_revision_id, c.lease_hash, c.closed_at,
  c.close_reason
FROM claims_unscoped c JOIN tasks t ON t.id = c.task_id;

DROP TABLE claims_unscoped;

CREATE UNIQUE INDEX one_active_claim_per_task ON claims(task_id) WHERE status='active';
CREATE INDEX claims_expiry ON claims(status,expires_at);
CREATE INDEX claims_project_page ON claims(project_id,acquired_at,id);
