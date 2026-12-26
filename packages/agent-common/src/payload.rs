//! Telemetry payload sanitization: strip inline image bytes to metadata and cap oversized fields.
use crate::types::{EventData, FileModification, Image};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Maximum retained byte length for individual text fields and structured JSON payloads.
pub const MAX_TEXT_FIELD_BYTES: usize = 256 * 1024;

/// Summary of mutations made while sanitizing one or more telemetry payloads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SanitizeStats {
    pub images_stripped: u64,
    pub image_bytes_removed: u64,
    pub fields_truncated: u64,
    pub bytes_truncated: u64,
}

impl SanitizeStats {
    pub fn is_modified(&self) -> bool {
        self.images_stripped > 0 || self.fields_truncated > 0
    }

    pub fn merge(&mut self, other: Self) {
        self.images_stripped += other.images_stripped;
        self.image_bytes_removed += other.image_bytes_removed;
        self.fields_truncated += other.fields_truncated;
        self.bytes_truncated += other.bytes_truncated;
    }
}

/// Strips inline image bytes (retaining metadata) and caps oversized text/JSON fields in place.
pub fn sanitize_event_data(data: &mut EventData) -> SanitizeStats {
    sanitize_event_data_with_limit(data, MAX_TEXT_FIELD_BYTES)
}

/// Same as [`sanitize_event_data`] with an explicit byte limit for text/JSON fields.
pub fn sanitize_event_data_with_limit(data: &mut EventData, max_bytes: usize) -> SanitizeStats {
    let mut stats = SanitizeStats::default();
    let stripped = strip_images(&mut data.images, &mut stats);

    if let Some(output) = &mut data.tool_output {
        scrub_json_string(output, &mut stats);
        scrub_data_uris(output, &mut stats);
        truncate_text(output, max_bytes, &mut stats);
    }
    for text in [
        &mut data.content,
        &mut data.last_prompt,
        &mut data.question,
        &mut data.delta,
    ]
    .into_iter()
    .flatten()
    {
        scrub_data_uris(text, &mut stats);
        truncate_text(text, max_bytes, &mut stats);
    }
    if let Some(modification) = &mut data.file_modification {
        sanitize_file_modification(modification, max_bytes, &mut stats);
    }
    if let Some(input) = &mut data.tool_input {
        sanitize_json_map(input, max_bytes, &mut stats);
    }
    if let Some(native) = &mut data.native {
        sanitize_json_value(native, max_bytes, &mut stats);
        cap_json_value(native, max_bytes, &mut stats);
    }
    if !stripped.is_empty() {
        attach_stripped_images(&mut data.native, stripped);
    }
    stats
}

/// Sanitizes a raw stored telemetry JSON object while preserving any legacy or unknown keys.
pub fn sanitize_json_str(raw: &str) -> Result<(String, SanitizeStats), serde_json::Error> {
    sanitize_json_str_with_limit(raw, MAX_TEXT_FIELD_BYTES)
}

/// Same as [`sanitize_json_str`] with an explicit byte limit for text/JSON fields.
pub fn sanitize_json_str_with_limit(
    raw: &str,
    max_bytes: usize,
) -> Result<(String, SanitizeStats), serde_json::Error> {
    if raw.is_empty() {
        return Ok((String::new(), SanitizeStats::default()));
    }
    let mut value: Value = serde_json::from_str(raw)?;
    let stats = sanitize_raw_event_json(&mut value, max_bytes);
    if !stats.is_modified() {
        return Ok((raw.to_owned(), stats));
    }
    Ok((serde_json::to_string(&value)?, stats))
}

