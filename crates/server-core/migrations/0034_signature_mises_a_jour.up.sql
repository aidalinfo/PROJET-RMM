-- Signature détachée des mises à jour de l'agent (ADR 0044) : posée à la publication d'un binaire
-- Windows, Linux ou macOS, transmise telle quelle à l'agent avec l'ordre de mise à jour.
-- NULL : version publiée sans signature (avant cette migration, paquets deb et rpm, APK).
--
-- Migration NON destructive : une colonne facultative, sans valeur par défaut (aucune réécriture de
-- la table). Un serveur de la version précédente l'ignore. Table de l'instance, sans organisation
-- (exception C3 inchangée).
ALTER TABLE rmm.agent_releases
    ADD COLUMN update_signature text
        CHECK (update_signature IS NULL OR char_length(update_signature) <= 200);
