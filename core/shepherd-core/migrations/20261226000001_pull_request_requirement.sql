-- plan/03: a task type can require a pull request; a session carries its URL.
ALTER TABLE task_types ADD COLUMN requires_pull_request INTEGER NOT NULL DEFAULT 0 CHECK (requires_pull_request IN (0,1));
ALTER TABLE sessions ADD COLUMN pull_request_url TEXT NOT NULL DEFAULT '';
