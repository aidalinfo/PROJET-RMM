-- Retour à 0005 : refusé par la base tant qu'une version `.deb`/`.rpm` ou une cible
-- `not_applicable` existe (les supprimer d'abord).
ALTER TABLE rmm.deployment_targets DROP CONSTRAINT deployment_targets_status_check;
ALTER TABLE rmm.deployment_targets ADD CONSTRAINT deployment_targets_status_check CHECK (
    status IN ('pending', 'running', 'succeeded', 'succeeded_reboot_required', 'failed',
               'offline', 'cancelled')
);

ALTER TABLE rmm.deployments DROP CONSTRAINT deployments_package_kind_check;
ALTER TABLE rmm.deployments ADD CONSTRAINT deployments_package_kind_check
    CHECK (package_kind IS NULL OR package_kind IN ('msi', 'exe', 'winget'));

ALTER TABLE rmm.package_versions DROP CONSTRAINT package_versions_kind_check;
ALTER TABLE rmm.package_versions ADD CONSTRAINT package_versions_kind_check
    CHECK (kind IN ('msi', 'exe', 'winget'));
