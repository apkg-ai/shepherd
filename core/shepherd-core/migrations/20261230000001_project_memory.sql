-- plan/03: a runs-last task type gates execution on the epic's other tasks.
ALTER TABLE task_types ADD COLUMN runs_last INTEGER NOT NULL DEFAULT 0 CHECK (runs_last IN (0,1));

-- No-op in the migrator's transaction; the autocommit schema test needs it.
PRAGMA foreign_keys=OFF;
-- Cyclic deferred FK pair with document_revisions: copy, drop, recreate, re-insert.
CREATE TEMP TABLE documents_copy AS SELECT * FROM documents;
DROP TABLE documents;
CREATE TABLE documents (
  id TEXT PRIMARY KEY NOT NULL,
  revision INTEGER NOT NULL CHECK (revision >= 1),
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  project_id TEXT NOT NULL REFERENCES projects(id) DEFERRABLE INITIALLY DEFERRED,
  owner_kind TEXT NOT NULL CHECK (owner_kind IN ('project','epic','task')),
  owner_id TEXT NOT NULL,
  kind TEXT NOT NULL CHECK (kind IN ('brief','plan','finding','handoff','note','decision','memory')),
  title TEXT NOT NULL,
  latest_revision_id TEXT NOT NULL REFERENCES document_revisions(id) DEFERRABLE INITIALLY DEFERRED,
  UNIQUE(id,project_id),
  CHECK (kind <> 'memory' OR (owner_kind = 'project' AND owner_id = project_id))
) STRICT;
INSERT INTO documents SELECT * FROM documents_copy;
DROP TABLE documents_copy;
CREATE INDEX documents_owner ON documents(project_id,owner_kind,owner_id,created_at,id);
CREATE INDEX documents_project_page ON documents(project_id,created_at,id);
CREATE UNIQUE INDEX documents_one_memory ON documents(project_id) WHERE kind = 'memory';
PRAGMA foreign_keys=ON;

-- A custom memory type becomes the built-in, keeping label and flags.
UPDATE task_types SET builtin = 1, runs_last = 1 WHERE key = 'memory';
-- One built-in memory type per project that lacks the key; v4 UUID per row.
INSERT INTO task_types (id, revision, created_at, updated_at, project_id, key, label, archived, builtin, requires_pull_request, runs_last)
SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' || substr(hex(randomblob(2)), 2) || '-' || substr('89ab', 1 + (abs(random()) % 4), 1) || substr(hex(randomblob(2)), 2) || '-' || hex(randomblob(6))),
  1, strftime('%Y-%m-%dT%H:%M:%fZ','now'), strftime('%Y-%m-%dT%H:%M:%fZ','now'),
  p.id, 'memory', 'Memory', 0, 1, 0, 1
FROM projects p
WHERE NOT EXISTS (SELECT 1 FROM task_types t WHERE t.project_id = p.id AND t.key = 'memory');
