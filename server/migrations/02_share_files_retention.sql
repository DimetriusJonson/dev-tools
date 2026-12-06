ALTER TABLE share_files ADD COLUMN IF NOT EXISTS expires_at TIMESTAMPTZ;

-- Rows created before the retention selector lived for a fixed three days.
UPDATE share_files SET expires_at = created_at + INTERVAL '3 days' WHERE expires_at IS NULL;