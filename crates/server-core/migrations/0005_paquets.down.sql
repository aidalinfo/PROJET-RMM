DROP TABLE rmm.machine_pending_updates;
ALTER TABLE rmm.machines DROP COLUMN updates_scanned_at;
DROP TABLE rmm.deployment_events;
DROP TABLE rmm.deployment_targets;
DROP TABLE rmm.deployments;
DROP TABLE rmm.maintenance_windows;
DROP TABLE rmm.package_versions;
DROP TABLE rmm.packages;
