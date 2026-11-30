ALTER TABLE rmm.command_jobs DROP COLUMN ai_action_request_id;
DROP TABLE rmm.ai_action_request;
ALTER TABLE rmm.org_ai_access
    DROP CONSTRAINT org_ai_access_desktop_needs_actions,
    DROP CONSTRAINT org_ai_access_actions_need_read,
    DROP COLUMN desktop_enabled,
    DROP COLUMN actions_enabled;
