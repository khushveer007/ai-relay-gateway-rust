-- Add toggle to keep retrying HTTP 429 "Too many pending requests" responses until the request deadline.
INSERT OR IGNORE INTO settings (key, value) VALUES ('keep_retrying_pending_requests', 'false');
