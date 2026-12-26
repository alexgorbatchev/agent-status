//! Zstd compression and SHA-256 content deduplication for stored telemetry event payloads.
use crate::{Error, Result};
use rusqlite::{Transaction, params};
use sha2::{Digest, Sha256};

/// Minimum uncompressed JSON byte size before applying inline zstd compression.
pub const INLINE_COMPRESS_THRESHOLD: usize = 128;

/// Minimum uncompressed JSON byte size before content-addressing into `telemetry_blobs`.
pub const DEDUP_THRESHOLD: usize = 1024;

/// Default zstd compression level (fast streaming speed with strong JSON compression).
pub const ZSTD_LEVEL: i32 = 3;

/// Encoded form of one telemetry event's JSON payload.
#[derive(Debug, PartialEq, Eq)]
pub enum EncodedPayload {
    /// Stored directly in `telemetry_events.data_json`.
    Plain(String),
    /// Stored zstd-compressed in `telemetry_events.data_blob`.
    InlineBlob(Vec<u8>),
    /// Stored zstd-compressed in `telemetry_blobs` keyed by SHA-256 of the uncompressed JSON.
    DedupBlob {
        sha256: [u8; 32],
        compressed: Vec<u8>,
    },
}

/// Encodes a telemetry JSON string using zstd compression and optional content deduplication.
pub fn encode_json(json: &str) -> Result<EncodedPayload> {
    if json.len() < INLINE_COMPRESS_THRESHOLD {
        return Ok(EncodedPayload::Plain(json.to_owned()));
    }
    let compressed =
        zstd::bulk::compress(json.as_bytes(), ZSTD_LEVEL).map_err(Error::Compression)?;
    if json.len() >= DEDUP_THRESHOLD {
        let sha256: [u8; 32] = Sha256::digest(json.as_bytes()).into();
        return Ok(EncodedPayload::DedupBlob { sha256, compressed });
    }
    if compressed.len() < json.len() {
        Ok(EncodedPayload::InlineBlob(compressed))
    } else {
        Ok(EncodedPayload::Plain(json.to_owned()))
    }
}

/// Decodes a telemetry row's payload from plain text, inline zstd blob, or deduplicated blob.
/// Non-empty `data_json` takes precedence so legacy rows and direct SQL edits stay observable.
pub fn decode_row(
    data_json: &str,
    data_blob: Option<&[u8]>,
    blob_data: Option<&[u8]>,
) -> Result<String> {
    if !data_json.is_empty() {
        return Ok(data_json.to_owned());
    }
    let Some(compressed) = blob_data.or(data_blob) else {
        return Ok(String::new());
    };
    let bytes = zstd::stream::decode_all(compressed).map_err(Error::Compression)?;
    String::from_utf8(bytes).map_err(|error| {
        Error::Compression(std::io::Error::new(std::io::ErrorKind::InvalidData, error))
    })
}

/// Columns to bind on `telemetry_events` after persisting any deduplicated blob.
pub(crate) struct StoredColumns<'a> {
    pub data_json: &'a str,
    pub data_blob: Option<&'a [u8]>,
    pub blob_sha256: Option<&'a [u8]>,
    pub dedup_hit: bool,
}

/// Persists any deduplicated blob reference and returns the columns to store on `telemetry_events`.
pub(crate) fn store_encoded<'a>(
    tx: &Transaction<'_>,
    encoded: &'a EncodedPayload,
) -> Result<StoredColumns<'a>> {
    match encoded {
        EncodedPayload::Plain(json) => Ok(StoredColumns {
            data_json: json.as_str(),
            data_blob: None,
            blob_sha256: None,
            dedup_hit: false,
        }),
        EncodedPayload::InlineBlob(bytes) => Ok(StoredColumns {
            data_json: "",
            data_blob: Some(bytes.as_slice()),
            blob_sha256: None,
            dedup_hit: false,
        }),
        EncodedPayload::DedupBlob { sha256, compressed } => {
            let existed: bool = tx
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM telemetry_blobs WHERE sha256=?)")?
                .query_row([sha256.as_slice()], |row| row.get(0))?;
            tx.prepare_cached(
                "INSERT INTO telemetry_blobs(sha256,data,ref_count) VALUES(?1,?2,1)
                ON CONFLICT(sha256) DO UPDATE SET ref_count=ref_count+1",
            )?
            .execute(params![sha256.as_slice(), compressed.as_slice()])?;
            Ok(StoredColumns {
                data_json: "",
                data_blob: None,
                blob_sha256: Some(sha256.as_slice()),
                dedup_hit: existed,
            })
        }
    }
}

/// Decrements the reference count for a single blob hash and removes it once unreferenced.
pub(crate) fn release_blob(tx: &Transaction<'_>, sha256: &[u8]) -> Result<()> {
    tx.prepare_cached("UPDATE telemetry_blobs SET ref_count=ref_count-1 WHERE sha256=?")?
        .execute([sha256])?;
    tx.prepare_cached("DELETE FROM telemetry_blobs WHERE sha256=? AND ref_count<=0")?
        .execute([sha256])?;
    Ok(())
}

/// Decrements reference counts for every deduplicated blob owned by rows matching `where_clause`
/// and deletes any blobs whose reference count drops to zero.
pub(crate) fn release_blobs_where(
    tx: &Transaction<'_>,
    where_clause: &str,
    params: impl rusqlite::Params,
) -> Result<()> {
    let sql = format!(
        "WITH doomed AS (
            SELECT blob_sha256 AS sha, COUNT(*) AS n
            FROM telemetry_events
            WHERE ({where_clause}) AND blob_sha256 IS NOT NULL
            GROUP BY blob_sha256
        )
        UPDATE telemetry_blobs
        SET ref_count = ref_count - doomed.n
        FROM doomed
        WHERE telemetry_blobs.sha256 = doomed.sha"
    );
    tx.prepare(&sql)?.execute(params)?;
    tx.prepare_cached("DELETE FROM telemetry_blobs WHERE ref_count<=0")?
        .execute([])?;
    Ok(())
}
