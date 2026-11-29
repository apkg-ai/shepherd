-- Expired replay records are pruned in small batches by expires_at alone;
-- the (actor_id,key) primary key cannot serve that range.
CREATE INDEX idempotency_expiry ON idempotency(expires_at);
