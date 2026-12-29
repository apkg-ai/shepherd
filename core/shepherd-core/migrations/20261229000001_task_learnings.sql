-- plan/03: a successful execute report may record what the task learned.
ALTER TABLE sessions ADD COLUMN learnings TEXT NOT NULL DEFAULT '';
-- plan/03: existing projects use memory, like new ones.
UPDATE projects SET settings = json_set(settings, '$.memory', json('true'));
