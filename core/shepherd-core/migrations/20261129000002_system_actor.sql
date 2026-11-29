-- plan/08: system.expire events are attributed to a fixed System actor,
-- kind=human for wire compatibility. Revoked and credential-less, it can
-- never authenticate. The id is ActorId::SYSTEM.
INSERT INTO actors (id, kind, label, revoked, created_at)
VALUES ('00000000-0000-0000-0000-000000000001', 'human', 'System', 1, '2026-09-14T00:00:00.000Z');
