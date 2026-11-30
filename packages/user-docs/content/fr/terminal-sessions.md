# Sessions terminal enregistrées

Le contenu des sessions terminal (PowerShell, cmd, shell) ouvertes depuis la console est enregistré : ce qui s’affiche, ce qui est tapé et par qui. Les propriétaires et administrateurs de l’organisation peuvent ensuite relire chaque session.

## Ce qui est enregistré

Pour chaque session terminal, le serveur conserve :

- **la sortie** : tout ce qui s’affiche dans le terminal ;
- **les saisies** : chaque touche tapée, avec le membre qui l’a tapée quand plusieurs techniciens partagent la session ;
- **les redimensionnements** de la fenêtre, et la fin du processus.

Tant que l’enregistrement est actif, la fenêtre du terminal affiche le bandeau **Session enregistrée**.

> [!WARNING]
> Les saisies sont enregistrées telles qu’elles sont tapées, **mots de passe compris** : même quand le terminal masque ce que vous tapez, les touches passent par le serveur. Évitez de taper un mot de passe dans une session enregistrée si ce n’est pas nécessaire.

La sortie enregistrée est plafonnée par session : au-delà, l’enregistrement est marqué **Incomplet** et seules les saisies continuent d’être enregistrées. Si le serveur est saturé, une partie du contenu peut aussi manquer ; la session, elle, n’est jamais ralentie ni coupée.

## Qui peut relire une session

Seuls les **propriétaires** et **administrateurs** de l’organisation relisent les enregistrements, dans **Événements › Sessions terminal**. Chaque relecture est elle-même consignée dans le journal d’audit, avec le nom de la personne qui l’a faite.

Depuis le journal **Événements**, l’ouverture et la fin d’une session terminal enregistrée portent le lien **Revoir la session**.

## Relire une session

La page de relecture propose deux vues :

1. **Relecture** : le terminal est rejoué tel qu’il s’est affiché, avec lecture, pause, vitesse (1× à 8×), retour au début et accès direct à la fin.
2. **Saisies** : les lignes tapées, une par Entrée, avec l’heure et le membre. Les touches spéciales sont rendues visibles (`^C`, `⌫`, flèches) mais pas appliquées : une ligne corrigée montre aussi les caractères effacés.

## Durée de conservation

Les enregistrements sont conservés aussi longtemps que le journal d’audit (réglage `RMM_AUDIT_RETENTION_DAYS` du serveur, 365 jours par défaut), puis supprimés automatiquement.

## Désactiver l’enregistrement

L’enregistrement est activé par défaut. Un propriétaire ou un administrateur peut le couper dans **Paramètres › Politiques de sécurité**, réglage **Enregistrer le contenu des sessions terminal**. Le changement est consigné dans le journal d’audit et vaut pour les sessions ouvertes ensuite : une session déjà ouverte reste enregistrée jusqu’à sa fin.

Même désactivé, l’ouverture, les connexions et la fin de chaque session restent journalisées.
