CREATE TABLE IF NOT EXISTS homes (
    id TEXT PRIMARY KEY NOT NULL, name TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS rooms (
    home TEXT NOT NULL REFERENCES homes(id), id TEXT NOT NULL, name TEXT NOT NULL,
    PRIMARY KEY (home, id)
);
CREATE TABLE IF NOT EXISTS invites (
    digest BLOB PRIMARY KEY NOT NULL, home TEXT NOT NULL, room TEXT NOT NULL,
    name TEXT NOT NULL, expires INTEGER NOT NULL,
    FOREIGN KEY (home, room) REFERENCES rooms(home, id)
);
CREATE TABLE IF NOT EXISTS devices (
    home TEXT NOT NULL, id TEXT NOT NULL, room TEXT NOT NULL, name TEXT NOT NULL,
    credential BLOB UNIQUE, session TEXT, revision INTEGER NOT NULL DEFAULT 0,
    last_seen INTEGER, valid_until INTEGER,
    PRIMARY KEY (home, id), FOREIGN KEY (home, room) REFERENCES rooms(home, id)
);
CREATE TABLE IF NOT EXISTS inventories (
    home TEXT NOT NULL, device TEXT NOT NULL, session TEXT NOT NULL,
    revision INTEGER NOT NULL, received INTEGER NOT NULL, snapshot TEXT NOT NULL,
    PRIMARY KEY (home, device, session, revision),
    FOREIGN KEY (home, device) REFERENCES devices(home, id)
);
