-- The user set a notification aside until this Unix-millisecond instant (ADR 0059).
ALTER TABLE notification_threads ADD COLUMN snoozed_until INTEGER;
CREATE INDEX notification_threads_snoozed ON notification_threads(snoozed_until) WHERE snoozed_until IS NOT NULL;
PRAGMA user_version = 4;
