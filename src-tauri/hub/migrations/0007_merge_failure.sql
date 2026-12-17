-- 0007: persist merge failure details so a failed merge can be retried.

ALTER TABLE tasks ADD COLUMN merge_error TEXT;
