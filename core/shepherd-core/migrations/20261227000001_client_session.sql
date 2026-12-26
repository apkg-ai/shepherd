-- plan/03: a report records the reporting client's session, empty when none.
ALTER TABLE sessions ADD COLUMN client TEXT NOT NULL DEFAULT '';
ALTER TABLE sessions ADD COLUMN client_session_id TEXT NOT NULL DEFAULT '';
