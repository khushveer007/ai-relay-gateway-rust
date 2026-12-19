-- Allow marking providers that do not support upstream SSE streaming.
ALTER TABLE providers ADD COLUMN supports_streaming INTEGER NOT NULL DEFAULT 1;
