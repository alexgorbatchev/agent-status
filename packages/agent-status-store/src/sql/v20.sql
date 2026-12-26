-- Deduplicated zstd-compressed telemetry payloads keyed by SHA-256 of uncompressed JSON.
CREATE TABLE IF NOT EXISTS telemetry_blobs (
    sha256    BLOB PRIMARY KEY,
    data      BLOB NOT NULL,
    ref_count INTEGER NOT NULL DEFAULT 1
) WITHOUT ROWID;

CREATE INDEX IF NOT EXISTS idx_blobs_zero_ref
    ON telemetry_blobs(sha256) WHERE ref_count <= 0;
