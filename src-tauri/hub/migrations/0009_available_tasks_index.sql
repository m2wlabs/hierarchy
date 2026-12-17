-- Covering partial index for get_available_tasks. Pending tasks are scanned in
-- phase/ordinal order and filtered by tier and capabilities; keeping only
-- pending rows and the needed columns in the index avoids reading the wide
-- task rows (which hold all state/merge/worktree columns) on every list call.
CREATE INDEX tasks_pending_cover
    ON tasks (
        phase_id,
        ordinal,
        id,
        title,
        version,
        min_tier,
        required_capabilities_json
    )
    WHERE state = 'pending';
