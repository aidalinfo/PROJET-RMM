-- Ce que la console affiche d'une machine sans relire l'inventaire complet :
-- - `capabilities` : fonctions annoncées par l'agent à sa dernière connexion (poignée de main),
--   en noms snake_case (`desktop`, `files`…) ; NULL tant que l'agent ne s'est pas reconnecté depuis
--   cette migration (inconnu, à ne pas confondre avec « aucune ») ;
--   (l'adresse d'où l'agent se connecte n'est pas retenue : derrière le proxy TCP du déploiement,
--   la passerelle ne voit que l'adresse du proxy) ;
-- - `logged_on_users`, `ip_addresses` : utilisateurs connectés et adresses des interfaces, tirés du
--   dernier inventaire (bornés à l'écriture).
ALTER TABLE rmm.machines
    ADD COLUMN capabilities text[],
    ADD COLUMN logged_on_users text[] NOT NULL DEFAULT '{}',
    ADD COLUMN ip_addresses text[] NOT NULL DEFAULT '{}';
