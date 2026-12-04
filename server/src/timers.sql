CREATE TABLE IF NOT EXISTS home_timers (
    id INTEGER PRIMARY KEY,
    home TEXT NOT NULL, owner TEXT NOT NULL, operation TEXT NOT NULL,
    origin_device TEXT NOT NULL, origin_room TEXT NOT NULL,
    rule TEXT NOT NULL CHECK(rule IN ('origin','follow','room')), target_room TEXT,
    name TEXT, seconds INTEGER NOT NULL, due INTEGER NOT NULL, deadline INTEGER NOT NULL,
    state TEXT NOT NULL DEFAULT 'scheduled', command TEXT UNIQUE REFERENCES alarm_commands(id),
    UNIQUE(home, owner, operation),
    FOREIGN KEY(home, origin_device) REFERENCES devices(home, id),
    FOREIGN KEY(home, origin_room) REFERENCES rooms(home, id),
    FOREIGN KEY(home, target_room) REFERENCES rooms(home, id)
);
CREATE INDEX IF NOT EXISTS due_home_timers ON home_timers(due) WHERE state='scheduled';
CREATE INDEX IF NOT EXISTS pending_alarm_expiry ON alarm_commands(expires) WHERE status IN ('queued','offered');
CREATE TABLE IF NOT EXISTS timer_presence (
    home TEXT NOT NULL, owner TEXT NOT NULL, room TEXT NOT NULL, observed INTEGER NOT NULL,
    PRIMARY KEY(home, owner), FOREIGN KEY(home, room) REFERENCES rooms(home, id)
);
