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
