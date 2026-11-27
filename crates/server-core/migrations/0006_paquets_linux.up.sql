-- Lot 9 : paquets Linux (`.deb`, `.rpm`) au dépôt et machines « non applicables » d'un déploiement.
-- Un `.deb` ou un `.rpm` est un fichier déposé comme un MSI (empreinte SHA-256 calculée au dépôt,
-- vérifiée par l'agent Linux avant exécution). Une machine d'un GROUPE dont le système ne convient
-- pas au contenu déployé (MSI sur Linux, `.rpm` sur Debian, correctifs Windows sur Linux) est
-- figée `not_applicable` à la création : ni envoyée, ni relancée, ni comptée en échec.

ALTER TABLE rmm.package_versions DROP CONSTRAINT package_versions_kind_check;
ALTER TABLE rmm.package_versions ADD CONSTRAINT package_versions_kind_check
    CHECK (kind IN ('msi', 'exe', 'winget', 'deb', 'rpm'));

ALTER TABLE rmm.deployments DROP CONSTRAINT deployments_package_kind_check;
ALTER TABLE rmm.deployments ADD CONSTRAINT deployments_package_kind_check
    CHECK (package_kind IS NULL OR package_kind IN ('msi', 'exe', 'winget', 'deb', 'rpm'));

ALTER TABLE rmm.deployment_targets DROP CONSTRAINT deployment_targets_status_check;
ALTER TABLE rmm.deployment_targets ADD CONSTRAINT deployment_targets_status_check CHECK (
    status IN ('pending', 'running', 'succeeded', 'succeeded_reboot_required', 'failed',
               'offline', 'cancelled', 'not_applicable')
);
