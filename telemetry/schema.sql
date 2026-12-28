-- Privacy-friendly anonymous telemetry schema for Amplura for Windows.
-- Intentionally NO IP address, user-agent, username, email, hostname, audio data,
-- device names, or file paths are ever collected or stored.
-- Timestamps are truncated to UTC calendar dates (YYYY-MM-DD) for extra privacy.

CREATE TABLE IF NOT EXISTS installs (
    install_id TEXT PRIMARY KEY,
    first_version TEXT NOT NULL,
    current_version TEXT NOT NULL,
    previous_version TEXT,
    arch TEXT NOT NULL CHECK (arch IN ('x64', 'arm64')),
    os TEXT NOT NULL CHECK (os IN ('win10', 'win11', 'other')),
    first_seen TEXT NOT NULL,
    last_seen TEXT NOT NULL,
    updated_at TEXT
);

CREATE INDEX IF NOT EXISTS idx_installs_last_seen ON installs (last_seen);
CREATE INDEX IF NOT EXISTS idx_installs_current_version ON installs (current_version);
