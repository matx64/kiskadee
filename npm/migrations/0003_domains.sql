CREATE TABLE domains (
  name TEXT PRIMARY KEY,
  expires_at INTEGER,
  warned_days INTEGER,
  failing_since INTEGER,
  failure_reported INTEGER NOT NULL DEFAULT 0,
  error TEXT,
  next_check_at INTEGER NOT NULL
) WITHOUT ROWID;
