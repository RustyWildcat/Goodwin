CREATE TABLE IF NOT EXISTS users (
    id INTEGER PRIMARY KEY, password_hash TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS memberships (
    home TEXT NOT NULL REFERENCES homes(id), user_id INTEGER NOT NULL REFERENCES users(id),
    PRIMARY KEY (home, user_id)
);
CREATE TABLE IF NOT EXISTS user_sessions (
    digest BLOB PRIMARY KEY, user_id INTEGER NOT NULL REFERENCES users(id), expires INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS companion_phones (
    id INTEGER PRIMARY KEY AUTOINCREMENT, user_id INTEGER NOT NULL REFERENCES users(id),
    name TEXT NOT NULL, credential_digest BLOB NOT NULL UNIQUE
);
CREATE TABLE IF NOT EXISTS companion_sessions (
    digest BLOB PRIMARY KEY NOT NULL, phone INTEGER NOT NULL REFERENCES companion_phones(id) ON DELETE CASCADE,
    expires INTEGER NOT NULL, home TEXT REFERENCES homes(id)
);
CREATE INDEX IF NOT EXISTS companion_sessions_phone ON companion_sessions(phone);
