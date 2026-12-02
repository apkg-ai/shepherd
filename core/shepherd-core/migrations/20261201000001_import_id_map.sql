-- plan/13: each import's old-to-new ID map, kept so a replay returns it in full.
CREATE TABLE import_id_map (
  project_id TEXT NOT NULL REFERENCES projects(id),
  old_id TEXT NOT NULL,
  new_id TEXT NOT NULL,
  PRIMARY KEY (project_id, old_id)
) STRICT;
