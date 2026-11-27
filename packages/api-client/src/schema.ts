// Généré depuis openapi.json (contrat produit par crates/server-api). Ne pas modifier à la main.
// Régénérer : pnpm --filter @rmm/api-client generate

export interface paths {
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
        /** Modifie le libellé ou l'expiration d'une entrée (audité). */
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
        /** Retire la machine du parc (audité). */
        delete: operations["delete_machine"];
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
        /** Machines de l'organisation qui ont le logiciel `name` (en version `version` si donnée). */
        get: operations["search_software"];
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
}
export type webhooks = Record<string, never>;
export interface components {
    schemas: {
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
        /** @description Machines à qui l'annulation a été envoyée. */
        CancelledExecutionDto: {
            notified: string[];
        };
        /**
         * @description Capacité (CDC §4.3 mécanisme 4). La console s'en sert pour masquer les actions refusées ; le
         *     serveur décide seul.
         * @enum {string}
         */
        CapabilityDto: "view_machines" | "manage_machines" | "run_commands" | "open_terminal" | "read_event_logs" | "read_security_log" | "remote_control" | "manage_packages" | "install_patches" | "transfer_files" | "manage_scripts" | "manage_enrollment" | "manage_ip_allowlist" | "view_audit" | "manage_members" | "manage_billing";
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
        };
        DiskDto: {
            file_system?: string | null;
            /** Format: int64 */
            free_bytes: number;
            mount_point: string;
            /** Format: int64 */
            total_bytes: number;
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
            task?: string | null;
            /** Format: date-time */
            time_created: string;
            user_sid?: string | null;
        };
        /**
         * @description Contexte d'exécution, toujours explicite (lot 2 critère 4).
         * @enum {string}
         */
        ExecContextDto: "system" | "logged_on_user";
        ExecutionDto: {
            author: string;
            context: components["schemas"]["ExecContextDto"];
            /** Format: date-time */
            created_at: string;
            /** Format: uuid */
            id: string;
            /** Format: int64 */
            max_output_bytes: number;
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
        /** @description Résultat d'une exécution sur une machine. */
        ExecutionResultDto: {
            /** Format: int64 */
            duration_ms?: number | null;
            /** Format: int32 */
            exit_code?: number | null;
            failure_reason?: string | null;
            /** Format: date-time */
            finished_at?: string | null;
            /** Format: uuid */
            machine_id: string;
            output_truncated: boolean;
            /** Format: date-time */
            started_at?: string | null;
            status: components["schemas"]["ResultStatusDto"];
            stderr: string;
            stdout: string;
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
        GroupDto: {
            consent_mode: components["schemas"]["ConsentModeDto"];
            /** Format: date-time */
            created_at: string;
            /** Format: uuid */
            id: string;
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
        /** @description Ce qu'il faut à l'installation d'un agent (valeurs configurées sur le serveur). */
        InstallInfoDto: {
            /** @description URL du plan agent, ex. `wss://agents.exemple.fr`. */
            agent_url?: string | null;
            /** @description Empreinte SHA-256 du certificat du plan agent, épinglée par l'agent. */
            server_cert_fingerprint?: string | null;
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
            clear_expiration?: boolean;
            /** Format: date-time */
            expires_at?: string | null;
            label?: string | null;
        };
        /** @description Machine du parc. */
        MachineDto: {
            /** @description Identité de l'agent : empreinte SHA-256 de sa clé publique, en hexadécimal. */
            agent_id: string;
            agent_version: string;
            arch?: null | components["schemas"]["ArchDto"];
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
            hostname: string;
            /** Format: uuid */
            id: string;
            /** Format: date-time */
            inventory_at?: string | null;
            /** Format: date-time */
            last_seen_at?: string | null;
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
        /** @description Contexte de la requête courante. */
        MeDto: {
            /** @description Capacités accordées par le rôle dans l'organisation active. */
            capabilities: components["schemas"]["CapabilityDto"][];
            /** @description IP du client telle que l'établit le serveur (proxys de confiance seulement). */
            client_ip: string;
            email: string;
            organization_id: string;
            role: components["schemas"]["RoleDto"];
            user_id: string;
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
        NewScriptDto: {
            body: string;
            description?: string;
            name: string;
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
        /** @enum {string} */
        OsFamilyDto: "windows" | "linux" | "macos";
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
        /** @enum {string} */
        ResultStatusDto: "pending" | "running" | "completed" | "timed_out" | "cancelled" | "failed" | "offline";
        /**
         * @description Rôle dans l'organisation active.
         * @enum {string}
         */
        RoleDto: "owner" | "admin" | "technician" | "viewer";
        ScriptDto: {
            body: string;
            /** Format: date-time */
            created_at: string;
            created_by: string;
            description: string;
            /** Format: uuid */
            id: string;
            name: string;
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
        /** @description Modification d'un script : seuls les champs présents changent. */
        ScriptPatchDto: {
            body?: string | null;
            description?: string | null;
            name?: string | null;
            shell?: null | components["schemas"]["ShellDto"];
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
        /** @description Session de terminal ouverte : l'ordre d'ouverture est parti vers l'agent. */
        TerminalSessionDto: {
            context: components["schemas"]["ExecContextDto"];
            /** Format: uuid */
            machine_id: string;
            /** Format: uuid */
            session_id: string;
            shell: components["schemas"]["ShellDto"];
            viewer: components["schemas"]["ViewerAccessDto"];
        };
        /** @enum {string} */
        TokenStateDto: "active" | "expired" | "exhausted" | "revoked";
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
            /** Format: int32 */
            relay_protocol_version: number;
            /** Format: uuid */
            session_id: string;
            /** @description Sous-protocole WebSocket à offrir (`rmm.relay.v1`). */
            subprotocol: string;
            /** @description Jeton à usage unique de la jambe spectateur, lié à cette session. */
            token: string;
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
                /** @description Nom exact du logiciel, sans distinction de casse. */
                name: string;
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
}
