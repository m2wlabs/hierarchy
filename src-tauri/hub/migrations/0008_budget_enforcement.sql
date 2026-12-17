-- 0008: retryable budget breach enforcement.
-- enforced_at is set once the over-limit action for a 100% alert has been
-- applied (or is a no-op for 'notify'). NULL means enforcement is still owed.

ALTER TABLE budget_alerts ADD COLUMN enforced_at INTEGER;
