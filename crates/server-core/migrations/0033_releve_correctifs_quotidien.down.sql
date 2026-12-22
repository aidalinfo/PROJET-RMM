ALTER TABLE rmm.machines
    DROP COLUMN updates_scan_requested_at,
    DROP COLUMN updates_scan_request_id,
    DROP COLUMN updates_scan_failed_at,
    DROP COLUMN updates_scan_error;
