CREATE TABLE monitors (
  id TEXT PRIMARY KEY,
  created_at INTEGER NOT NULL,
  down INTEGER NOT NULL DEFAULT 0,
  since INTEGER NOT NULL,
  failures INTEGER NOT NULL DEFAULT 0,
  first_failed_at INTEGER,
  reason TEXT,
  notified_at INTEGER,
  last_ok_at INTEGER,
  started_at INTEGER,
  failed_at INTEGER,
  failure TEXT
) WITHOUT ROWID;

CREATE TABLE incidents (
  id INTEGER PRIMARY KEY,
  monitor_id TEXT NOT NULL,
  started_at INTEGER NOT NULL,
  ended_at INTEGER,
  reason TEXT NOT NULL
);
CREATE INDEX incidents_monitor ON incidents (monitor_id, started_at);
CREATE INDEX incidents_ended ON incidents (ended_at);

CREATE TABLE outbox (
  id INTEGER PRIMARY KEY,
  channel TEXT NOT NULL,
  subject TEXT NOT NULL,
  body TEXT NOT NULL,
  created_at INTEGER NOT NULL,
  attempts INTEGER NOT NULL DEFAULT 0,
  next_attempt_at INTEGER NOT NULL,
  error TEXT
);

CREATE TABLE runs (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  lease_until INTEGER NOT NULL,
  finished_at INTEGER,
  responses TEXT
);
INSERT INTO runs (id, lease_until) VALUES (1, 0);
