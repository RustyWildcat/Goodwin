CREATE TABLE IF NOT EXISTS alarm_commands (
    id TEXT PRIMARY KEY NOT NULL,
    home TEXT NOT NULL, device TEXT NOT NULL, operation TEXT NOT NULL,
    created INTEGER NOT NULL, expires INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'queued',
    attempts INTEGER NOT NULL DEFAULT 0, last_session TEXT,
    FOREIGN KEY (home, device) REFERENCES devices(home, id),
    UNIQUE (home, operation)
);
CREATE INDEX IF NOT EXISTS alarm_delivery ON alarm_commands(home, device, status, created);