fn sanitize_raw_event_json(value: &mut Value, max_bytes: usize) -> SanitizeStats {
    let mut stats = SanitizeStats::default();
    let Some(object) = value.as_object_mut() else {
        sanitize_json_value(value, max_bytes, &mut stats);
        cap_json_value(value, max_bytes, &mut stats);
        return stats;
    };

    let mut stripped = Vec::new();
    if let Some(Value::Array(images)) = object.get_mut("images") {
        for (index, item) in images.iter_mut().enumerate() {
            if let Some(meta) = strip_image_json(index, item, &mut stats) {
                stripped.push(meta);
            }
        }
    }

    if let Some(Value::String(output)) = object.get_mut("toolOutput") {
        scrub_json_string(output, &mut stats);
        scrub_data_uris(output, &mut stats);
        truncate_text(output, max_bytes, &mut stats);
    }

    for (key, field) in object.iter_mut() {
        if matches!(key.as_str(), "images" | "toolOutput") {
            continue;
        }
        match key.as_str() {
            "fileModification" => sanitize_file_modification_json(field, max_bytes, &mut stats),
            "toolInput" => {
                if let Some(map) = field.as_object_mut() {
                    sanitize_json_map(map, max_bytes, &mut stats);
                } else {
                    sanitize_json_value(field, max_bytes, &mut stats);
                    cap_json_value(field, max_bytes, &mut stats);
                }
            }
            "native" => {
                sanitize_json_value(field, max_bytes, &mut stats);
                cap_json_value(field, max_bytes, &mut stats);
            }
            _ => {
                if let Value::String(text) = field {
                    scrub_data_uris(text, &mut stats);
                    truncate_text(text, max_bytes, &mut stats);
                } else {
                    sanitize_json_value(field, max_bytes, &mut stats);
                    cap_json_value(field, max_bytes, &mut stats);
                }
            }
        }
    }

    if !stripped.is_empty() {
        let mut native = object.remove("native");
        attach_stripped_images(&mut native, stripped);
        if let Some(native) = native {
            object.insert("native".into(), native);
        }
    }

    stats
}

fn strip_images(images: &mut [Image], stats: &mut SanitizeStats) -> Vec<Value> {
    let mut stripped = Vec::new();
    for (index, image) in images.iter_mut().enumerate() {
        if !image.data.is_empty() {
            let (byte_size, sha256) = digest_base64(&image.data);
            stats.images_stripped += 1;
            stats.image_bytes_removed += image.data.len() as u64;
            image.data.clear();
            stripped.push(stripped_image_entry(
                index,
                &image.media_type,
                byte_size,
                &sha256,
            ));
        } else if let Some((media_type, payload)) = parse_image_data_uri(&image.url) {
            if image.media_type.is_empty() {
                image.media_type = media_type.to_owned();
            }
            let (byte_size, sha256) = digest_base64(payload);
            stats.images_stripped += 1;
            stats.image_bytes_removed += image.url.len() as u64;
            image.url.clear();
            stripped.push(stripped_image_entry(
                index,
                &image.media_type,
                byte_size,
                &sha256,
            ));
        }
    }
    stripped
}

fn strip_image_json(index: usize, item: &mut Value, stats: &mut SanitizeStats) -> Option<Value> {
    let object = item.as_object_mut()?;
    let data = object
        .get("data")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if let Some(data) = data {
        let (byte_size, sha256) = digest_base64(&data);
        stats.images_stripped += 1;
        stats.image_bytes_removed += data.len() as u64;
        object.remove("data");
        let media_type = object
            .get("mediaType")
            .and_then(Value::as_str)
            .unwrap_or_default();
        return Some(stripped_image_entry(index, media_type, byte_size, &sha256));
    }
    let url = object
        .get("url")
        .and_then(Value::as_str)
        .map(str::to_owned)?;
    let (media_type, payload) = parse_image_data_uri(&url)?;
    let (byte_size, sha256) = digest_base64(payload);
    stats.images_stripped += 1;
    stats.image_bytes_removed += url.len() as u64;
    object.remove("url");
    if object
        .get("mediaType")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        object.insert("mediaType".into(), Value::String(media_type.to_owned()));
    }
    let media_type = object
        .get("mediaType")
        .and_then(Value::as_str)
        .unwrap_or_default();
    Some(stripped_image_entry(index, media_type, byte_size, &sha256))
}

fn stripped_image_entry(index: usize, media_type: &str, byte_size: u64, sha256: &str) -> Value {
    let mut entry = Map::new();
    entry.insert("index".into(), json!(index));
    if !media_type.is_empty() {
        entry.insert("mediaType".into(), Value::String(media_type.to_owned()));
    }
    entry.insert("byteSize".into(), json!(byte_size));
    entry.insert("sha256".into(), Value::String(sha256.to_owned()));
    Value::Object(entry)
}

