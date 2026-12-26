-- Whether the uploader checked "Allow download and remove" on /share.
-- Existing rows keep the safe default: they were created before the checkbox existed,
-- so the recipient never gets the "Download and remove" button for them.
ALTER TABLE share_files ADD COLUMN IF NOT EXISTS remove_on_download BOOLEAN NOT NULL DEFAULT FALSE;