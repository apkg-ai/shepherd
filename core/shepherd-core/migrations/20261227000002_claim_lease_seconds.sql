-- plan/04: a renew without a TTL extends the claim by its own lease length.
ALTER TABLE claims ADD COLUMN lease_seconds INTEGER NOT NULL DEFAULT 300 CHECK (lease_seconds BETWEEN 30 AND 900);