fn attach_stripped_images(native: &mut Option<Value>, mut entries: Vec<Value>) {
    match native {
        None => {
            *native = Some(json!({ "strippedImages": entries }));
        }
        Some(Value::Object(map)) => match map.get_mut("strippedImages") {
            Some(Value::Array(existing)) => existing.append(&mut entries),
            _ => {
                map.insert("strippedImages".into(), Value::Array(entries));
            }
        },
        Some(other) => {
            let previous = std::mem::replace(other, Value::Null);
            *other = json!({ "value": previous, "strippedImages": entries });
        }
    }
}

fn parse_image_data_uri(uri: &str) -> Option<(&str, &str)> {
    let rest = uri.strip_prefix("data:")?;
    let (media_type, payload) = rest.split_once(";base64,")?;
    if !media_type.starts_with("image/") || payload.len() < 16 {
        return None;
    }
    Some((media_type, payload))
}

fn digest_base64(encoded: &str) -> (u64, String) {
    let compact: std::borrow::Cow<'_, str> = if encoded.bytes().any(|b| b.is_ascii_whitespace()) {
        std::borrow::Cow::Owned(
            encoded
                .bytes()
                .filter(|b| !b.is_ascii_whitespace())
                .map(char::from)
                .collect(),
        )
    } else {
        std::borrow::Cow::Borrowed(encoded)
    };
    let decoded = STANDARD
        .decode(compact.as_bytes())
        .or_else(|_| STANDARD_NO_PAD.decode(compact.as_bytes()))
        .or_else(|_| URL_SAFE.decode(compact.as_bytes()))
        .or_else(|_| URL_SAFE_NO_PAD.decode(compact.as_bytes()));
    let bytes = match &decoded {
        Ok(bytes) => bytes.as_slice(),
        Err(_) => compact.as_bytes(),
    };
    let digest = Sha256::digest(bytes);
    (bytes.len() as u64, base16ct::lower::encode_string(&digest))
}

/// Scrubs inline base64 image blocks inside a JSON-serialized string (such as Codex or MCP toolOutput).
fn scrub_json_string(text: &mut String, stats: &mut SanitizeStats) {
    let trimmed = text.trim_start();
    if !(trimmed.starts_with('[') || trimmed.starts_with('{')) {
        return;
    }
    if !(text.contains("base64") || text.contains("data:image/") || text.contains("inlineData")) {
        return;
    }
    let Ok(mut parsed) = serde_json::from_str::<Value>(text) else {
        return;
    };
    let before = *stats;
    scrub_embedded_images_in_json(&mut parsed, stats);
    if stats.images_stripped > before.images_stripped
        && let Ok(serialized) = serde_json::to_string(&parsed)
    {
        *text = serialized;
    }
}

