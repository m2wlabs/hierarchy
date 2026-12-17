-- 0005: project git/integration fields (spec §5.1).

ALTER TABLE projects ADD COLUMN integration_branch TEXT;
ALTER TABLE projects ADD COLUMN paused_reason TEXT;
