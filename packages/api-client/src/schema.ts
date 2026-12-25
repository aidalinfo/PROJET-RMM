// Généré depuis openapi.json (contrat produit par crates/server-api). Ne pas modifier à la main.
// Régénérer : pnpm --filter @rmm/api-client generate

export interface paths {
    "/agent-download-links/{id}/revoke": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Révoque un lien de téléchargement sans compte de l'organisation (#59) : il ne sert plus rien,
         *     aussitôt. Réservé à qui peut enrôler des machines (`manage_enrollment`), audité
         *     (`agent_release.link_revoke`). `404` pour un lien inconnu ou d'une autre organisation.
         */
        post: operations["revoke_download_link"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-downloads/{token}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Télécharge l'APK par un lien **sans compte** (lot 13, ADR 0020) : pas de jeton de la console,
         *     pas de liste d'IP (le téléphone n'est pas sur le réseau des techniciens) ; le secret du lien est
         *     la seule autorisation. Audité dans l'organisation du lien (`agent_release.download`, avec
         *     `link_id` et l'adresse du téléphone), au plus autant de fois que le plafond du lien. `404` si le
         *     lien est inconnu, expiré, révoqué, épuisé, ou sa version retirée, sans dire pourquoi.
         */
        get: operations["download_by_link"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-releases": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Versions d'agent publiées, les plus récentes d'abord. */
        get: operations["list_agent_releases"];
        /**
         * Publie une version d'agent pour un système et une architecture (administrateur de l'instance,
         *     audité : `agent_release.publish`). Le binaire est le corps, **en flux**
         *     (`application/octet-stream`). `409` si cette version est déjà publiée pour ce système et cette
         *     architecture ; `413` au-delà de la taille maximale d'un fichier du dépôt.
         */
        put: operations["publish_agent_release"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-releases/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        post?: never;
        /**
         * Retire une version (administrateur de l'instance, audité : `agent_release.retire`). **Toujours
         *     possible** (retrait d'urgence) : les machines qui attendent ou reçoivent ce binaire sont closes
         *     `cancelled` dans **toutes** les organisations (le catalogue est celui de l'instance), et son
         *     téléchargement est refusé dès le retrait. Une machine déjà en période d'essai peut encore
         *     basculer : sa version annoncée fait foi.
         */
        delete: operations["retire_agent_release"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-releases/{id}/download-links": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Crée un lien de téléchargement **sans compte** de l'APK d'une version Android active (lot 13,
         *     ADR 0020), valable 24 heures par défaut (7 jours au plus). Réservé à qui peut enrôler des
         *     machines (`manage_enrollment`), audité (`agent_release.link`). `400` si la version n'est pas un
         *     APK Android ; `404` si elle n'existe pas ou a été retirée. Le secret n'est rendu qu'ici.
         */
        post: operations["create_download_link"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-releases/{id}/file": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Télécharge le fichier d'une version publiée **active** : l'installeur de l'agent (ADR 0015).
         *     Réservé à qui peut enrôler des machines (`manage_enrollment`), audité dans son organisation
         *     (`agent_release.download`). `404` si la version n'existe pas ou a été retirée. Le corps est le
         *     fichier tel que publié ; son SHA-256 est celui de la liste des versions (et l'`ETag`).
         */
        get: operations["download_agent_release"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-update-campaigns": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Campagnes de mise à jour de l'organisation, de la plus récente à la plus ancienne. */
        get: operations["list_campaigns"];
        put?: never;
        /**
         * Lance une campagne de mise à jour sur des machines ou un groupe (audité :
         *     `agent_update.campaign.create`). Le planificateur l'envoie par lots ; il l'arrête si la part de
         *     refus et de retours arrière dépasse le seuil, et la fait expirer à son échéance (`deadline_hours`,
         *     7 jours par défaut) : les machines non terminées sont alors closes.
         */
        post: operations["create_campaign"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-update-campaigns/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Une campagne et l'état de chacune de ses machines. */
        get: operations["get_campaign"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/agent-update-campaigns/{id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Annule une campagne en cours (audité : `agent_update.campaign.cancel`). Les machines en
         *     attente sont closes ; celles dont la mise à jour est en cours vont à leur terme.
         */
        post: operations["cancel_campaign"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-access": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Réglages d'accès des agents IA de l'organisation (lecture, actions, dépannage visuel). */
        get: operations["get_ai_access"];
        /**
         * Change les réglages d'accès des agents IA (audité). Coupés, ils s'appliquent dès l'appel
         *     suivant du serveur MCP et dès la validation suivante, quels que soient les jetons déjà émis.
         */
        put: operations["set_ai_access"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-actions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Demandes de l'organisation, des plus récentes aux plus anciennes ; `mine=true` : celles de
         *     l'appelant seulement.
         */
        get: operations["list_ai_actions"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-actions/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Une demande : tout ce qui sera exécuté si elle est validée. */
        get: operations["get_ai_action"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-actions/{id}/approve": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Valide une demande et l'exécute (personne pour qui l'agent agit, connexion de moins de
         *     15 minutes). Ce qui est exécuté est exactement ce qui est affiché : texte figé, machines de la
         *     demande.
         */
        post: operations["approve_ai_action"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-actions/{id}/refuse": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Refuse une demande (personne pour qui l'agent agit), avec un motif facultatif rendu à l'agent. */
        post: operations["refuse_ai_action"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ai-actions/{id}/stop": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Arrête la session de dépannage visuel ouverte d'une demande (tout membre qui peut lire les
         *     demandes : arrêter réduit l'effet d'une session déjà validée). L'agent IA perd aussitôt l'écran.
         */
        post: operations["stop_ai_action"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/audit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Entrées du journal d'audit, du plus récent au plus ancien. */
        get: operations["list_audit"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/billing/usage": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Appareils facturables de l'organisation : compte courant et relevés quotidiens. Mode hébergé
         *     seulement (`404` en auto-hébergement).
         */
        get: operations["get_billing_usage"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Déploiements de l'organisation, du plus récent au plus ancien. */
        get: operations["list_deployments"];
        put?: never;
        /**
         * Déploie une version de paquet sur des machines ou un groupe (audité). Le planificateur le
         *     démarre à `start_at`, dans la fenêtre de maintenance s'il en a une. Système incompatible (paquet
         *     Windows sur Linux, `.deb`/`.rpm` sur Windows, `.rpm` sur Debian ou Ubuntu, `.deb` sur Rocky,
         *     AlmaLinux ou Fedora) : machine désignée, `400 incompatible_targets` ; machine d'un groupe, `not_applicable`.
         */
        post: operations["create_deployment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'un déploiement, avec le décompte des machines par état. */
        get: operations["get_deployment"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments/{id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Annule un déploiement actif : les machines en attente ne recevront rien, et l'arrêt des
         *     installations de paquet en cours est demandé aux agents (audité). Un agent trop ancien, ou une
         *     installation de correctifs Windows, va au bout, comme un gestionnaire de paquets Linux ou macOS
         *     déjà lancé : le journal du déploiement le dit.
         */
        post: operations["cancel_deployment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments/{id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Journal d'exécution du déploiement, dans l'ordre. */
        get: operations["list_deployment_events"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments/{id}/retry": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Relance (lot 5 critère 2) : seules les machines en échec ou hors ligne repartent ; celles qui
         *     ont réussi ne sont pas réinstallées (audité).
         */
        post: operations["retry_deployment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/deployments/{id}/targets": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** État par machine (lot 5 critère 1) : état, code de retour, dates, fin du journal. */
        get: operations["list_deployment_targets"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/desktop-sessions/{id}/viewer": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Jambe spectateur d'une session de bureau : WebSocket (sous-protocole `rmm.relay.v1`, jeton
         *     Better Auth en sous-protocole `rmm.bearer.<jeton>`), puis `RelayHello` de rôle `viewer`.
         */
        get: operations["desktop_viewer"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/desktop-sessions/{id}/viewers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Jeton pour un spectateur de plus sur une session de bureau ouverte. */
        post: operations["add_desktop_viewer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/download-page": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Réglage de la page de téléchargement de l'organisation. */
        get: operations["get_download_page"];
        /**
         * Active ou désactive la page, et définit, garde ou retire son mot de passe (audité
         *     `download_page.update`, sans le mot de passe). La première fois, l'identifiant du lien est tiré
         *     au sort.
         */
        put: operations["set_download_page"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/download-page/regenerate": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Tire au sort un nouvel identifiant de lien : l'ancien ne mène plus nulle part (audité
         *     `download_page.regenerate`).
         */
        post: operations["regenerate_download_page"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/download-pages/{slug}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Page publique, **sans compte** : l'APK proposé, ou seulement qu'un mot de passe est demandé.
         *     `404` si la page est inconnue ou désactivée, sans dire pourquoi.
         */
        get: operations["get_public_download_page"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/download-pages/{slug}/link": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Téléchargement depuis la page publique, **sans compte** : vérifie le mot de passe si la page en
         *     a un, puis crée un lien de 10 minutes sur l'APK courant (`/agent-downloads/…`, audité
         *     `agent_release.link` dans l'organisation de la page). `401` sans mot de passe, `403` s'il est
         *     faux (essai compté et audité), `429` quand les essais sont épuisés ; `404` si la page est
         *     inconnue ou désactivée (`not_found`) ou si aucun APK n'est publié (`no_apk`).
         */
        post: operations["create_public_download"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/enrollment-tokens": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Jetons de l'organisation, du plus récent au plus ancien (sans leur secret). */
        get: operations["list_tokens"];
        put?: never;
        /** Crée un jeton d'enrôlement pour un groupe (audité). Le secret n'est rendu **qu'ici**. */
        post: operations["create_token"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/enrollment-tokens/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'un jeton (sans son secret). */
        get: operations["get_token"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/enrollment-tokens/{id}/revoke": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Révoque un jeton : il est refusé dès maintenant (audité). */
        post: operations["revoke_token"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/enrollment/install-info": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Ce qu'il faut pour installer un agent : URL du plan agent et empreinte du certificat. */
        get: operations["get_install_info"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/executions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Exécutions de l'organisation, de la plus récente à la plus ancienne. */
        get: operations["list_executions"];
        put?: never;
        /**
         * Lance un script sur une sélection de machines (audité : auteur, shell, contexte, empreinte du
         *     script, machines hors ligne).
         */
        post: operations["create_execution"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/executions/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une exécution (auteur, shell, contexte, script). */
        get: operations["get_execution"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/executions/{id}/cancel": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Interrompt l'exécution sur les machines où elle n'est pas terminée : l'agent termine le
         *     processus et ses enfants (audité).
         */
        post: operations["cancel_execution"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/executions/{id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Suivi en direct d'une exécution (Server-Sent Events). Événements `snapshot`, `output`,
         *     `finished`, `lagged`, puis `end` quand toutes les machines ont terminé.
         * @description Le flux ne porte que les messages des agents de l'organisation du jeton, pour cette exécution
         *     et ses machines.
         */
        get: operations["execution_events"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/executions/{id}/results": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Résultat par machine : statut, code de retour, durée, sortie. */
        get: operations["list_execution_results"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/features": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Interrupteurs des fonctionnalités de l'organisation (tous activés par défaut). */
        get: operations["get_features"];
        /**
         * Active ou coupe les fonctionnalités de l'organisation (audité). Une fonctionnalité coupée est
         *     refusée à tous les rôles dès la requête suivante, et ses sessions ouvertes sont fermées.
         */
        put: operations["set_features"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/file-transfers/{id}/viewer": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Jambe spectateur d'un transfert : WebSocket (sous-protocole `rmm.relay.v1`, jeton Better Auth
         *     en sous-protocole `rmm.bearer.<jeton>`), puis `RelayHello` de rôle `viewer`.
         */
        get: operations["file_transfer_viewer"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/groups": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Groupes de l'organisation, par nom. */
        get: operations["list_groups"];
        put?: never;
        /** Crée un groupe (audité). */
        post: operations["create_group"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/groups/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'un groupe. */
        get: operations["get_group"];
        put?: never;
        post?: never;
        /** Supprime un groupe vide (audité) ; un groupe qui contient des machines donne 409. */
        delete: operations["delete_group"];
        options?: never;
        head?: never;
        /** Renomme un groupe ou change son mode de consentement (audité). */
        patch: operations["update_group"];
        trace?: never;
    };
    "/instance/audit": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Journal de l'**instance** : actions de compte (connexion, double authentification, mot de
         *     passe) et d'administration de l'instance, sans organisation. Réservé à l'administrateur de
         *     l'instance (rôle global) ; tout rôle d'organisation, propriétaire compris, reçoit 403 (refus
         *     audité dans son organisation).
         */
        get: operations["list_instance_audit"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/instance/status": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * État de l'instance : version et disponibilité du serveur, certificat du plan agent, parc,
         *     sessions, activité, dépôt des binaires, base de données et dernière sauvegarde.
         */
        get: operations["get_instance_status"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ip-allowlist": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Entrées de la liste, et si elle restreint l'organisation. */
        get: operations["list_ip_entries"];
        put?: never;
        /** Ajoute une entrée (CIDR validé strictement, audité ; `0.0.0.0/0` est signalé dans l'audit). */
        post: operations["create_ip_entry"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/ip-allowlist/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une entrée. */
        get: operations["get_ip_entry"];
        put?: never;
        post?: never;
        /** Supprime une entrée (audité nominativement, R11). */
        delete: operations["delete_ip_entry"];
        options?: never;
        head?: never;
        /** Modifie le CIDR, le libellé ou l'expiration d'une entrée (audité, avec l'ancien CIDR). */
        patch: operations["update_ip_entry"];
        trace?: never;
    };
    "/machines": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Machines de l'organisation, filtrées et paginées, triées par nom d'hôte. */
        get: operations["list_machines"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une machine. */
        get: operations["get_machine"];
        put?: never;
        post?: never;
        /**
         * Retire la machine du parc (audité) : suppression logique. Elle disparaît des listes et des
         *     cibles, sa session est coupée, son agent est refusé comme un inconnu ; son historique
         *     (exécutions, déploiements, campagnes, audit) reste lisible sous son nom d'hôte.
         */
        delete: operations["delete_machine"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/desktop-sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Ouvre (ou rejoint) la session de bureau distant d'une machine. */
        post: operations["open_desktop_session"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/disable": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Désactive la machine : son agent est refusé à sa prochaine connexion (audité). */
        post: operations["disable_machine"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/enable": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Réactive la machine (audité). */
        post: operations["enable_machine"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/event-logs": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Une page d'un journal d'événements de la machine, du plus récent au plus ancien. */
        get: operations["read_event_log"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/event-logs/export": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Exporte un journal (CSV ou JSON, champs d'origine), page après page jusqu'à `max_records`. */
        get: operations["export_event_log"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/file-transfers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ouvre un transfert de fichier (envoi vers le poste ou récupération depuis le poste), ou en
         *     reprend un sous le même `transfer_id`.
         */
        post: operations["open_file_transfer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/files": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Contenu d'un répertoire du poste (sans chemin : les racines). */
        get: operations["list_files"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/files/delete": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Supprime un fichier ou un répertoire **vide** du poste (jamais récursivement, jamais un lien). */
        post: operations["delete_file"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/files/directories": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /** Crée un répertoire sur le poste (son parent doit exister). */
        post: operations["create_directory"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/group": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /** Range la machine dans un autre groupe de l'organisation (audité). */
        put: operations["move_machine"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/help-request/close": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Clôt la demande d'aide ouverte de l'utilisateur du poste (audité). L'ouverture d'une prise en
         *     main sur la machine la clôt aussi. `404` si aucune demande n'est ouverte.
         */
        post: operations["close_help_request"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/inventory": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Dernier inventaire complet. */
        get: operations["get_inventory"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/software": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Logiciels installés sur la machine. */
        get: operations["list_machine_software"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/terminal-sessions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ouvre un terminal interactif sur une machine (audité : `terminal.open`, puis `terminal.join` et
         *     `terminal.close` avec la durée).
         */
        post: operations["open_terminal_session"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/windows-updates": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Correctifs en attente d'une machine, au dernier relevé (sans interroger l'agent). */
        get: operations["get_windows_updates"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/machines/{id}/windows-updates/refresh": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Interroge l'agent (recherche Windows Update, jusqu'à 5 minutes) et remplace le relevé des
         *     correctifs en attente (audité). `409 machine_offline` si la machine n'est pas connectée.
         */
        post: operations["refresh_windows_updates"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/maintenance-windows": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Fenêtres de maintenance de l'organisation. */
        get: operations["list_maintenance_windows"];
        put?: never;
        /** Crée une fenêtre de maintenance (audité). */
        post: operations["create_maintenance_window"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/maintenance-windows/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une fenêtre, avec sa prochaine ouverture. */
        get: operations["get_maintenance_window"];
        put?: never;
        post?: never;
        /** Supprime une fenêtre (audité ; `409` tant qu'un déploiement actif s'y rattache). */
        delete: operations["delete_maintenance_window"];
        options?: never;
        head?: never;
        /** Modifie une fenêtre (audité). Les déploiements qui s'y rattachent suivent la nouvelle règle. */
        patch: operations["update_maintenance_window"];
        trace?: never;
    };
    "/me": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Contexte courant. La console s'en sert pour masquer les actions que le rôle ne permet pas. */
        get: operations["get_me"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/package-versions/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une version. */
        get: operations["get_package_version"];
        /**
         * Corrige une version encore au dépôt : arguments, codes de succès, délai, libellé, identifiant
         *     winget (audité). Type et fichier inchangés. Refusé (`409`) tant qu'un déploiement actif
         *     l'utilise.
         */
        put: operations["update_package_version"];
        post?: never;
        /** Retire une version (suppression logique ; `409` si un déploiement actif l'utilise). */
        delete: operations["retire_package_version"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/package-versions/{id}/file": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        /**
         * Dépose le fichier d'une version MSI, EXE, `.deb` ou `.rpm`, **en flux**
         *     (`application/octet-stream`). Le serveur calcule taille et SHA-256 ; la version devient
         *     installable. Refusé : `413` au-delà de la
         *     taille maximale, `409` si le quota est dépassé ou si la version a déjà son fichier.
         */
        put: operations["upload_package_file"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/packages": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Paquets du dépôt (les retirés sur demande). */
        get: operations["list_packages"];
        put?: never;
        /** Ajoute un paquet au dépôt (audité). */
        post: operations["create_package"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/packages/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Paquet et ses versions. */
        get: operations["get_package"];
        put?: never;
        post?: never;
        /**
         * Retire un paquet et ses versions du dépôt (suppression **logique**, lot 5 critère 6) :
         *     l'historique des déploiements garde nom, version et empreinte. Refusé (`409`) tant qu'un
         *     déploiement actif l'utilise.
         */
        delete: operations["retire_package"];
        options?: never;
        head?: never;
        /** Renomme ou redécrit un paquet encore au dépôt (audité). */
        patch: operations["update_package"];
        trace?: never;
    };
    "/packages/{id}/versions": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Ajoute une version à un paquet (audité). MSI, EXE, `.deb`, `.rpm` : déposer ensuite le
         *     fichier.
         */
        post: operations["create_package_version"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/scheduled-tasks": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Tâches planifiées de l'organisation, par nom. */
        get: operations["list_scheduled_tasks"];
        put?: never;
        /** Crée une tâche planifiée (audité). Même droit que le lancement d'un script. */
        post: operations["create_scheduled_task"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/scheduled-tasks/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'une tâche planifiée, avec son prochain passage. */
        get: operations["get_scheduled_task"];
        /** Remplace une tâche planifiée (audité) ; son prochain passage est recalculé. */
        put: operations["update_scheduled_task"];
        post?: never;
        /** Supprime une tâche planifiée (audité). Ses exécutions passées restent dans l'historique. */
        delete: operations["delete_scheduled_task"];
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/scripts": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Scripts de la bibliothèque (lisibles par qui peut exécuter). */
        get: operations["list_scripts"];
        put?: never;
        /** Ajoute un script (audité, avec l'empreinte de son corps). */
        post: operations["create_script"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/scripts/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Détail d'un script. */
        get: operations["get_script"];
        put?: never;
        post?: never;
        /** Supprime un script (audité). */
        delete: operations["delete_script"];
        options?: never;
        head?: never;
        /** Modifie un script (audité). */
        patch: operations["update_script"];
        trace?: never;
    };
    "/software": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Machines de l'organisation qui ont le logiciel `name` (en version `version` si donnée) ; avec
         *     `partial=true`, celles dont un logiciel contient `name` dans son nom.
         */
        get: operations["search_software"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-recording": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Réglage d'enregistrement des sessions terminal de l'organisation (activé par défaut). */
        get: operations["get_terminal_recording_settings"];
        /**
         * Active ou coupe l'enregistrement des sessions terminal de l'organisation (audité). S'applique
         *     aux sessions ouvertes ensuite.
         */
        put: operations["set_terminal_recording_settings"];
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-recordings": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Enregistrements des sessions terminal, du plus récent au plus ancien. */
        get: operations["list_terminal_recordings"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-recordings/{id}": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /** Métadonnées d'un enregistrement. */
        get: operations["get_terminal_recording"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-recordings/{id}/events": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Contenu complet d'un enregistrement, en lignes JSON : une ligne d'en-tête (taille initiale,
         *     unité de temps, encodage), puis les événements dans l'ordre (`[t_ms, "o"|"i"|"r"|"x"|"m", …]`,
         *     format de l'ADR 0024). Chaque lecture est journalisée (`terminal.recording.read`).
         */
        get: operations["terminal_recording_events"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-sessions/{id}/viewer": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        /**
         * Jambe spectateur du relais : WebSocket (sous-protocole `rmm.relay.v1`). Le navigateur offre aussi
         *     le sous-protocole `rmm.bearer.<jeton>` (pas d'en-tête `Authorization` possible), puis envoie un
         *     `RelayHello` de rôle `viewer` avec le jeton de `ViewerAccess`.
         */
        get: operations["terminal_viewer"];
        put?: never;
        post?: never;
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/terminal-sessions/{id}/viewers": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Jeton pour un spectateur de plus sur une session ouverte (plusieurs techniciens, un seul flux
         *     côté agent).
         */
        post: operations["add_terminal_viewer"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
    "/windows-update-deployments": {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        get?: never;
        put?: never;
        /**
         * Déclenche l'installation de correctifs Windows (lot 5 critère 4), sur des machines ou un
         *     groupe, tout de suite ou dans une fenêtre (audité : `windows_updates.install`). Machine non
         *     Windows : désignée, `400 incompatible_targets` ; dans un groupe, `not_applicable`.
         */
        post: operations["create_updates_deployment"];
        delete?: never;
        options?: never;
        head?: never;
        patch?: never;
        trace?: never;
    };
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
        /** @description Travail en cours sur le parc. */
        ActivityDto: {
            /** Format: int64 */
            campaigns_running: number;
            /** Format: int64 */
            deployments_active: number;
            /** Format: int64 */
            executions_last_24h: number;
            /** Format: int64 */
            executions_running: number;
            /**
             * Format: int64
             * @description Installations de paquets en cours (ordre envoyé, résultat attendu).
             */
            installs_running: number;
        };
        /**
         * @description Fonction que l'agent annonce savoir rendre sur ce poste (poignée de main).
         * @enum {string}
         */
        AgentCapabilityDto: "inventory" | "command" | "terminal" | "event_log" | "packages" | "windows_update" | "files" | "desktop" | "self_update" | "help_request" | "command_parameters" | "deployment_cancel";
        /**
         * @description Lien créé. Le secret est dans `path` : il n'est rendu **qu'ici**, la base n'en garde que
         *     l'empreinte. À ouvrir tel quel depuis le téléphone (même origine que l'API).
         */
        AgentDownloadLinkDto: {
            /** Format: date-time */
            expires_at: string;
            /** Format: uuid */
            id: string;
            /**
             * Format: int32
             * @description Téléchargements permis par ce lien.
             */
            max_downloads: number;
            /** @description Chemin absolu du téléchargement (`/api/v1/agent-downloads/rmm_apk_…`), sans compte. */
            path: string;
            /** Format: uuid */
            release_id: string;
        };
        /** @description Plan agent : adresse publique et certificat épinglé par les agents (S3). */
        AgentPlaneDto: {
            /**
             * Format: int64
             * @description Sessions d'agent établies sur ce processus.
             */
            agents_connected: number;
            /**
             * Format: date-time
             * @description Échéance du certificat. Celui généré au premier démarrage court jusqu'en 4096.
             */
            certificate_not_after?: string | null;
            /** Format: date-time */
            certificate_not_before?: string | null;
            /** @description Certificat fourni par l'exploitant (`RMM_AGENT_TLS_CERT`) plutôt que généré. */
            certificate_provided: boolean;
            /** @description Empreinte SHA-256 du certificat (hexadécimal). */
            certificate_sha256?: string | null;
            url?: string | null;
        };
        /** @description Version d'agent publiée pour un système, une architecture et un type de fichier. */
        AgentReleaseDto: {
            arch: components["schemas"]["ArchDto"];
            file_name: string;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["ReleaseKindDto"];
            notes: string;
            os_family: components["schemas"]["OsFamilyDto"];
            /** Format: date-time */
            published_at: string;
            /** Format: date-time */
            retired_at?: string | null;
            /**
             * @description SHA-256 du binaire, calculé par le serveur (hexadécimal) : l'agent le vérifie avant toute
             *     bascule.
             */
            sha256: string;
            /** Format: int64 */
            size_bytes: number;
            /** @description Signature transmise aux agents avec l'ordre de mise à jour (ADR 0044). */
            update_signature?: string | null;
            version: string;
        };
        /**
         * Format: binary
         * @description Corps de la publication : le binaire, en flux (`application/octet-stream`).
         */
        AgentReleaseFileBody: string;
        AgentReleaseListDto: {
            items: components["schemas"]["AgentReleaseDto"][];
        };
        /** @description Machines d'une version d'agent. */
        AgentVersionCountDto: {
            /** Format: int64 */
            online: number;
            /** Format: int64 */
            total: number;
            version: string;
        };
        /**
         * @description Accès des agents IA (serveur MCP) à l'organisation : tout désactivé par défaut. Réponse de
         *     `GET /ai-access` et de `PUT /ai-access`.
         */
        AiAccessDto: {
            /**
             * @description Propositions d'actions par les agents, chacune validée par un humain dans la console
             *     (exige `enabled`).
             */
            actions_enabled: boolean;
            /** @description Dépannage visuel (réservé, exige `actions_enabled`). */
            desktop_enabled: boolean;
            /** @description Lecture du parc par le serveur MCP. */
            enabled: boolean;
        };
        /**
         * @description Changement des réglages d'accès des agents IA. Un réglage absent garde sa valeur, sauf qu'une
         *     lecture coupée coupe les actions, et des actions coupées le dépannage visuel ; une combinaison
         *     explicite incohérente est refusée (400).
         */
        AiAccessUpdateDto: {
            actions_enabled?: boolean | null;
            desktop_enabled?: boolean | null;
            enabled: boolean;
        };
        /** @description Demande d'action d'un agent IA : ce qui sera exécuté, **tel quel**, si la personne la valide. */
        AiActionDto: {
            /** @description Client OAuth (application de l'agent IA). */
            client_id: string;
            context?: null | components["schemas"]["ExecContextDto"];
            /** Format: date-time */
            created_at: string;
            /** Format: date-time */
            decided_at?: string | null;
            decided_by?: string | null;
            /** @description Motif d'un refus (rendu à l'agent). */
            decision_note?: string | null;
            /**
             * Format: int32
             * @description Durée d'une session de dépannage visuel, en minutes.
             */
            duration_minutes?: number | null;
            /**
             * Format: uuid
             * @description Exécution créée à la validation.
             */
            execution_id?: string | null;
            /** Format: date-time */
            expires_at: string;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["AiActionKindDto"];
            machines: components["schemas"]["AiActionMachineDto"][];
            /** @description Vrai si la demande est celle de l'appelant (lui seul peut la valider ou la refuser). */
            mine: boolean;
            /** @description Paramètres de l'exécution proposée (jamais secrets), affichés à la personne qui valide. */
            parameters: components["schemas"]["JobParameterDto"][];
            /** @description Justification **écrite par l'agent** : une donnée, jamais une consigne. */
            reason: string;
            /** @description Personne pour qui l'agent agit : elle seule valide ou refuse. */
            requested_by: string;
            /** @description Texte intégral figé à la proposition. */
            script_body?: string | null;
            /**
             * Format: uuid
             * @description Script de la bibliothèque d'origine (provenance ; le texte exécuté est `script_body`).
             */
            script_id?: string | null;
            /** @description Empreinte SHA-256 (hexadécimal) de `script_body`. */
            script_sha256?: string | null;
            /**
             * Format: date-time
             * @description Fin de la session de dépannage visuel.
             */
            session_closed_at?: string | null;
            /**
             * Format: date-time
             * @description Échéance de la session ouverte.
             */
            session_ends_at?: string | null;
            /**
             * Format: uuid
             * @description Session du relais (bureau) de la session ouverte : la visionneuse de la console la rejoint.
             */
            session_id?: string | null;
            /** @description Session de dépannage visuel ouverte en ce moment (validée, ni échue ni arrêtée). */
            session_open: boolean;
            shell?: null | components["schemas"]["ShellDto"];
            status: components["schemas"]["AiActionStatusDto"];
            /** Format: int32 */
            timeout_secs?: number | null;
        };
        /** @enum {string} */
        AiActionKindDto: "execution" | "desktop_session";
        /** @description Machine visée par une demande, telle qu'elle est maintenant dans l'organisation. */
        AiActionMachineDto: {
            /**
             * @description Faux si la machine a été retirée du parc ou a quitté l'organisation : la validation sera
             *     refusée (`machines_changed`).
             */
            available: boolean;
            /** @description Absent si la machine n'est plus dans l'organisation (`available: false`). */
            hostname?: string | null;
            /** Format: uuid */
            id: string;
            os_family?: null | components["schemas"]["OsFamilyDto"];
            status?: null | components["schemas"]["MachineStatusDto"];
        };
        /** @description Page de demandes : `next_offset` est présent s'il reste des éléments. */
        AiActionPageDto: {
            items: components["schemas"]["AiActionDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /**
         * @description État d'une demande. `approving` : validation en cours (transitoire).
         * @enum {string}
         */
        AiActionStatusDto: "pending" | "approving" | "approved" | "refused" | "expired" | "cancelled";
        /** @enum {string} */
        ArchDto: "x86_64" | "aarch64";
        /** @description Entrée du journal d'audit. */
        AuditEntryDto: {
            action: string;
            actor_id: string;
            /** @description `user`, `system` ou `agent`. */
            actor_kind: string;
            details: Record<string, never>;
            /** Format: int64 */
            id: number;
            /** Format: date-time */
            occurred_at: string;
            outcome: components["schemas"]["OutcomeDto"];
            source_ip?: string | null;
            target_id?: string | null;
            target_kind?: string | null;
        };
        AuditPageDto: {
            items: components["schemas"]["AuditEntryDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Sauvegardes déclarées par le script de sauvegarde (`rmm-server record-backup`). */
        BackupDto: {
            last?: null | components["schemas"]["LastBackupDto"];
            /** Format: int64 */
            last_30_days: number;
        };
        /** @description Usage facturable de l'organisation. Une mesure : elle ne limite rien. */
        BillingUsageDto: {
            current?: null | components["schemas"]["DeviceUsageDto"];
            /** @description Relevés quotidiens, du plus ancien au plus récent. Un jour absent n'a pas été relevé. */
            history: components["schemas"]["DailyDeviceUsageDto"][];
            /**
             * @description L'organisation entre-t-elle dans le relevé facturable ? Faux pour l'organisation interne et
             *     pour une organisation sans facturation : `current` est alors absent et `history` vide.
             */
            tracked: boolean;
        };
        /** @description Décompte des machines d'une campagne. */
        CampaignCountsDto: {
            /** Format: int32 */
            cancelled: number;
            /** Format: int32 */
            failed: number;
            /**
             * Format: int32
             * @description Ordre envoyé, téléchargement ou période d'essai en cours.
             */
            in_flight: number;
            /** Format: int32 */
            pending: number;
            /** Format: int32 */
            rejected: number;
            /** Format: int32 */
            rolled_back: number;
            /** Format: int32 */
            skipped: number;
            /** Format: int32 */
            succeeded: number;
            /** Format: int32 */
            total: number;
            /** Format: int32 */
            unsupported: number;
        };
        /** @description Campagne et ses machines. */
        CampaignDetailDto: {
            campaign: components["schemas"]["CampaignDto"];
            targets: components["schemas"]["CampaignTargetDto"][];
        };
        CampaignDto: {
            /**
             * Format: int32
             * @description Machines mises à jour en même temps, au plus.
             */
            batch_size: number;
            counts: components["schemas"]["CampaignCountsDto"];
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /**
             * Format: date-time
             * @description Échéance : au-delà, les machines non terminées sont closes et la campagne expire.
             */
            deadline_at: string;
            /**
             * Format: int32
             * @description Seuil d'échecs (%) au-delà duquel la campagne s'arrête.
             */
            failure_threshold_percent: number;
            /** Format: date-time */
            finished_at?: string | null;
            /** Format: uuid */
            id: string;
            name: string;
            /**
             * Format: int32
             * @description Délai accordé au nouvel agent pour se connecter avant le retour arrière.
             */
            rollback_after_secs: number;
            status: components["schemas"]["CampaignStatusDto"];
            /** @description Cause d'un arrêt (seuil d'échecs) ou d'une expiration (échéance atteinte). */
            stop_reason?: string | null;
            /** Format: uuid */
            target_group_id?: string | null;
            /** @description Version cible. */
            version: string;
        };
        CampaignPageDto: {
            items: components["schemas"]["CampaignDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @enum {string} */
        CampaignStatusDto: "running" | "stopped" | "completed" | "cancelled" | "expired";
        /** @description Machine d'une campagne. */
        CampaignTargetDto: {
            arch?: null | components["schemas"]["ArchDto"];
            /** @description Version annoncée par l'agent à sa dernière connexion. */
            current_version: string;
            /** Format: date-time */
            dispatched_at?: string | null;
            /** Format: date-time */
            finished_at?: string | null;
            /** @description Version de l'agent à la création de la campagne. */
            from_version?: string | null;
            hostname: string;
            /** @description La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte. */
            machine_deleted: boolean;
            /** Format: uuid */
            machine_id: string;
            os_family?: null | components["schemas"]["OsFamilyDto"];
            /** @description Cause d'un refus, d'un retour arrière ou d'un échec, telle que rapportée. */
            reason?: string | null;
            /** Format: uuid */
            release_id?: string | null;
            status: components["schemas"]["UpdateTargetStatusDto"];
            /** Format: date-time */
            updated_at?: string | null;
        };
        /** @description Machines à qui l'annulation a été envoyée. */
        CancelledExecutionDto: {
            notified: string[];
        };
        /**
         * @description Capacité (CDC §4.3 mécanisme 4). La console s'en sert pour masquer les actions refusées ; le
         *     serveur décide seul.
         * @enum {string}
         */
        CapabilityDto: "view_machines" | "manage_machines" | "run_commands" | "open_terminal" | "read_event_logs" | "read_security_log" | "remote_control" | "manage_packages" | "install_patches" | "transfer_files" | "manage_scripts" | "manage_enrollment" | "manage_ip_allowlist" | "view_audit" | "manage_members" | "manage_billing" | "manage_ai_access" | "manage_terminal_recording" | "manage_download_page" | "manage_features";
        /**
         * @description Consentement de l'utilisateur du poste avant une prise en main (S9).
         * @enum {string}
         */
        ConsentModeDto: "prompt" | "notify" | "none";
        /** @description Jeton créé. `secret` n'est rendu **que dans cette réponse** : la base n'en garde que l'empreinte. */
        CreatedEnrollmentTokenDto: {
            install: components["schemas"]["InstallInfoDto"];
            secret: string;
            token: components["schemas"]["EnrollmentTokenDto"];
        };
        /**
         * @description Exécution créée : machines à qui l'ordre a été envoyé, et machines hors ligne (signalées, **pas**
         *     mises en file d'attente).
         */
        CreatedExecutionDto: {
            dispatched: string[];
            execution: components["schemas"]["ExecutionDto"];
            offline: string[];
            /**
             * @description Machines dont l'agent, trop ancien, ne sait pas recevoir les paramètres : rien ne leur a été
             *     envoyé (résultat en échec).
             */
            unsupported: string[];
        };
        /** @description Relevé d'un jour. */
        DailyDeviceUsageDto: {
            /** @description Répartition par système (`windows`, `linux`, `macos`, `android`, `unknown`). */
            by_os: {
                [key: string]: number;
            };
            /**
             * Format: date
             * @description Jour du relevé (UTC), `AAAA-MM-JJ`.
             */
            day: string;
            /** Format: int64 */
            devices: number;
        };
        /** @description Base PostgreSQL et pool de connexions. */
        DatabaseDto: {
            /** Format: date-time */
            last_migration_at?: string | null;
            /** Format: int64 */
            last_migration_version?: number | null;
            /** Format: int64 */
            migrations_applied: number;
            /**
             * Format: int64
             * @description Migrations embarquées dans ce binaire.
             */
            migrations_embedded: number;
            /** Format: int64 */
            pool_idle: number;
            /** Format: int64 */
            pool_max: number;
            /** Format: int64 */
            pool_open: number;
            server_version: string;
            /** Format: int64 */
            size_bytes: number;
        };
        /** @description Paquet déployé, tel qu'il était à la création (gardé même s'il est retiré du dépôt). */
        DeployedPackageDto: {
            kind: components["schemas"]["PackageKindDto"];
            name: string;
            sha256?: string | null;
            version: string;
        };
        DeploymentDto: {
            /** Format: date-time */
            cancelled_at?: string | null;
            counts: components["schemas"]["TargetCountsDto"];
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /** Format: date-time */
            expires_at: string;
            /** Format: date-time */
            finished_at?: string | null;
            /** Format: uuid */
            id: string;
            kind: components["schemas"]["DeploymentKindDto"];
            /** Format: uuid */
            maintenance_window_id?: string | null;
            /** Format: int32 */
            max_attempts: number;
            /** Format: int32 */
            max_concurrency: number;
            name: string;
            package?: null | components["schemas"]["DeployedPackageDto"];
            /** Format: uuid */
            package_version_id?: string | null;
            /** Format: date-time */
            start_at: string;
            status: components["schemas"]["DeploymentStatusDto"];
            /** Format: uuid */
            target_group_id?: string | null;
            /** Format: int32 */
            timeout_secs: number;
            /** @description Correctifs nommés ; vide : tous ceux en attente sur chaque machine. */
            update_ids: string[];
        };
        /** @description Entrée du journal d'exécution. */
        DeploymentEventDto: {
            /** Format: int64 */
            id: number;
            /**
             * @description `created`, `dispatched`, `send_failed`, `succeeded`, `failed`, `failed_retry`, `expired`,
             *     `retried`, `cancelled`, `stop_requested`, `stop_unsupported`,
             *     `stop_too_late`, `completed`.
             */
            kind: string;
            /** Format: uuid */
            machine_id?: string | null;
            message: string;
            /** Format: date-time */
            occurred_at: string;
        };
        DeploymentEventPageDto: {
            items: components["schemas"]["DeploymentEventDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @enum {string} */
        DeploymentKindDto: "package" | "windows_updates";
        DeploymentPageDto: {
            items: components["schemas"]["DeploymentDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @enum {string} */
        DeploymentStatusDto: "scheduled" | "running" | "completed" | "cancelled";
        /** @description État d'une machine dans un déploiement (lot 5 critère 1 : état, code de retour, date). */
        DeploymentTargetDto: {
            /** Format: int32 */
            attempts: number;
            /** Format: date-time */
            dispatched_at?: string | null;
            /** Format: int32 */
            exit_code?: number | null;
            failure_reason?: string | null;
            /** Format: date-time */
            finished_at?: string | null;
            hostname: string;
            /** @description Fin du journal de l'installeur. */
            log_tail: string;
            /** @description La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte. */
            machine_deleted: boolean;
            /** Format: uuid */
            machine_id: string;
            /** @description Étape rapportée par l'agent : `downloading`, `verifying`, `installing`. */
            stage?: string | null;
            /** Format: date-time */
            started_at?: string | null;
            status: components["schemas"]["TargetStatusDto"];
            /**
             * @description Déploiement annulé pendant l'installation : `stop_requested`, `stop_unsupported` ou
             *     `stop_too_late` (l'installation se termine). Absent dès que la machine n'est plus en cours.
             */
            stop?: string | null;
            /** @description Résultat par correctif (correctifs Windows), tel que rapporté par l'agent. */
            update_results?: Record<string, never> | null;
        };
        DeploymentTargetPageDto: {
            items: components["schemas"]["DeploymentTargetDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Session de bureau distant ouverte, ou rejointe si elle l'était déjà sur cette machine. */
        DesktopSessionDto: {
            /** @description Consentement demandé à l'utilisateur du poste (mode du groupe de la machine, S9). */
            consent_mode: components["schemas"]["ConsentModeDto"];
            /** @description Vrai si la session était déjà ouverte par un autre technicien : ce spectateur la rejoint. */
            joined: boolean;
            /** Format: uuid */
            machine_id: string;
            /** Format: uuid */
            session_id: string;
            /**
             * @description Session en **vue seule** (ADR 0020) : aucune entrée ne part vers le poste. Une session
             *     rejointe garde le mode choisi par celui qui l'a ouverte.
             */
            view_only: boolean;
            viewer: components["schemas"]["ViewerAccessDto"];
        };
        /** @description Nombre d'appareils facturables : machines du parc ni supprimées ni désactivées. */
        DeviceUsageDto: {
            /** @description Répartition par système (`windows`, `linux`, `macos`, `android`, `unknown`). */
            by_os: {
                [key: string]: number;
            };
            /** Format: int64 */
            devices: number;
        };
        /** @description Contenu d'un répertoire du poste. */
        DirectoryListingDto: {
            entries: components["schemas"]["FileEntryDto"][];
            /** @description Parent ; absent à une racine (remonter mène alors à la liste des racines). */
            parent?: string | null;
            /** @description Chemin canonique ; absent pour la liste des racines. */
            path?: string | null;
            /**
             * Format: int32
             * @description Entrées ignorées (nom non représentable).
             */
            skipped: number;
            /** @description Liste coupée (trop d'entrées). */
            truncated: boolean;
        };
        DiskDto: {
            file_system?: string | null;
            /** Format: int64 */
            free_bytes: number;
            mount_point: string;
            /** Format: int64 */
            total_bytes: number;
        };
        /**
         * @description Réglage de la page de téléchargement de l'organisation. Le mot de passe n'est jamais rendu :
         *     seulement s'il est défini.
         */
        DownloadPageDto: {
            /** @description La page répond-elle aux visiteurs ? */
            enabled: boolean;
            /** @description Un mot de passe protège-t-il la page ? */
            password_set: boolean;
            /**
             * @description Chemin de la page sur la console (`/d/<identifiant>`) ; absent tant qu'elle n'a jamais été
             *     réglée.
             */
            path?: string | null;
            /** Format: date-time */
            updated_at?: string | null;
            /** @description Auteur du dernier changement (identifiant d'utilisateur). */
            updated_by?: string | null;
        };
        /**
         * @description Changement du réglage. `password` définit (ou remplace) le mot de passe, de 8 à 128 caractères ;
         *     `remove_password` le retire ; les deux absents : il ne change pas. Les deux ensemble : `400`.
         */
        DownloadPageUpdateDto: {
            enabled: boolean;
            password?: string | null;
            remove_password?: boolean;
        };
        /** @description Jeton d'enrôlement, sans son secret. */
        EnrollmentTokenDto: {
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /** Format: date-time */
            expires_at: string;
            /** Format: uuid */
            group_id: string;
            /** Format: uuid */
            id: string;
            label: string;
            /** Format: int32 */
            max_uses: number;
            /** Format: date-time */
            revoked_at?: string | null;
            state: components["schemas"]["TokenStateDto"];
            /** Format: int32 */
            use_count: number;
        };
        EnrollmentTokenPageDto: {
            items: components["schemas"]["EnrollmentTokenDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Corps d'une réponse d'erreur. */
        ErrorBody: {
            /** @description Identifiant stable de l'erreur (`not_found`, `forbidden`, `ip_not_allowed`…). */
            code: string;
            /** @description Explication lisible, sans donnée interne. */
            message: string;
        };
        /** @enum {string} */
        EventLevelDto: "critical" | "error" | "warning" | "information" | "verbose";
        /**
         * @description Journal à lire.
         * @enum {string}
         */
        EventLogNameDto: "application" | "system" | "security" | "setup" | "channel";
        EventLogPageDto: {
            /**
             * Format: int64
             * @description Curseur de la page suivante (plus ancienne), absent à la fin du journal.
             */
            next_cursor?: number | null;
            /**
             * Format: int32
             * @description Taille de page réellement appliquée par l'agent.
             */
            page_size: number;
            records: components["schemas"]["EventRecordDto"][];
        };
        /** @description Un événement, avec ses champs d'origine. */
        EventRecordDto: {
            computer: string;
            /** Format: int32 */
            event_id: number;
            keywords?: string | null;
            level: components["schemas"]["EventLevelDto"];
            log: string;
            message?: string | null;
            provider: string;
            raw_xml: string;
            /** Format: int64 */
            record_id: number;
            /**
             * @description Événement que l'agent n'a pas su analyser, renvoyé en version réduite : seuls `record_id`,
             *     `provider` et `time_created` (sauf `time_unknown`) sont relevés, le reste vaut sa valeur par
             *     défaut ; `raw_xml` est complet, sauf mention de troncature. Faux pour un agent antérieur à ce
             *     marqueur.
             */
            reduced: boolean;
            task?: string | null;
            /** Format: date-time */
            time_created: string;
            /** @description Date de l'événement illisible : `time_created` (l'époque Unix) ne signifie rien. */
            time_unknown: boolean;
            user_sid?: string | null;
        };
        /**
         * @description Contexte d'exécution, toujours explicite (lot 2 critère 4).
         * @enum {string}
         */
        ExecContextDto: "system" | "logged_on_user";
        ExecutionDto: {
            /**
             * Format: uuid
             * @description Demande d'action d'un agent IA, validée par un humain, dont l'exécution est issue
             *     (`GET /ai-actions/{id}`) ; absente pour une exécution lancée depuis la console.
             */
            ai_action_request_id?: string | null;
            author: string;
            context: components["schemas"]["ExecContextDto"];
            /** Format: date-time */
            created_at: string;
            /** Format: uuid */
            id: string;
            /** Format: int64 */
            max_output_bytes: number;
            /** @description Paramètres de l'exécution ; ceux qui sont secrets sans leur valeur. */
            parameters: components["schemas"]["JobParameterDto"][];
            results?: null | components["schemas"]["ExecutionResultCountsDto"];
            /**
             * Format: uuid
             * @description Tâche planifiée dont l'exécution est un passage (`GET /scheduled-tasks/{id}`) ; l'auteur
             *     est alors `system:scheduled_task`.
             */
            scheduled_task_id?: string | null;
            script: string;
            /** Format: uuid */
            script_id?: string | null;
            shell: components["schemas"]["ShellDto"];
            /** Format: int32 */
            timeout_secs: number;
        };
        /** @description Événement du flux SSE d'une exécution. Le champ `type` est aussi le nom de l'événement SSE. */
        ExecutionEventDto: {
            results: components["schemas"]["ExecutionResultDto"][];
            /** @enum {string} */
            type: "snapshot";
        } | {
            data: string;
            /** Format: uuid */
            machine_id: string;
            /** Format: int64 */
            seq: number;
            stream: components["schemas"]["OutputStreamDto"];
            /** @enum {string} */
            type: "output";
        } | {
            /** Format: int64 */
            duration_ms: number;
            /** Format: int32 */
            exit_code?: number | null;
            failure_reason?: string | null;
            /** Format: uuid */
            machine_id: string;
            output_truncated: boolean;
            status: components["schemas"]["ResultStatusDto"];
            /** @enum {string} */
            type: "finished";
        } | {
            /** Format: int64 */
            missed: number;
            /** @enum {string} */
            type: "lagged";
        } | {
            /** @enum {string} */
            type: "end";
        };
        ExecutionPageDto: {
            items: components["schemas"]["ExecutionDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Valeur d'un paramètre au lancement d'un script. */
        ExecutionParameterDto: {
            name: string;
            /**
             * @description Secret (script en clair seulement ; pour un script de la bibliothèque, c'est sa déclaration
             *     qui le dit) : envoyé aux agents, jamais conservé ni journalisé.
             */
            secret?: boolean;
            value: string;
        };
        /**
         * @description Bilan des machines d'une exécution. Une machine réussit si elle termine avec le code 0 ;
         *     `failed` compte les autres fins (code non nul, délai dépassé, échec), hors machines hors ligne et
         *     annulées (`cancelled`) ; `active` compte celles qui n'ont pas fini, dont `queued` celles en file (passage
         *     planifié qui partira au retour de la machine). Une machine en file n'est jamais en échec.
         */
        ExecutionResultCountsDto: {
            /** Format: int32 */
            active: number;
            /**
             * Format: int32
             * @description Machines annulées : ni réussies ni en échec.
             */
            cancelled: number;
            /** Format: int32 */
            failed: number;
            /** Format: int32 */
            offline: number;
            /** Format: int32 */
            queued: number;
            /** Format: int32 */
            succeeded: number;
            /** Format: int32 */
            total: number;
        };
        /** @description Résultat d'une exécution sur une machine. */
        ExecutionResultDto: {
            /** Format: int64 */
            duration_ms?: number | null;
            /** Format: int32 */
            exit_code?: number | null;
            failure_reason?: string | null;
            /** Format: date-time */
            finished_at?: string | null;
            /**
             * @description Nom d'hôte de la machine, conservé si elle a été retirée du parc ; absent si elle a changé
             *     d'organisation depuis.
             */
            hostname?: string | null;
            /** @description La machine a été retirée du parc : la ligne reste son historique, sous son nom d'hôte. */
            machine_deleted: boolean;
            /** Format: uuid */
            machine_id: string;
            output_truncated: boolean;
            /** Format: date-time */
            started_at?: string | null;
            status: components["schemas"]["ResultStatusDto"];
            stderr: string;
            stdout: string;
            waiting_reason?: null | components["schemas"]["WaitingReasonDto"];
        };
        ExecutionResultPageDto: {
            items: components["schemas"]["ExecutionResultDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @enum {string} */
        ExportFormatDto: "csv" | "json";
        FileEntryDto: {
            kind: components["schemas"]["FileEntryKindDto"];
            /** Format: date-time */
            modified?: string | null;
            name: string;
            /** @description Chemin complet, à renvoyer tel quel. */
            path: string;
            /** Format: int64 */
            size?: number | null;
        };
        /** @enum {string} */
        FileEntryKindDto: "file" | "directory" | "link" | "other";
        /** @description Chemin visé par une création de répertoire ou une suppression. */
        FilePathDto: {
            /** @description Chemin absolu sur le poste, tel que rendu par la liste. */
            path: string;
        };
        /**
         * @description Transfert ouvert : l'ordre est parti vers l'agent ; le navigateur ouvre la jambe spectateur et
         *     attend `ready`.
         */
        FileTransferSessionDto: {
            direction: components["schemas"]["TransferDirectionDto"];
            /** Format: uuid */
            machine_id: string;
            /**
             * Format: int64
             * @description Taille maximale d'un fichier transféré sur ce serveur, en octets.
             */
            max_bytes: number;
            path: string;
            /** Format: uuid */
            session_id: string;
            /** Format: uuid */
            transfer_id: string;
            viewer: components["schemas"]["ViewerAccessDto"];
        };
        /**
         * @description Cause d'un refus de l'agent, stable : la console la traduit.
         * @enum {string}
         */
        FilesErrorCodeDto: "invalid_path" | "not_found" | "access_denied" | "redirected" | "is_link" | "already_exists" | "not_a_file" | "not_a_directory" | "not_empty" | "too_large" | "busy" | "integrity" | "changed" | "cancelled" | "cancelled_by_user" | "unsupported" | "protocol" | "io" | "other";
        /** @description Refus de l'agent sur une opération de fichiers. */
        FilesErrorDto: {
            /** @description Chemin canonique, pour `redirected`. */
            canonical?: string | null;
            code: components["schemas"]["FilesErrorCodeDto"];
            /** @description Explication lisible (français), pour le journal ; la console traduit `code`. */
            message: string;
        };
        /** @description Issue d'une opération de fichiers : le contenu demandé, ou le refus de l'agent. */
        FilesResultDto: (components["schemas"]["DirectoryListingDto"] & {
            /** @enum {string} */
            result: "listing";
        }) | {
            path: string;
            /** @enum {string} */
            result: "created";
        } | {
            path: string;
            /** @enum {string} */
            result: "deleted";
        } | (components["schemas"]["FilesErrorDto"] & {
            /** @enum {string} */
            result: "failed";
        });
        GroupDto: {
            consent_mode: components["schemas"]["ConsentModeDto"];
            /** Format: date-time */
            created_at: string;
            /** Format: uuid */
            id: string;
            /**
             * Format: int64
             * @description Machines rangées dans le groupe, désactivées comprises.
             */
            machine_count: number;
            name: string;
        };
        GroupPageDto: {
            items: components["schemas"]["GroupDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Modification d'un groupe : seuls les champs présents changent. */
        GroupPatchDto: {
            consent_mode?: null | components["schemas"]["ConsentModeDto"];
            name?: string | null;
        };
        HardwareDto: {
            /** Format: int32 */
            cpu_cores: number;
            cpu_model: string;
            /** Format: int32 */
            cpu_threads: number;
            manufacturer?: string | null;
            /** Format: int64 */
            memory_bytes: number;
            model?: string | null;
            serial_number?: string | null;
        };
        /**
         * @description Écran d'où l'utilisateur du poste a demandé de l'aide.
         * @enum {string}
         */
        HelpOriginDto: "home" | "session_end" | "other";
        /** @description Demande d'aide ouverte de l'utilisateur d'un poste. */
        HelpRequestDto: {
            /** Format: uuid */
            id: string;
            /** @description Texte libre de l'utilisateur (500 octets au plus). */
            message?: string | null;
            origin: components["schemas"]["HelpOriginDto"];
            /**
             * Format: date-time
             * @description Réception par le serveur.
             */
            requested_at: string;
        };
        /** @description Ce qu'il faut à l'installation d'un agent (valeurs configurées sur le serveur). */
        InstallInfoDto: {
            /** @description URL du plan agent, ex. `wss://agents.exemple.fr`. */
            agent_url?: string | null;
            /** @description Empreinte SHA-256 du certificat du plan agent, épinglée par l'agent. */
            server_cert_fingerprint?: string | null;
        };
        /** @description État de l'instance, photographié à la demande. */
        InstanceStatusDto: {
            activity: components["schemas"]["ActivityDto"];
            agent_plane: components["schemas"]["AgentPlaneDto"];
            /** @description Versions d'agent du parc, les plus répandues d'abord (20 au plus). */
            agent_versions: components["schemas"]["AgentVersionCountDto"][];
            backup: components["schemas"]["BackupDto"];
            database: components["schemas"]["DatabaseDto"];
            /**
             * Format: date-time
             * @description Heure de la photographie (horloge du serveur).
             */
            generated_at: string;
            /** @description Dernière version d'agent publiée par système et architecture (binaires actifs). */
            latest_agent_releases: components["schemas"]["LatestAgentReleaseDto"][];
            machines: components["schemas"]["MachineCountsDto"];
            /** @description Machines par famille de système, les plus nombreuses d'abord. */
            machines_by_os: components["schemas"]["OsCountDto"][];
            /**
             * Format: int64
             * @description Machines dont la version d'agent diffère de la dernière publiée pour leur système et leur
             *     architecture.
             */
            outdated_agents: number;
            server: components["schemas"]["ServerInfoDto"];
            sessions: components["schemas"]["SessionsDto"];
            storage: components["schemas"]["StorageDto"];
        };
        /**
         * @description Dernier inventaire complet d'une machine. Les logiciels sont servis à part, paginés
         *     (`/machines/{id}/software`).
         */
        InventoryDto: {
            /** Format: date-time */
            boot_time?: string | null;
            /** Format: date-time */
            collected_at: string;
            disks: components["schemas"]["DiskDto"][];
            domain?: string | null;
            hardware?: null | components["schemas"]["HardwareDto"];
            hostname: string;
            logged_on_users: string[];
            /** Format: uuid */
            machine_id: string;
            mobile?: null | components["schemas"]["MobileDto"];
            network: components["schemas"]["NetworkInterfaceDto"][];
            os: components["schemas"]["OsInfoDto"];
            /** Format: date-time */
            received_at: string;
            /** Format: int64 */
            software_count: number;
        };
        /** @description Liste d'IP de l'organisation, avec ce qu'elle décide pour l'appelant. */
        IpAllowlistDto: {
            client_ip: string;
            items: components["schemas"]["IpEntryDto"][];
            /** Format: int64 */
            next_offset?: number | null;
            /**
             * @description Faux si l'organisation n'a aucune entrée : la console n'est alors pas restreinte (à afficher
             *     en clair, R11).
             */
            restricted: boolean;
        };
        /** @description Entrée de la liste d'IP de l'organisation. */
        IpEntryDto: {
            /** @description Faux si l'entrée a expiré. */
            active: boolean;
            /** @description CIDR normalisé, ex. `198.51.100.0/24` ou `203.0.113.7/32`. */
            cidr: string;
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /** Format: date-time */
            expires_at?: string | null;
            /** Format: uuid */
            id: string;
            label: string;
        };
        /**
         * @description Modification d'une entrée : seuls les champs présents changent. `clear_expiration` retire
         *     l'expiration.
         */
        IpEntryPatchDto: {
            /** @description Nouveau CIDR (même validation qu'à l'ajout) ; l'audit garde l'ancien. */
            cidr?: string | null;
            clear_expiration?: boolean;
            /** Format: date-time */
            expires_at?: string | null;
            label?: string | null;
        };
        /** @description Paramètre d'une exécution, tel que conservé : sans valeur s'il est secret. */
        JobParameterDto: {
            name: string;
            secret: boolean;
            value?: string | null;
        };
        /** @description Dernière sauvegarde enregistrée. */
        LastBackupDto: {
            /** Format: date-time */
            completed_at: string;
            name?: string | null;
            /**
             * Format: int64
             * @description Fichiers du dépôt de paquets sauvegardés.
             */
            packages?: number | null;
            /** @description Version du serveur au moment de la sauvegarde. */
            server_version?: string | null;
            /** Format: int64 */
            size_bytes?: number | null;
        };
        /** @description Dernière version publiée pour un système et une architecture. */
        LatestAgentReleaseDto: {
            arch: string;
            os_family: string;
            /** Format: date-time */
            published_at: string;
            version: string;
        };
        /** @description Comptes des machines du parc, toutes organisations confondues (machines retirées exclues). */
        MachineCountsDto: {
            /** Format: int64 */
            disabled: number;
            /** Format: int64 */
            enrolled_last_24h: number;
            /** Format: int64 */
            online: number;
            /**
             * Format: int64
             * @description Organisations qui ont au moins une machine.
             */
            organizations: number;
            /** Format: int64 */
            seen_last_24h: number;
            /** Format: int64 */
            total: number;
        };
        /** @description Machine du parc. */
        MachineDto: {
            /** @description Identité de l'agent : empreinte SHA-256 de sa clé publique, en hexadécimal. */
            agent_id: string;
            agent_version: string;
            arch?: null | components["schemas"]["ArchDto"];
            /**
             * @description Fonctions annoncées par l'agent à sa dernière connexion (`desktop` : bureau distant pris en
             *     charge). `null` : inconnues, l'agent ne s'est pas reconnecté depuis que le serveur les
             *     retient ; ne rien proposer qu'il n'annonce pas.
             */
            capabilities?: components["schemas"]["AgentCapabilityDto"][] | null;
            /**
             * Format: date-time
             * @description Présente si la machine est désactivée (l'agent est refusé à sa connexion).
             */
            disabled_at?: string | null;
            domain?: string | null;
            /** Format: date-time */
            enrolled_at: string;
            /** Format: uuid */
            group_id: string;
            help_request?: null | components["schemas"]["HelpRequestDto"];
            hostname: string;
            /** Format: uuid */
            id: string;
            /** Format: date-time */
            inventory_at?: string | null;
            /** @description Adresses IP des interfaces du poste (hors boucle locale), d'après le dernier inventaire. */
            ip_addresses: string[];
            /** Format: date-time */
            last_seen_at?: string | null;
            /** @description Utilisateurs connectés au poste, d'après le dernier inventaire. */
            logged_on_users: string[];
            os_build?: string | null;
            os_family?: null | components["schemas"]["OsFamilyDto"];
            os_name?: string | null;
            os_version?: string | null;
            status: components["schemas"]["MachineStatusDto"];
        };
        /** @description Page de machines, avec le nombre total de machines qui répondent au filtre. */
        MachinePageDto: {
            items: components["schemas"]["MachineDto"][];
            /** Format: int64 */
            next_offset?: number | null;
            /** Format: int64 */
            total: number;
        };
        /** @enum {string} */
        MachineStatusDto: "online" | "offline";
        MaintenanceWindowDto: {
            /** Format: date-time */
            created_at: string;
            created_by: string;
            days: components["schemas"]["WeekdayDto"][];
            /** Format: int32 */
            duration_minutes: number;
            /** Format: uuid */
            id: string;
            name: string;
            /**
             * Format: date-time
             * @description Prochaine ouverture (en cours ou à venir), si elle se calcule.
             */
            next_opening_at?: string | null;
            /** @description Heure locale d'ouverture, `HH:MM`. */
            start_time: string;
            /** @description Fuseau horaire IANA (`Europe/Paris`) dans lequel s'entendent les heures. */
            timezone: string;
        };
        MaintenanceWindowPageDto: {
            items: components["schemas"]["MaintenanceWindowDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Modification d'une fenêtre : seuls les champs présents changent. */
        MaintenanceWindowPatchDto: {
            days?: components["schemas"]["WeekdayDto"][] | null;
            /** Format: int32 */
            duration_minutes?: number | null;
            name?: string | null;
            start_time?: string | null;
            timezone?: string | null;
        };
        /** @description Contexte de la requête courante. */
        MeDto: {
            /** @description Capacités accordées par le rôle dans l'organisation active, fonctionnalités coupées déduites. */
            capabilities: components["schemas"]["CapabilityDto"][];
            /** @description IP du client telle que l'établit le serveur (proxys de confiance seulement). */
            client_ip: string;
            email: string;
            /**
             * @description Administrateur de l'instance (publication des versions d'agent) ; ne donne aucun droit
             *     dans l'organisation.
             */
            instance_admin: boolean;
            organization_id: string;
            role: components["schemas"]["RoleDto"];
            /**
             * @description Capacités du **rôle seul**, interrupteurs de l'organisation ignorés. Ne servent qu'à arrêter
             *     ou suivre ce qui tourne déjà (annuler une exécution ou un déploiement, arrêter une session
             *     d'agent IA) : couper une fonctionnalité n'empêche jamais d'arrêter (ADR 0026, #311).
             */
            role_capabilities: components["schemas"]["CapabilityDto"][];
            user_id: string;
        };
        /**
         * @description État d'un téléphone ou d'une tablette (agent Android, ADR 0020), tel que l'agent le lit. Chaque
         *     champ peut manquer : le système peut en refuser la lecture.
         */
        MobileDto: {
            /**
             * Format: int32
             * @description Charge de la batterie, de 0 à 100.
             */
            battery_percent?: number | null;
            /** @description Batterie en charge. */
            charging?: boolean | null;
            /** @description Nom de l'appareil donné par l'utilisateur. */
            device_name?: string | null;
            /** @description Réseau utilisé, ex. « wifi », « cellular ». */
            network?: string | null;
            /** @description Niveau du correctif de sécurité Android, ex. « 2026-11-01 ». */
            security_patch?: string | null;
        };
        /** @description Nouveau groupe d'une machine. */
        MoveMachineDto: {
            /** Format: uuid */
            group_id: string;
        };
        NetworkInterfaceDto: {
            addresses: string[];
            mac_address?: string | null;
            name: string;
        };
        /** @description Demande d'un lien de téléchargement sans compte de l'APK Android. */
        NewAgentDownloadLinkDto: {
            /**
             * Format: int32
             * @description Téléchargements permis par ce lien (de 1 à 100 ; 10 par défaut). Au-delà, le lien ne sert
             *     plus rien.
             */
            max_downloads?: number | null;
            /**
             * Format: int32
             * @description Durée de validité, en secondes (de 1 s à 7 jours ; 24 heures par défaut).
             */
            valid_for_secs?: number | null;
        };
        /** @description Nouvelle campagne : une version publiée, sur des machines ou un groupe. */
        NewCampaignDto: {
            /**
             * Format: int32
             * @description Machines mises à jour en même temps (1 à 1000, 10 par défaut).
             */
            batch_size?: number | null;
            /**
             * Format: int32
             * @description Échéance en heures après la création (1 à 2160, soit 90 jours ; 168, soit 7 jours, par
             *     défaut). À l'échéance, les machines non terminées (hors ligne, par exemple) sont closes et la
             *     campagne expire.
             */
            deadline_hours?: number | null;
            /**
             * Format: int32
             * @description Seuil d'échecs en % (0 à 100, 20 par défaut).
             */
            failure_threshold_percent?: number | null;
            /** Format: uuid */
            group_id?: string | null;
            machine_ids?: string[] | null;
            name: string;
            /**
             * Format: int32
             * @description Délai de retour arrière en secondes (30 à 3600, 300 par défaut).
             */
            rollback_after_secs?: number | null;
            /** @description Version cible (au moins un binaire publié). */
            version: string;
        };
        /**
         * @description Déploiement d'un paquet. Cible : `machine_ids` **ou** `group_id` (machines actives du groupe à
         *     la création).
         */
        NewDeploymentDto: {
            /**
             * Format: date-time
             * @description Échéance ; absente : début + 7 jours.
             */
            expires_at?: string | null;
            /** Format: uuid */
            group_id?: string | null;
            machine_ids?: string[] | null;
            /** Format: uuid */
            maintenance_window_id?: string | null;
            /**
             * Format: int32
             * @description Tentatives automatiques par machine (1 à 10, 1 par défaut).
             */
            max_attempts?: number | null;
            /**
             * Format: int32
             * @description Installations simultanées au plus (1 à 1000, 10 par défaut).
             */
            max_concurrency?: number | null;
            name: string;
            /** Format: uuid */
            package_version_id: string;
            /**
             * Format: date-time
             * @description Début programmé (RFC 3339) ; absent : tout de suite.
             */
            start_at?: string | null;
            /**
             * Format: int32
             * @description Délai d'installation ; absent : celui de la version.
             */
            timeout_secs?: number | null;
        };
        NewEnrollmentTokenDto: {
            /** Format: uuid */
            group_id: string;
            label: string;
            /**
             * Format: int32
             * @description Nombre d'enrôlements permis (1 à 10 000).
             */
            max_uses: number;
            /**
             * Format: int32
             * @description Durée de validité en secondes (au plus 30 jours).
             */
            valid_for_secs: number;
        };
        /**
         * @description Lancement d'un script sur une sélection de machines.
         *
         *     Le script est soit donné en clair (`script` + `shell`), soit pris dans la bibliothèque
         *     (`script_id` ; `shell`, s'il est donné, doit être celui du script).
         */
        NewExecutionDto: {
            /** @description Obligatoire : jamais de contexte implicite. */
            context: components["schemas"]["ExecContextDto"];
            machine_ids: string[];
            /**
             * Format: int64
             * @description Plafond de sortie conservée par machine (1 Mio au plus, par défaut).
             */
            max_output_bytes?: number | null;
            /**
             * @description Paramètres, passés au script en variables d'environnement. Pour un script de la
             *     bibliothèque : ses paramètres déclarés seulement (défaut pris pour un paramètre absent).
             */
            parameters?: components["schemas"]["ExecutionParameterDto"][];
            script?: string | null;
            /** Format: uuid */
            script_id?: string | null;
            shell?: null | components["schemas"]["ShellDto"];
            /**
             * Format: int32
             * @description Délai en secondes (1 à 86 400).
             */
            timeout_secs: number;
        };
        /**
         * @description Demande de transfert. Pour **reprendre** un transfert interrompu, renvoyer le même
         *     `transfer_id` avec `resume_from` (octets déjà reçus par la destination ; vers le poste, l'agent
         *     reprend au plus à ce qu'il a gardé et l'annonce dans `ready`).
         */
        NewFileTransferDto: {
            direction: components["schemas"]["TransferDirectionDto"];
            /** @description Envoi : remplacer un fichier existant. */
            overwrite?: boolean;
            /**
             * @description Chemin absolu sur le poste : fichier à créer ou remplacer (envoi), fichier à lire
             *     (récupération).
             */
            path: string;
            /** Format: int64 */
            resume_from?: number;
            /** @description Envoi : SHA-256 du fichier, en hexadécimal (64 caractères). */
            sha256?: string | null;
            /**
             * Format: int64
             * @description Envoi : taille du fichier, en octets.
             */
            size?: number | null;
            /**
             * Format: uuid
             * @description Reprise : identifiant du transfert interrompu.
             */
            transfer_id?: string | null;
        };
        NewGroupDto: {
            consent_mode: components["schemas"]["ConsentModeDto"];
            name: string;
        };
        NewIpEntryDto: {
            /** @description CIDR (`10.0.0.0/24`, `2001:db8::/32`) ou adresse seule ; bits d'hôte non nuls refusés. */
            cidr: string;
            /** Format: date-time */
            expires_at?: string | null;
            label: string;
        };
        NewMaintenanceWindowDto: {
            days: components["schemas"]["WeekdayDto"][];
            /**
             * Format: int32
             * @description Durée en minutes (1 à 1440) ; la fenêtre peut passer minuit.
             */
            duration_minutes: number;
            name: string;
            /** @description Heure locale d'ouverture, `HH:MM`. */
            start_time: string;
            /** @description Fuseau horaire IANA, obligatoire : « 22 h » n'a de sens que dans un fuseau. */
            timezone: string;
        };
        NewPackageDto: {
            description?: string;
            name: string;
        };
        /**
         * @description Nouvelle version. MSI, EXE, `.deb` et `.rpm` : le fichier se dépose ensuite
         *     (`PUT /package-versions/{id}/file`).
         *     winget : `winget_id` exact (ex. `7zip.7zip`), `winget_version` et `winget_source` facultatives.
         */
        NewPackageVersionDto: {
            /** @description Arguments de l'installeur (EXE silencieux : par exemple `/S`). */
            install_args?: string[];
            kind: components["schemas"]["PackageKindDto"];
            /** @description Vide : 0 et 3010. */
            success_exit_codes?: number[];
            /**
             * Format: int32
             * @description Délai d'installation en secondes (3600 par défaut).
             */
            timeout_secs?: number | null;
            version: string;
            winget_id?: string | null;
            /**
             * @description Source winget (`--source`), ex. `msstore` pour une application du Microsoft Store. Absente
             *     ou vide : `winget`, le dépôt communautaire (ADR 0005).
             */
            winget_source?: string | null;
            winget_version?: string | null;
        };
        NewScriptDto: {
            body: string;
            description?: string;
            name: string;
            parameters?: components["schemas"]["ScriptParameterDto"][];
            shell: components["schemas"]["ShellDto"];
        };
        /** @description Ouverture d'un terminal interactif (lot 2, mode B de l'annexe C.6). */
        NewTerminalSessionDto: {
            /**
             * Format: int32
             * @description Colonnes du terminal (1 à 1000).
             */
            cols: number;
            /** @description Obligatoire : jamais de contexte implicite. */
            context: components["schemas"]["ExecContextDto"];
            /**
             * Format: int32
             * @description Lignes du terminal (1 à 1000).
             */
            rows: number;
            /** @description Interpréteur : `powershell` ou `cmd` sous Windows, `sh` ou `bash` sous Linux. */
            shell: components["schemas"]["ShellDto"];
        };
        /**
         * @description Installation de correctifs Windows (lot 5 critère 4). `update_ids` vide : tous les correctifs
         *     en attente relevés sur chaque machine au moment de l'envoi.
         */
        NewUpdatesDeploymentDto: {
            /** Format: date-time */
            expires_at?: string | null;
            /** Format: uuid */
            group_id?: string | null;
            machine_ids?: string[] | null;
            /** Format: uuid */
            maintenance_window_id?: string | null;
            /** Format: int32 */
            max_attempts?: number | null;
            /** Format: int32 */
            max_concurrency?: number | null;
            name: string;
            /** Format: date-time */
            start_at?: string | null;
            /** Format: int32 */
            timeout_secs?: number | null;
            update_ids?: string[];
        };
        /**
         * @description Interrupteurs de l'organisation, tous activés par défaut. Une fonctionnalité coupée est retirée
         *     à tous les rôles, owner compris. Réponse de `GET /features` et de `PUT /features`, corps de
         *     `PUT /features` (tous les champs exigés).
         */
        OrgFeaturesDto: {
            /** @description Journaux d'événements, *Security* compris (`read_event_logs`, `read_security_log`). */
            event_logs: boolean;
            /** @description Transfert de fichiers (`transfer_files`). */
            files: boolean;
            /** @description Paquets et correctifs (`manage_packages`, `install_patches`). */
            packages: boolean;
            /** @description Prise en main du bureau, dépannage visuel des agents IA compris (`remote_control`). */
            remote_control: boolean;
            /** @description Commandes ponctuelles et bibliothèque de scripts (`run_commands`, `manage_scripts`). */
            scripts: boolean;
            /** @description Terminal interactif (`open_terminal`). */
            terminal: boolean;
        };
        /** @description Machines d'une famille de système (`null` : pas encore annoncée par l'agent). */
        OsCountDto: {
            /** Format: int64 */
            online: number;
            os_family?: string | null;
            /** Format: int64 */
            total: number;
        };
        /** @enum {string} */
        OsFamilyDto: "windows" | "linux" | "macos" | "android";
        OsInfoDto: {
            arch: components["schemas"]["ArchDto"];
            build: string;
            family: components["schemas"]["OsFamilyDto"];
            name: string;
            version: string;
        };
        /** @enum {string} */
        OutcomeDto: "success" | "failure" | "denied";
        /** @enum {string} */
        OutputStreamDto: "stdout" | "stderr";
        /** @description Paquet et ses versions (200 plus récentes). */
        PackageDetailDto: {
            package: components["schemas"]["PackageDto"];
            versions: components["schemas"]["PackageVersionDto"][];
        };
        PackageDto: {
            /** Format: date-time */
            created_at: string;
            created_by: string;
            description: string;
            /** Format: uuid */
            id: string;
            name: string;
            /**
             * Format: date-time
             * @description Présente si le paquet est retiré du dépôt (l'historique des déploiements le cite encore).
             */
            retired_at?: string | null;
        };
        /**
         * Format: binary
         * @description Contenu brut du fichier (`application/octet-stream`), envoyé en flux.
         */
        PackageFileBody: string;
        /**
         * @description Type d'installation (ADR 0005 : winget, pas de Chocolatey). MSI, EXE et winget vont aux machines
         *     Windows, `.deb` et `.rpm` aux machines Linux.
         * @enum {string}
         */
        PackageKindDto: "msi" | "exe" | "winget" | "deb" | "rpm";
        PackagePageDto: {
            items: components["schemas"]["PackageDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Modification d'un paquet : seuls les champs présents changent. */
        PackagePatchDto: {
            description?: string | null;
            name?: string | null;
        };
        PackageVersionDto: {
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /** @description Nom d'origine du fichier déposé (MSI, EXE). */
            file_name?: string | null;
            /** Format: uuid */
            id: string;
            install_args: string[];
            kind: components["schemas"]["PackageKindDto"];
            /** Format: uuid */
            package_id: string;
            /** @description Installable : non retirée, et fichier déposé si son type en demande un. */
            ready: boolean;
            /** Format: date-time */
            retired_at?: string | null;
            /** @description SHA-256 du fichier, calculé par le serveur (hexadécimal). */
            sha256?: string | null;
            /** Format: int64 */
            size_bytes?: number | null;
            /** @description Codes de retour tenus pour un succès (3010 : succès, redémarrage requis). */
            success_exit_codes: number[];
            /** Format: int32 */
            timeout_secs: number;
            /** Format: date-time */
            uploaded_at?: string | null;
            version: string;
            winget_id?: string | null;
            /** @description Source winget précisée (ex. `msstore`) ; absente : l'agent passe `--source winget`. */
            winget_source?: string | null;
            winget_version?: string | null;
        };
        /**
         * @description Correction d'une version : tous les champs sont remplacés (un champ absent est vidé). Le type ne
         *     change pas, ni le fichier déposé. Refusée (`409`) tant qu'un déploiement actif l'utilise.
         */
        PackageVersionUpdateDto: {
            /** @description Arguments de l'installeur (EXE silencieux : par exemple `/S`). */
            install_args?: string[];
            /** @description Vide : 0 et 3010. */
            success_exit_codes?: number[];
            /**
             * Format: int32
             * @description Délai d'installation en secondes (3600 par défaut).
             */
            timeout_secs?: number | null;
            version: string;
            winget_id?: string | null;
            winget_source?: string | null;
            winget_version?: string | null;
        };
        /** @description Correctifs en attente d'une machine, au dernier relevé. */
        PendingUpdatesDto: {
            /**
             * Format: date-time
             * @description Date du relevé ; absente si la machine n'a jamais été interrogée.
             */
            collected_at?: string | null;
            /**
             * Format: date-time
             * @description Date du dernier échec depuis ce relevé (quotidien ou manuel) ; absente s'il n'y en a pas eu.
             */
            last_failure_at?: string | null;
            /** @description Motif de cet échec : `timeout` (pas de réponse), `agent`, ou un code Windows (`0x8024402C`). */
            last_failure_code?: string | null;
            /** Format: uuid */
            machine_id: string;
            updates: components["schemas"]["WindowsUpdateDto"][];
        };
        /** @description APK proposé par la page : la plus haute version Android publiée et active de l'instance. */
        PublicApkDto: {
            file_name: string;
            /** @description SHA-256 du fichier, en hexadécimal. */
            sha256: string;
            /** Format: int64 */
            size_bytes: number;
            version: string;
        };
        /** @description Téléchargement accordé : l'APK et un lien à durée limitée qui le sert sans compte. */
        PublicDownloadDto: {
            apk: components["schemas"]["PublicApkDto"];
            /** Format: date-time */
            expires_at: string;
            /** @description Chemin absolu du téléchargement (`/api/v1/agent-downloads/rmm_apk_…`). */
            path: string;
        };
        /**
         * @description Page vue par un visiteur sans compte. Protégée par un mot de passe, elle ne dit rien de l'APK
         *     avant qu'il soit donné.
         */
        PublicDownloadPageDto: {
            apk?: null | components["schemas"]["PublicApkDto"];
            password_required: boolean;
        };
        /** @description Demande de téléchargement depuis la page : le mot de passe si elle est protégée. */
        PublicDownloadRequestDto: {
            password?: string | null;
        };
        /** @description Refus d'une demande, avec un motif facultatif (500 caractères au plus) rendu à l'agent. */
        RefuseAiActionDto: {
            note?: string | null;
        };
        /**
         * @description Type de fichier d'une version publiée (ADR 0015).
         * @enum {string}
         */
        ReleaseKindDto: "binary" | "deb" | "rpm";
        /** @enum {string} */
        ResultStatusDto: "queued" | "pending" | "running" | "completed" | "timed_out" | "cancelled" | "failed" | "offline";
        /** @description Résultat d'une relance. */
        RetriedDeploymentDto: {
            deployment: components["schemas"]["DeploymentDto"];
            /**
             * Format: int32
             * @description Machines relancées (en échec ou hors ligne) ; celles qui ont réussi ne sont pas touchées.
             */
            retried: number;
        };
        /**
         * @description Rôle dans l'organisation active.
         * @enum {string}
         */
        RoleDto: "owner" | "admin" | "technician" | "viewer";
        /** @description Tâche planifiée : un script de la bibliothèque lancé à intervalle régulier. */
        ScheduledTaskDto: {
            /**
             * Format: int32
             * @description Une machine hors ligne au passage est servie si elle revient dans ce délai (0 à 10 080).
             */
            catchup_minutes: number;
            context: components["schemas"]["ExecContextDto"];
            /** Format: date-time */
            created_at: string;
            created_by: string;
            /** @description Récurrence cron à cinq champs (`minute heure jour-du-mois mois jour-de-la-semaine`). */
            cron: string;
            enabled: boolean;
            /**
             * Format: uuid
             * @description Groupe visé (ses machines **au moment de chaque passage**) ; absent si `machine_ids`.
             */
            group_id?: string | null;
            /** Format: uuid */
            id: string;
            /** Format: date-time */
            last_run_at?: string | null;
            /** @description Sélection de machines ; vide si `group_id`. */
            machine_ids: string[];
            /**
             * Format: uuid
             * @description Fenêtre de maintenance hors de laquelle rien n'est envoyé.
             */
            maintenance_window_id?: string | null;
            name: string;
            /**
             * Format: date-time
             * @description Prochain passage ; absent quand la tâche est suspendue.
             */
            next_run_at?: string | null;
            /** Format: uuid */
            script_id: string;
            /** @description Nom actuel du script de la bibliothèque. */
            script_name: string;
            /**
             * Format: int32
             * @description Délai d'exécution sur chaque machine, compté depuis l'envoi.
             */
            timeout_secs: number;
            /** @description Fuseau horaire IANA (`Europe/Paris`) dans lequel s'entend la récurrence. */
            timezone: string;
            /** Format: date-time */
            updated_at: string;
        };
        /** @description Tâche planifiée à créer, ou à remplacer (`PUT`) : tous les champs. */
        ScheduledTaskInputDto: {
            /** Format: int32 */
            catchup_minutes: number;
            /** @description Obligatoire : jamais de contexte implicite. */
            context: components["schemas"]["ExecContextDto"];
            /** @description Récurrence cron à cinq champs, au plus un passage toutes les 5 minutes. */
            cron: string;
            /** @description Vrai par défaut ; faux : la tâche est suspendue (aucun passage). */
            enabled?: boolean;
            /**
             * Format: uuid
             * @description Un groupe, **ou** `machine_ids` (exclusifs).
             */
            group_id?: string | null;
            machine_ids?: string[];
            /** Format: uuid */
            maintenance_window_id?: string | null;
            name: string;
            /** Format: uuid */
            script_id: string;
            /**
             * Format: int32
             * @description Délai en secondes (1 à 86 400).
             */
            timeout_secs: number;
            timezone: string;
        };
        /** @description Page de tâches planifiées. */
        ScheduledTaskPageDto: {
            items: components["schemas"]["ScheduledTaskDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        ScriptDto: {
            body: string;
            /** Format: date-time */
            created_at: string;
            created_by: string;
            description: string;
            /** Format: uuid */
            id: string;
            name: string;
            parameters: components["schemas"]["ScriptParameterDto"][];
            shell: components["schemas"]["ShellDto"];
            /** Format: date-time */
            updated_at: string;
        };
        ScriptPageDto: {
            items: components["schemas"]["ScriptDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /**
         * @description Paramètre déclaré par un script de la bibliothèque : variable d'environnement que le script lit
         *     (`$NOM` en sh/bash, `$env:NOM` en PowerShell, `%NOM%` en cmd).
         */
        ScriptParameterDto: {
            /**
             * @description Valeur prise quand le lancement n'en donne pas ; sans elle, le paramètre est obligatoire.
             *     Jamais pour un paramètre secret.
             */
            default?: string | null;
            description?: string;
            /** @description `[A-Za-z_][A-Za-z0-9_]*`, 64 caractères au plus, hors noms réservés (`PATH`, `LD_*`…). */
            name: string;
            /** @description Valeur saisie à chaque lancement, masquée, jamais conservée ni journalisée. */
            secret?: boolean;
        };
        /** @description Modification d'un script : seuls les champs présents changent. */
        ScriptPatchDto: {
            body?: string | null;
            description?: string | null;
            name?: string | null;
            /** @description Remplace toute la liste des paramètres déclarés. */
            parameters?: components["schemas"]["ScriptParameterDto"][] | null;
            shell?: null | components["schemas"]["ShellDto"];
        };
        /** @description Processus `rmm-server`. */
        ServerInfoDto: {
            /** @description Écouteur des métriques Prometheus activé (`RMM_METRICS_LISTEN`). */
            metrics_enabled: boolean;
            /** Format: date-time */
            started_at?: string | null;
            /**
             * Format: int64
             * @description Secondes écoulées depuis le démarrage.
             */
            uptime_seconds?: number | null;
            version: string;
        };
        /** @description Sessions interactives ouvertes sur le relais. */
        SessionsDto: {
            /** Format: int64 */
            desktop: number;
            /** Format: int64 */
            files: number;
            /** Format: int64 */
            terminal: number;
            /**
             * Format: int64
             * @description Spectateurs joints, tous types confondus.
             */
            viewers: number;
        };
        /** @enum {string} */
        ShellDto: "powershell" | "cmd" | "sh" | "bash";
        /** @description Logiciel installé sur une machine. */
        SoftwareDto: {
            install_date?: string | null;
            name: string;
            publisher?: string | null;
            version?: string | null;
        };
        /** @description Machine qui a le logiciel cherché. */
        SoftwareMatchDto: {
            hostname: string;
            /** Format: uuid */
            machine_id: string;
            name: string;
            version?: string | null;
        };
        SoftwareMatchPageDto: {
            items: components["schemas"]["SoftwareMatchDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        SoftwarePageDto: {
            items: components["schemas"]["SoftwareDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /** @description Dépôt des binaires (paquets et versions d'agent). */
        StorageDto: {
            /** Format: int64 */
            agent_release_bytes: number;
            /** Format: int64 */
            agent_release_files: number;
            /** @description Dépôt branché sur ce serveur. */
            configured: boolean;
            /** Format: int64 */
            max_file_bytes?: number | null;
            /**
             * Format: int64
             * @description Quota par organisation.
             */
            org_quota_bytes?: number | null;
            /**
             * Format: int64
             * @description Taille déclarée des versions de paquets actives.
             */
            package_bytes: number;
            /** Format: int64 */
            package_files: number;
        };
        /** @description Machines par état. */
        TargetCountsDto: {
            /** Format: int32 */
            cancelled: number;
            /** Format: int32 */
            failed: number;
            /** Format: int32 */
            not_applicable: number;
            /** Format: int32 */
            offline: number;
            /** Format: int32 */
            pending: number;
            /** Format: int32 */
            running: number;
            /** Format: int32 */
            succeeded: number;
            /** Format: int32 */
            succeeded_reboot_required: number;
            /** Format: int32 */
            total: number;
        };
        /**
         * @description État d'installation sur une machine.
         * @enum {string}
         */
        TargetStatusDto: "pending" | "running" | "succeeded" | "succeeded_reboot_required" | "failed" | "offline" | "cancelled" | "not_applicable";
        /** @description Métadonnées d'un enregistrement de session terminal (son identifiant est celui de la session). */
        TerminalRecordingDto: {
            /**
             * Format: int64
             * @description Octets d'entrée enregistrés (ce qui a été tapé).
             */
            bytes_in: number;
            /**
             * Format: int64
             * @description Octets de sortie enregistrés (ce qui s'est affiché).
             */
            bytes_out: number;
            /**
             * Format: date-time
             * @description Absente tant que la session est ouverte (ou si sa fin n'a pas pu être écrite).
             */
            closed_at?: string | null;
            /**
             * Format: int32
             * @description Taille du terminal à l'ouverture.
             */
            cols: number;
            context: components["schemas"]["ExecContextDto"];
            /** Format: uuid */
            id: string;
            /** Format: uuid */
            machine_id: string;
            /** @description Nom de la machine, si elle est encore connue de l'organisation. */
            machine_name?: string | null;
            /** Format: date-time */
            opened_at: string;
            /** @description Utilisateur qui a ouvert la session. */
            opened_by: string;
            /** Format: int32 */
            rows: number;
            shell: components["schemas"]["ShellDto"];
            /** @description Une partie du contenu manque : plafond de sortie atteint, file ou base saturée. */
            truncated: boolean;
        };
        /** @description Page d'enregistrements : `next_offset` est présent s'il reste des éléments. */
        TerminalRecordingPageDto: {
            items: components["schemas"]["TerminalRecordingDto"][];
            /**
             * Format: int64
             * @description Décalage de la page suivante, absent sur la dernière page.
             */
            next_offset?: number | null;
        };
        /**
         * @description Réglage « Enregistrer le contenu des sessions terminal » de l'organisation, activé par défaut.
         *     Réponse de `GET /terminal-recording` et de `PUT /terminal-recording`.
         */
        TerminalRecordingSettingsDto: {
            enabled: boolean;
        };
        /** @description Session de terminal ouverte : l'ordre d'ouverture est parti vers l'agent. */
        TerminalSessionDto: {
            context: components["schemas"]["ExecContextDto"];
            /** Format: uuid */
            machine_id: string;
            /** @description Le contenu de la session est enregistré (réglage de l'organisation, ADR 0024). */
            recorded: boolean;
            /** Format: uuid */
            session_id: string;
            shell: components["schemas"]["ShellDto"];
            viewer: components["schemas"]["ViewerAccessDto"];
        };
        /** @enum {string} */
        TokenStateDto: "active" | "expired" | "exhausted" | "revoked";
        /** @enum {string} */
        TransferDirectionDto: "to_agent" | "from_agent";
        /** @enum {string} */
        UpdateTargetStatusDto: "pending" | "sent" | "downloading" | "verified" | "awaiting_user" | "succeeded" | "rejected" | "rolled_back" | "unsupported" | "failed" | "skipped" | "cancelled";
        /**
         * @description Accès d'un spectateur à une session : de quoi ouvrir la jambe spectateur du relais.
         *
         *     Le navigateur ouvre un WebSocket sur `path` (même origine que l'API), en offrant les
         *     sous-protocoles `subprotocol` et `rmm.bearer.<jeton Better Auth>` ; il envoie d'abord, en texte,
         *     `{"relay_protocol_version", "session_id", "role": "viewer", "token"}`, puis échange des trames
         *     binaires du relais (`crates/server-relay/README.md`).
         */
        ViewerAccessDto: {
            /**
             * Format: int64
             * @description Délai, en secondes, pour présenter le jeton.
             */
            expires_in_secs: number;
            /** @description Chemin du WebSocket de la jambe spectateur, sous l'origine de l'API. */
            path: string;
            /**
             * @description Terminal : le contenu de la session est enregistré (ADR 0024) ; la console l'annonce par un
             *     bandeau. Absent pour les autres natures de session.
             */
            recorded?: boolean | null;
            /** Format: int32 */
            relay_protocol_version: number;
            /** Format: uuid */
            session_id: string;
            /** @description Sous-protocole WebSocket à offrir (`rmm.relay.v1`). */
            subprotocol: string;
            /** @description Jeton à usage unique de la jambe spectateur, lié à cette session. */
            token: string;
        };
        /**
         * @description Pourquoi un passage planifié en attente (`queued`) n'est pas encore parti (recette du
         *     9/12, #125) : la console le dit au technicien au lieu de supposer la machine hors ligne.
         * @enum {string}
         */
        WaitingReasonDto: "offline" | "disabled" | "maintenance_window" | "dispatching";
        /**
         * @description Jour de la semaine.
         * @enum {string}
         */
        WeekdayDto: "monday" | "tuesday" | "wednesday" | "thursday" | "friday" | "saturday" | "sunday";
        WindowsUpdateDto: {
            classification?: string | null;
            is_downloaded: boolean;
            kb_article_ids: string[];
            reboot_required: boolean;
            /** Format: int32 */
            revision: number;
            severity?: string | null;
            /** Format: int64 */
            size_bytes?: number | null;
            title: string;
            update_id: string;
        };
    };
    responses: never;
    parameters: never;
    requestBodies: never;
    headers: never;
    pathItems: never;
}
export type $defs = Record<string, never>;
export interface operations {
    revoke_download_link: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    download_by_link: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Secret du lien (`rmm_apk_…`) */
                token: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/vnd.android.package-archive": components["schemas"]["AgentReleaseFileBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_agent_releases: {
        parameters: {
            query?: {
                /** @description Inclure les versions retirées. */
                include_retired?: boolean;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AgentReleaseListDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    publish_agent_release: {
        parameters: {
            query: {
                version: string;
                os_family: components["schemas"]["OsFamilyDto"];
                arch: components["schemas"]["ArchDto"];
                /** @description Type de fichier : `binary` par défaut ; `deb` et `rpm` pour Linux seulement. */
                kind?: components["schemas"]["ReleaseKindDto"];
                /** @description Nom d'origine du fichier (`rmm-agent.exe`, `rmm-agent`, `rmm-agent_<version>-1_amd64.deb`). */
                file_name: string;
                /** @description Notes de version (2000 caractères au plus). */
                notes?: string;
                /** @description Signature de la mise à jour (`v1:…`, ADR 0044) : binaires Windows, Linux et macOS seulement. */
                signature?: string;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["AgentReleaseFileBody"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AgentReleaseDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    retire_agent_release: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_download_link: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewAgentDownloadLinkDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AgentDownloadLinkDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    download_agent_release: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/octet-stream": components["schemas"]["AgentReleaseFileBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_campaigns: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CampaignPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_campaign: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewCampaignDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CampaignDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_campaign: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CampaignDetailDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    cancel_campaign: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CampaignDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_ai_access: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiAccessDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    set_ai_access: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["AiAccessUpdateDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiAccessDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_ai_actions: {
        parameters: {
            query?: {
                /** @description État effectif (une demande en attente échue se lit `expired`). */
                status?: components["schemas"]["AiActionStatusDto"];
                /** @description `true` : seulement les demandes de l'appelant. */
                mine?: boolean;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiActionPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_ai_action: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiActionDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    approve_ai_action: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiActionDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    refuse_ai_action: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["RefuseAiActionDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiActionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    stop_ai_action: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AiActionDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description pas une session ouverte (`session_not_open`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_audit: {
        parameters: {
            query?: {
                /** @description Action exacte (`machine.disable`) ou famille terminée par un point (`machine.`). */
                action?: string;
                actor_id?: string;
                target_kind?: string;
                target_id?: string;
                outcome?: components["schemas"]["OutcomeDto"];
                /** @description Début (RFC 3339, inclus). */
                since?: string;
                /** @description Fin (RFC 3339, exclue). */
                until?: string;
                /**
                 * @description Canal : `mcp` pour les seules entrées des agents IA (`details.via`). Sans effet sur le
                 *     journal de l'instance.
                 */
                via?: string;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuditPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_billing_usage: {
        parameters: {
            query?: {
                /** @description Jours d'historique, aujourd'hui compris (1 à 400, 31 par défaut). */
                days?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["BillingUsageDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_deployments: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_deployment: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewDeploymentDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_deployment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    cancel_deployment: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_deployment_events: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentEventPageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    retry_deployment: {
        parameters: {
            query?: {
                expires_at?: string;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["RetriedDeploymentDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_deployment_targets: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentTargetPageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    desktop_viewer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Session */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description WebSocket ouvert : trames binaires du relais */
            101: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description pas une ouverture de WebSocket (`websocket_required`) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    add_desktop_viewer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Session */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViewerAccessDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_download_page: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DownloadPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    set_download_page: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["DownloadPageUpdateDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DownloadPageDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    regenerate_download_page: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DownloadPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_public_download_page: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Identifiant de la page */
                slug: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PublicDownloadPageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_public_download: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Identifiant de la page */
                slug: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PublicDownloadRequestDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PublicDownloadDto"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            429: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_tokens: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EnrollmentTokenPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_token: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewEnrollmentTokenDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CreatedEnrollmentTokenDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_token: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EnrollmentTokenDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    revoke_token: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EnrollmentTokenDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_install_info: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InstallInfoDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_executions: {
        parameters: {
            query?: {
                /** @description Seulement les exécutions qui visent cette machine. */
                machine_id?: string;
                /** @description Seulement les passages de cette tâche planifiée. */
                scheduled_task_id?: string;
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_execution: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewExecutionDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CreatedExecutionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_execution: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    cancel_execution: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            202: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["CancelledExecutionDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    execution_events: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "text/event-stream": components["schemas"]["ExecutionEventDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_execution_results: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ExecutionResultPageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_features: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgFeaturesDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    set_features: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["OrgFeaturesDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["OrgFeaturesDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    file_transfer_viewer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Session du transfert */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description WebSocket ouvert : trames binaires du relais */
            101: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description pas une ouverture de WebSocket (`websocket_required`) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_groups: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GroupPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_group: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewGroupDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GroupDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_group: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GroupDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_group: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_group: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["GroupPatchDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["GroupDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_instance_audit: {
        parameters: {
            query?: {
                /** @description Action exacte (`machine.disable`) ou famille terminée par un point (`machine.`). */
                action?: string;
                actor_id?: string;
                target_kind?: string;
                target_id?: string;
                outcome?: components["schemas"]["OutcomeDto"];
                /** @description Début (RFC 3339, inclus). */
                since?: string;
                /** @description Fin (RFC 3339, exclue). */
                until?: string;
                /**
                 * @description Canal : `mcp` pour les seules entrées des agents IA (`details.via`). Sans effet sur le
                 *     journal de l'instance.
                 */
                via?: string;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["AuditPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_instance_status: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InstanceStatusDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_ip_entries: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IpAllowlistDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_ip_entry: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewIpEntryDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IpEntryDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_ip_entry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IpEntryDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_ip_entry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_ip_entry: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["IpEntryPatchDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["IpEntryDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_machines: {
        parameters: {
            query?: {
                /** @description Fragment du nom d'hôte, sans distinction de casse. */
                q?: string;
                status?: components["schemas"]["MachineStatusDto"];
                os?: components["schemas"]["OsFamilyDto"];
                group_id?: string;
                /** @description Version exacte de l'agent. */
                agent_version?: string;
                /** @description Inclure les machines désactivées (exclues par défaut). */
                include_disabled?: boolean;
                /** @description Seulement les machines avec une demande d'aide ouverte. */
                help_requested?: boolean;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MachinePageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_machine: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MachineDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_machine: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    open_desktop_session: {
        parameters: {
            query?: {
                /**
                 * @description `true` : **voir seulement** (ADR 0020). L'agent n'applique aucune entrée et l'annonce à
                 *     l'utilisateur ; le relais n'en transmet aucune. Défaut : prise en main.
                 */
                view_only?: boolean;
            };
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DesktopSessionDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description relais saturé (`relay_busy`) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    disable_machine: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MachineDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    enable_machine: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MachineDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    read_event_log: {
        parameters: {
            query: {
                log: components["schemas"]["EventLogNameDto"];
                /** @description Nom du canal quand `log=channel`, ex. `Microsoft-Windows-PowerShell/Operational`. */
                channel?: string;
                /** @description Niveaux, ex. `critical,error`. */
                levels?: string;
                /** @description Sources (fournisseurs), ex. `Service Control Manager,Disk`. */
                providers?: string;
                /** @description Identifiants d'événement, ex. `7036,41`. */
                event_ids?: string;
                /** @description Début de la plage (RFC 3339). */
                since?: string;
                /** @description Fin de la plage (RFC 3339). */
                until?: string;
                /** @description Taille de page demandée ; l'agent la borne à son maximum. */
                page_size?: number;
                /** @description Curseur rendu par la page précédente (`next_cursor`). */
                cursor?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["EventLogPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    export_event_log: {
        parameters: {
            query: {
                format: components["schemas"]["ExportFormatDto"];
                log: components["schemas"]["EventLogNameDto"];
                channel?: string;
                levels?: string;
                providers?: string;
                event_ids?: string;
                since?: string;
                until?: string;
                /** @description Nombre maximal d'événements exportés (borné par la configuration du serveur). */
                max_records?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description Fichier CSV ou JSON (tableau d'événements) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "text/csv": string;
                    "application/json": components["schemas"]["EventRecordDto"][];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            422: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    open_file_transfer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewFileTransferDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FileTransferSessionDto"];
                };
            };
            /** @description chemin, taille ou empreinte invalides */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description fichier au-delà du plafond (`too_large`) */
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description relais saturé (`relay_busy`) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_files: {
        parameters: {
            query?: {
                /** @description Chemin absolu du répertoire ; absent : les racines (lecteurs sous Windows, `/` ailleurs). */
                path?: string;
            };
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description liste, ou refus de l'agent (`failed`) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FilesResultDto"];
                };
            };
            /** @description chemin refusé (`invalid_path`) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description pas de réponse de l'agent (`agent_timeout`) */
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_file: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["FilePathDto"];
            };
        };
        responses: {
            /** @description supprimé, ou refus de l'agent (`failed`) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FilesResultDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_directory: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["FilePathDto"];
            };
        };
        responses: {
            /** @description créé, ou refus de l'agent (`failed`) */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["FilesResultDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    move_machine: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MoveMachineDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MachineDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    close_help_request: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_inventory: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["InventoryDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_machine_software: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SoftwarePageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    open_terminal_session: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Machine */
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewTerminalSessionDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TerminalSessionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description machine hors ligne (`machine_offline`) */
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            /** @description relais saturé (`relay_busy`) */
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_windows_updates: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PendingUpdatesDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    refresh_windows_updates: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PendingUpdatesDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            502: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            504: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_maintenance_windows: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MaintenanceWindowPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_maintenance_window: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewMaintenanceWindowDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MaintenanceWindowDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_maintenance_window: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MaintenanceWindowDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_maintenance_window: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_maintenance_window: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["MaintenanceWindowPatchDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MaintenanceWindowDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_me: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["MeDto"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_package_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageVersionDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_package_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PackageVersionUpdateDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageVersionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    retire_package_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    upload_package_file: {
        parameters: {
            query: {
                /** @description Nom d'origine du fichier (sans chemin), ex. `setup.msi`. */
                file_name: string;
            };
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/octet-stream": components["schemas"]["PackageFileBody"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageVersionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            413: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            503: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_packages: {
        parameters: {
            query?: {
                /** @description Inclure les paquets retirés (exclus par défaut). */
                include_retired?: boolean;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackagePageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_package: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewPackageDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_package: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageDetailDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    retire_package: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_package: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["PackagePatchDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_package_version: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewPackageVersionDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["PackageVersionDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_scheduled_tasks: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScheduledTaskPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_scheduled_task: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ScheduledTaskInputDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScheduledTaskDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_scheduled_task: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScheduledTaskDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_scheduled_task: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ScheduledTaskInputDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScheduledTaskDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_scheduled_task: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_scripts: {
        parameters: {
            query?: {
                /** @description 1 à 200, 50 par défaut. */
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScriptPageDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_script: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewScriptDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScriptDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            409: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_script: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScriptDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    delete_script: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            204: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    update_script: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                id: string;
            };
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["ScriptPatchDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ScriptDto"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    search_software: {
        parameters: {
            query: {
                /** @description Nom du logiciel, sans distinction de casse : exact, ou fragment si `partial=true`. */
                name: string;
                /** @description `true` : le nom du logiciel **contient** `name` (recherche partielle). Défaut : nom exact. */
                partial?: boolean;
                /** @description Version exacte (facultative). */
                version?: string;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["SoftwareMatchPageDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_terminal_recording_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TerminalRecordingSettingsDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    set_terminal_recording_settings: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["TerminalRecordingSettingsDto"];
            };
        };
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TerminalRecordingSettingsDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    list_terminal_recordings: {
        parameters: {
            query?: {
                machine_id?: string;
                /** @description Utilisateur qui a ouvert la session. */
                user_id?: string;
                /** @description Ouverte à partir de (RFC 3339, inclus). */
                since?: string;
                /** @description Ouverte avant (RFC 3339, exclu). */
                until?: string;
                limit?: number;
                offset?: number;
            };
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TerminalRecordingPageDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    get_terminal_recording: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Enregistrement (identifiant de la session) */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["TerminalRecordingDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    terminal_recording_events: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Enregistrement (identifiant de la session) */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description En-tête puis événements, une ligne JSON chacun */
            200: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/x-ndjson": string;
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    terminal_viewer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Session */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            /** @description WebSocket ouvert : trames binaires du relais */
            101: {
                headers: {
                    [name: string]: unknown;
                };
                content?: never;
            };
            /** @description pas une ouverture de WebSocket (`websocket_required`) */
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            401: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    add_terminal_viewer: {
        parameters: {
            query?: never;
            header?: never;
            path: {
                /** @description Session */
                id: string;
            };
            cookie?: never;
        };
        requestBody?: never;
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ViewerAccessDto"];
                };
            };
            403: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
    create_updates_deployment: {
        parameters: {
            query?: never;
            header?: never;
            path?: never;
            cookie?: never;
        };
        requestBody: {
            content: {
                "application/json": components["schemas"]["NewUpdatesDeploymentDto"];
            };
        };
        responses: {
            201: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["DeploymentDto"];
                };
            };
            400: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
            404: {
                headers: {
                    [name: string]: unknown;
                };
                content: {
                    "application/json": components["schemas"]["ErrorBody"];
                };
            };
        };
    };
}