fn scrub_embedded_images_in_json(value: &mut Value, stats: &mut SanitizeStats) {
    match value {
        Value::String(text) => scrub_data_uris(text, stats),
        Value::Array(items) => {
            for item in items {
                scrub_embedded_images_in_json(item, stats);
            }
        }
        Value::Object(map) => {
            // Anthropic/Claude image block: {"type":"image","source":{"type":"base64","media_type":...,"data":...}}
            if map.get("type").and_then(Value::as_str) == Some("image")
                && let Some(Value::Object(source)) = map.get_mut("source")
                && source.get("type").and_then(Value::as_str) == Some("base64")
                && let Some(data) = source
                    .get("data")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            {
                let (byte_size, sha256) = digest_base64(&data);
                stats.images_stripped += 1;
                stats.image_bytes_removed += data.len() as u64;
                source.remove("data");
                source.insert("byteSize".into(), json!(byte_size));
                source.insert("sha256".into(), Value::String(sha256));
                source.insert("stripped".into(), Value::Bool(true));
                return;
            }
            // Pi/MCP image block: {"type":"image","data":"...","mimeType":"image/png"}
            if map.get("type").and_then(Value::as_str) == Some("image")
                && let Some(data) = map
                    .get("data")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            {
                let (byte_size, sha256) = digest_base64(&data);
                stats.images_stripped += 1;
                stats.image_bytes_removed += data.len() as u64;
                map.remove("data");
                map.insert("byteSize".into(), json!(byte_size));
                map.insert("sha256".into(), Value::String(sha256));
                map.insert("stripped".into(), Value::Bool(true));
                return;
            }
            // Gemini inlineData block: {"inlineData":{"mimeType":"image/...","data":"..."}}
            if let Some(Value::Object(inline)) = map.get_mut("inlineData")
                && inline
                    .get("mimeType")
                    .and_then(Value::as_str)
                    .is_some_and(|m| m.starts_with("image/"))
                && let Some(data) = inline
                    .get("data")
                    .and_then(Value::as_str)
                    .filter(|s| !s.is_empty())
                    .map(str::to_owned)
            {
                let (byte_size, sha256) = digest_base64(&data);
                stats.images_stripped += 1;
                stats.image_bytes_removed += data.len() as u64;
                inline.remove("data");
                inline.insert("byteSize".into(), json!(byte_size));
                inline.insert("sha256".into(), Value::String(sha256));
                inline.insert("stripped".into(), Value::Bool(true));
            }
            for child in map.values_mut() {
                scrub_embedded_images_in_json(child, stats);
            }
        }
        _ => {}
    }
}

/// Replaces inline `data:image/<type>;base64,<payload>` URIs in linear time without regex.
pub fn scrub_data_uris(text: &mut String, stats: &mut SanitizeStats) {
    const PREFIX: &str = "data:image/";
    const MARKER: &str = ";base64,";
    if !text.contains(PREFIX) {
        return;
    }
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len().min(4096));
    let mut cursor = 0;
    let mut changed = false;

    while let Some(rel) = text[cursor..].find(PREFIX) {
        let start = cursor + rel;
        let subtype_start = start + PREFIX.len();
        let mut idx = subtype_start;
        while idx < bytes.len() && idx - subtype_start < 64 && is_media_subtype_byte(bytes[idx]) {
            idx += 1;
        }
        if idx > subtype_start && text[idx..].starts_with(MARKER) {
            let payload_start = idx + MARKER.len();
            let mut payload_end = payload_start;
            while payload_end < bytes.len() && is_base64_byte(bytes[payload_end]) {
                payload_end += 1;
            }
            if payload_end - payload_start >= 16 {
                let media_type = &text[start + "data:".len()..idx];
                let payload = &text[payload_start..payload_end];
                let (byte_size, sha256) = digest_base64(payload);
                out.push_str(&text[cursor..start]);
                out.push_str(&format!(
                    "[image stripped: {media_type}, {byte_size} bytes, sha256:{sha256}]"
                ));
                stats.images_stripped += 1;
                stats.image_bytes_removed += (payload_end - start) as u64;
                cursor = payload_end;
                changed = true;
                continue;
            }
        }
        out.push_str(&text[cursor..subtype_start]);
        cursor = subtype_start;
    }

    if changed {
        out.push_str(&text[cursor..]);
        *text = out;
    }
}

fn is_media_subtype_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')
}

fn is_base64_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'+' | b'/' | b'=' | b'-' | b'_')
}

/// Truncates a string to at most `max_bytes` UTF-8 bytes, appending a size marker when truncated.
pub fn truncate_text(text: &mut String, max_bytes: usize, stats: &mut SanitizeStats) {
    if text.len() <= max_bytes {
        return;
    }
    let original_bytes = text.len();
    let suffix = format!("\n... [truncated: original {original_bytes} bytes]");
    let keep = max_bytes.saturating_sub(suffix.len());
    let boundary = text.floor_char_boundary(keep);
    text.truncate(boundary);
    if suffix.len() <= max_bytes {
        text.push_str(&suffix);
    }
    stats.fields_truncated += 1;
    stats.bytes_truncated += (original_bytes - boundary) as u64;
}

