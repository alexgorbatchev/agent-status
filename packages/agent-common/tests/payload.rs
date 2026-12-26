use agent_common::{
    payload::{
        MAX_TEXT_FIELD_BYTES, SanitizeStats, sanitize_event_data, sanitize_event_data_with_limit,
        sanitize_json_str, sanitize_json_str_with_limit, scrub_data_uris, truncate_text,
    },
    types::{DiffHunk, DiffLine, EventData, FileModification, Image},
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

#[test]
fn strips_inline_image_bytes_and_preserves_metadata_and_idempotency() {
    let png_bytes = b"\x89PNG\r\n\x1a\nfake-screenshot-bytes-0123456789";
    let b64 = STANDARD.encode(png_bytes);
    let mut data = EventData {
        images: vec![
            Image {
                media_type: "image/png".into(),
                data: b64.clone(),
                url: "https://example.test/ref.png".into(),
                file_id: "file-1".into(),
            },
            Image {
                media_type: String::new(),
                data: String::new(),
                url: format!("data:image/webp;base64,{b64}"),
                file_id: String::new(),
            },
            Image {
                media_type: "image/jpeg".into(),
                data: String::new(),
                url: "https://example.test/keep.jpg".into(),
                file_id: "file-3".into(),
            },
        ],
        ..Default::default()
    };

    let stats = sanitize_event_data(&mut data);
    assert_eq!(stats.images_stripped, 2);
    assert!(stats.image_bytes_removed > b64.len() as u64);
    assert!(stats.is_modified());

    assert!(data.images[0].data.is_empty());
    assert_eq!(data.images[0].media_type, "image/png");
    assert_eq!(data.images[0].url, "https://example.test/ref.png");
    assert_eq!(data.images[0].file_id, "file-1");

    assert!(data.images[1].url.is_empty());
    assert_eq!(data.images[1].media_type, "image/webp");

    assert_eq!(data.images[2].url, "https://example.test/keep.jpg");
    assert_eq!(data.images[2].file_id, "file-3");

    let stripped = data.native.as_ref().unwrap()["strippedImages"]
        .as_array()
        .unwrap();
    assert_eq!(stripped.len(), 2);
    assert_eq!(stripped[0]["index"], 0);
    assert_eq!(stripped[0]["mediaType"], "image/png");
    assert_eq!(stripped[0]["byteSize"], png_bytes.len() as u64);
    assert_eq!(stripped[0]["sha256"].as_str().unwrap().len(), 64);
    assert_eq!(stripped[1]["index"], 1);
    assert_eq!(stripped[1]["mediaType"], "image/webp");
    assert_eq!(stripped[0]["sha256"], stripped[1]["sha256"]);

    // Second pass is completely idempotent.
    let second = sanitize_event_data(&mut data);
    assert!(!second.is_modified());
    assert_eq!(
        data.native.as_ref().unwrap()["strippedImages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn scrubs_duplicate_base64_images_from_codex_claude_pi_and_gemini_tool_outputs() {
    let payload = STANDARD.encode(b"screenshot-payload-data-for-testing-dedup");

    // Codex array toolOutput with input_image data URI.
    let codex_output = json!([
        {"type": "input_text", "text": "screenshot captured"},
        {"type": "input_image", "image_url": format!("data:image/png;base64,{payload}")}
    ])
    .to_string();
    let mut codex = EventData {
        tool_output: Some(codex_output),
        ..Default::default()
    };
    let stats = sanitize_event_data(&mut codex);
    assert_eq!(stats.images_stripped, 1);
    let out = codex.tool_output.unwrap();
    assert!(!out.contains(&payload));
    assert!(out.contains("screenshot captured"));
    assert!(out.contains("[image stripped: image/png,"));

    // Claude/Pi/Gemini blocks inside JSON toolOutput.
    let mixed = json!([
        {"type": "image", "source": {"type": "base64", "media_type": "image/png", "data": payload}},
        {"type": "image", "mimeType": "image/jpeg", "data": payload},
        {"inlineData": {"mimeType": "image/webp", "data": payload}}
    ])
    .to_string();
    let mut mixed_event = EventData {
        tool_output: Some(mixed),
        ..Default::default()
    };
    let stats = sanitize_event_data(&mut mixed_event);
    assert_eq!(stats.images_stripped, 3);
    let parsed: serde_json::Value =
        serde_json::from_str(mixed_event.tool_output.as_deref().unwrap()).unwrap();
    assert!(parsed[0]["source"].get("data").is_none());
    assert_eq!(parsed[0]["source"]["stripped"], true);
    assert!(parsed[1].get("data").is_none());
    assert_eq!(parsed[1]["stripped"], true);
    assert!(parsed[2]["inlineData"].get("data").is_none());
    assert_eq!(parsed[2]["inlineData"]["stripped"], true);
}

#[test]
fn truncates_oversized_text_and_json_fields_at_limit_preserving_utf8() {
    // Multi-byte UTF-8 characters to verify char-boundary safety.
    let huge = "🦀".repeat(1000);
    let mut data = EventData {
        tool_output: Some(huge.clone()),
        content: Some("a".repeat(512)),
        last_prompt: Some("b".repeat(512)),
        question: Some("c".repeat(512)),
        delta: Some("d".repeat(512)),
        file_modification: Some(FileModification {
            action: "EDIT".into(),
            file_path: "src/lib.rs".into(),
            previous_path: String::new(),
            content: Some("x".repeat(512)),
            hunks: vec![
                DiffHunk {
                    header: "@@ -1,2 +1,2 @@".into(),
                    lines: vec![
                        DiffLine {
                            line_type: "add".into(),
                            old_line_number: None,
                            new_line_number: Some(1),
                            content: "z".repeat(200),
                        },
                        DiffLine {
                            line_type: "add".into(),
                            old_line_number: None,
                            new_line_number: Some(2),
                            content: "y".repeat(200),
                        },
                    ],
                },
                DiffHunk {
                    header: "@@ -10,1 +10,1 @@".into(),
                    lines: vec![DiffLine {
                        line_type: "add".into(),
                        old_line_number: None,
                        new_line_number: Some(10),
                        content: "w".repeat(100),
                    }],
                },
            ],
        }),
        tool_input: Some(
            json!({
                "command": "echo hi",
                "big": "q".repeat(512),
                "many": vec!["item"; 200]
            })
            .as_object()
            .unwrap()
            .clone(),
        ),
        native: Some(json!({ "blob": vec!["row"; 200] })),
        ..Default::default()
    };

    let stats = sanitize_event_data_with_limit(&mut data, 256);
    assert!(stats.fields_truncated >= 7);
    assert!(stats.bytes_truncated > 0);
    assert!(data.tool_output.as_ref().unwrap().len() <= 256);
    assert!(
        data.tool_output
            .as_ref()
            .unwrap()
            .contains("[truncated: original 4000 bytes]")
    );
    assert!(data.content.as_ref().unwrap().len() <= 256);
    assert!(data.last_prompt.as_ref().unwrap().len() <= 256);
    assert!(data.question.as_ref().unwrap().len() <= 256);
    assert!(data.delta.as_ref().unwrap().len() <= 256);
    assert!(
        data.file_modification
            .as_ref()
            .unwrap()
            .content
            .as_ref()
            .unwrap()
            .len()
            <= 256
    );
    assert_eq!(data.file_modification.as_ref().unwrap().hunks.len(), 1);
    assert_eq!(data.tool_input.as_ref().unwrap()["_truncated"], true);
    assert_eq!(data.native.as_ref().unwrap()["_truncated"], true);

    // Default limit is 256 KiB.
    assert_eq!(MAX_TEXT_FIELD_BYTES, 256 * 1024);
    let mut below = "a".repeat(MAX_TEXT_FIELD_BYTES);
    let mut s = SanitizeStats::default();
    truncate_text(&mut below, MAX_TEXT_FIELD_BYTES, &mut s);
    assert!(!s.is_modified());
}

#[test]
fn raw_json_sanitization_preserves_legacy_keys_and_strips_images() {
    let b64 = STANDARD.encode(b"legacy-image-bytes-for-db-compact");
    let raw = json!({
        "pid": 42,
        "harness": "codex",
        "images": [
            {"mediaType": "image/png", "data": b64},
            {"url": format!("data:image/jpeg;base64,{b64}")}
        ],
        "toolOutput": format!("prefix data:image/png;base64,{b64} suffix"),
        "content": "z".repeat(400),
        "native": {"attachments": [{"id": "att-1"}]}
    })
    .to_string();

    let (cleaned, stats) = sanitize_json_str_with_limit(&raw, 200).unwrap();
    assert_eq!(stats.images_stripped, 3);
    assert_eq!(stats.fields_truncated, 1);

    let parsed: serde_json::Value = serde_json::from_str(&cleaned).unwrap();
    assert_eq!(parsed["pid"], 42);
    assert_eq!(parsed["harness"], "codex");
    assert!(parsed["images"][0].get("data").is_none());
    assert!(parsed["images"][1].get("url").is_none());
    assert_eq!(parsed["images"][1]["mediaType"], "image/jpeg");
    assert_eq!(parsed["native"]["attachments"][0]["id"], "att-1");
    assert_eq!(
        parsed["native"]["strippedImages"].as_array().unwrap().len(),
        2
    );
    assert!(
        parsed["toolOutput"]
            .as_str()
            .unwrap()
            .contains("[image stripped: image/png,")
    );
    assert!(parsed["content"].as_str().unwrap().len() <= 200);

    // Unmodified raw JSON passes through verbatim without churn.
    let small = r#"{"content":"hello"}"#;
    let (same, no_change) = sanitize_json_str(small).unwrap();
    assert_eq!(same, small);
    assert!(!no_change.is_modified());

    // Empty string returns empty cleanly.
    let (empty, empty_stats) = sanitize_json_str("").unwrap();
    assert!(empty.is_empty());
    assert!(!empty_stats.is_modified());
}

#[test]
fn scrub_data_uris_ignores_non_base64_and_tiny_placeholders() {
    let mut text = "see data:image/png;base64,... and data:image/svg+xml,<svg/>".to_owned();
    let mut stats = SanitizeStats::default();
    scrub_data_uris(&mut text, &mut stats);
    assert!(!stats.is_modified());
    assert!(text.contains("data:image/png;base64,..."));
}

#[test]
fn covers_edge_cases_merge_wrapped_or_invalid_base64_non_object_native_and_file_mod_json() {
    // SanitizeStats::merge
    let mut total = SanitizeStats::default();
    total.merge(SanitizeStats {
        images_stripped: 2,
        image_bytes_removed: 100,
        fields_truncated: 1,
        bytes_truncated: 50,
    });
    total.merge(SanitizeStats {
        images_stripped: 1,
        image_bytes_removed: 20,
        fields_truncated: 3,
        bytes_truncated: 10,
    });
    assert_eq!(total.images_stripped, 3);
    assert_eq!(total.image_bytes_removed, 120);
    assert_eq!(total.fields_truncated, 4);
    assert_eq!(total.bytes_truncated, 60);

    // Non-object native value gets wrapped when strippedImages are attached; wrapped & invalid base64 handled.
    let mut data = EventData {
        native: Some(json!(["existing"])),
        images: vec![
            Image {
                media_type: "image/png".into(),
                data: "q6ur\nq6ur\r\nq6ur\tq6ur".into(),
                ..Default::default()
            },
            Image {
                media_type: "image/png".into(),
                data: "%%%not-valid-base64%%%".into(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let stats = sanitize_event_data(&mut data);
    assert_eq!(stats.images_stripped, 2);
    let native = data.native.as_ref().unwrap();
    assert_eq!(native["value"], json!(["existing"]));
    assert_eq!(native["strippedImages"].as_array().unwrap().len(), 2);

    // Appending strippedImages to existing strippedImages array.
    let mut existing = EventData {
        native: Some(json!({"strippedImages": [{"index": 99}]})),
        images: vec![Image {
            media_type: "image/png".into(),
            data: "q6urq6urq6urq6ur".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    sanitize_event_data(&mut existing);
    assert_eq!(
        existing.native.as_ref().unwrap()["strippedImages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );

    // Raw JSON with non-object root, fileModification, and non-object toolInput.
    let non_obj = json!(["x".repeat(400)]).to_string();
    let (cleaned_arr, arr_stats) = sanitize_json_str_with_limit(&non_obj, 180).unwrap();
    assert!(arr_stats.fields_truncated >= 1);
    assert!(cleaned_arr.contains("\"_truncated\":true"));

    let with_mod = json!({
        "fileModification": {
            "action": "WRITE",
            "filePath": "a.rs",
            "content": "m".repeat(400),
            "hunks": []
        },
        "toolInput": ["k".repeat(400)],
        "extraObj": {"nested": "n".repeat(400)}
    })
    .to_string();
    let (cleaned_mod, mod_stats) = sanitize_json_str_with_limit(&with_mod, 180).unwrap();
    assert!(mod_stats.fields_truncated >= 3);
    let parsed: serde_json::Value = serde_json::from_str(&cleaned_mod).unwrap();
    assert!(
        parsed["fileModification"]["content"]
            .as_str()
            .unwrap()
            .len()
            <= 180
    );
}
