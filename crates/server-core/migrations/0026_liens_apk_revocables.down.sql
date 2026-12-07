DROP INDEX rmm.agent_download_links_expires_idx;
ALTER TABLE rmm.agent_download_links
    DROP COLUMN revoked_by,
    DROP COLUMN revoked_at,
    DROP COLUMN max_downloads;