fn sanitize_file_modification(
    modification: &mut FileModification,
    max_bytes: usize,
    stats: &mut SanitizeStats,
) {
    if let Some(content) = &mut modification.content {
        scrub_data_uris(content, stats);
        truncate_text(content, max_bytes, stats);
    }
    let mut used = 0usize;
    let mut dropped_bytes = 0usize;
    let mut truncated = false;
    let mut kept_hunks = Vec::with_capacity(modification.hunks.len());
    for mut hunk in std::mem::take(&mut modification.hunks) {
        if truncated {
            for line in &hunk.lines {
                dropped_bytes += line.content.len();
            }
            continue;
        }
        let mut kept_lines = Vec::with_capacity(hunk.lines.len());
        for mut line in hunk.lines {
            scrub_data_uris(&mut line.content, stats);
            if truncated {
                dropped_bytes += line.content.len();
                continue;
            }
            let remaining = max_bytes.saturating_sub(used);
            if line.content.len() <= remaining {
                used += line.content.len();
                kept_lines.push(line);
            } else {
                let original = line.content.len();
                truncate_text(&mut line.content, remaining.max(64), stats);
                dropped_bytes += original.saturating_sub(line.content.len());
                used = max_bytes;
                kept_lines.push(line);
                truncated = true;
            }
        }
        hunk.lines = kept_lines;
        if !hunk.lines.is_empty() {
            kept_hunks.push(hunk);
        }
    }
    if truncated && dropped_bytes > 0 {
        stats.bytes_truncated += dropped_bytes as u64;
    }
    modification.hunks = kept_hunks;
}

fn sanitize_file_modification_json(value: &mut Value, max_bytes: usize, stats: &mut SanitizeStats) {
    let Ok(mut modification) = serde_json::from_value::<FileModification>(value.clone()) else {
        sanitize_json_value(value, max_bytes, stats);
        cap_json_value(value, max_bytes, stats);
        return;
    };
    let before = *stats;
    sanitize_file_modification(&mut modification, max_bytes, stats);
    if (stats.images_stripped > before.images_stripped
        || stats.fields_truncated > before.fields_truncated)
        && let Ok(updated) = serde_json::to_value(modification)
    {
        *value = updated;
    }
}

fn sanitize_json_map(map: &mut Map<String, Value>, max_bytes: usize, stats: &mut SanitizeStats) {
    for value in map.values_mut() {
        sanitize_json_value(value, max_bytes, stats);
    }
    let serialized_len = json_len_map(map);
    if serialized_len > max_bytes {
        let mut wrapper = Value::Object(std::mem::take(map));
        cap_json_value(&mut wrapper, max_bytes, stats);
        if let Value::Object(capped) = wrapper {
            *map = capped;
        }
    }
}

fn sanitize_json_value(value: &mut Value, max_bytes: usize, stats: &mut SanitizeStats) {
    scrub_embedded_images_in_json(value, stats);
    truncate_json_strings(value, max_bytes, stats);
}

fn truncate_json_strings(value: &mut Value, max_bytes: usize, stats: &mut SanitizeStats) {
    match value {
        Value::String(text) => truncate_text(text, max_bytes, stats),
        Value::Array(items) => {
            for item in items {
                truncate_json_strings(item, max_bytes, stats);
            }
        }
        Value::Object(map) => {
            for child in map.values_mut() {
                truncate_json_strings(child, max_bytes, stats);
            }
        }
        _ => {}
    }
}

fn cap_json_value(value: &mut Value, max_bytes: usize, stats: &mut SanitizeStats) {
    let serialized = match serde_json::to_string(value) {
        Ok(serialized) if serialized.len() > max_bytes => serialized,
        _ => return,
    };
    let original_bytes = serialized.len();
    let mut preview = serialized;
    let preview_budget = max_bytes.saturating_sub(128).min(4096);
    let boundary = preview.floor_char_boundary(preview_budget);
    preview.truncate(boundary);
    *value = json!({
        "_truncated": true,
        "originalBytes": original_bytes,
        "preview": preview,
    });
    stats.fields_truncated += 1;
    stats.bytes_truncated += (original_bytes - boundary) as u64;
}

fn json_len_map(map: &Map<String, Value>) -> usize {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 += buf.len();
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    let _ = serde_json::to_writer(&mut counter, map);
    counter.0
}
