//! Reads what a tool call returned. All of it is untrusted: sizes are capped and nothing is
//! acted on beyond the few fields looked up here.

use anyhow::{Context, Result, ensure};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use rmcp::model::{CallToolResult, ContentBlock};
use serde_json::{Value, json};

/// The most text one reply may carry, structured content included.
pub const MAX_TEXT_BYTES: usize = 1024 * 1024;
/// The largest image accepted, decoded.
pub const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;

const PNG_MAGIC: &[u8] = b"\x89PNG\r\n\x1a\n";

/// The reply without its images.
pub struct Reply {
    pub is_error: bool,
    structured: Option<Value>,
    texts: Vec<String>,
}

impl Reply {
    pub fn new(result: &CallToolResult) -> Result<Self> {
        let texts: Vec<String> = result
            .content
            .iter()
            .filter_map(|block| match block {
                ContentBlock::Text(text) => Some(text.text.clone()),
                _ => None,
            })
            .collect();
        let structured = result.structured_content.clone();
        let size = texts.iter().map(String::len).sum::<usize>()
            + structured.as_ref().map_or(0, |v| v.to_string().len());
        // A server may send the same data twice, as structured content and as text.
        ensure!(
            size <= 2 * MAX_TEXT_BYTES
                && texts.iter().map(String::len).sum::<usize>() <= MAX_TEXT_BYTES,
            "the reply's text is larger than {MAX_TEXT_BYTES} bytes"
        );
        Ok(Self {
            is_error: result.is_error.unwrap_or(false),
            structured,
            texts,
        })
    }

    /// The line printed for a tool call.
    pub fn to_json(&self, tool: &str) -> Value {
        let mut line = json!({"tool": tool, "is_error": self.is_error});
        if let Some(structured) = &self.structured {
            line["result"] = structured.clone();
        }
        if !self.texts.is_empty() {
            line["text"] = json!(self.texts);
        }
        line
    }

    /// A field of the structured content, or of a text block that is a JSON object.
    pub fn field(&self, name: &str) -> Option<Value> {
        let found = |value: &Value| value.get(name).filter(|v| !v.is_null()).cloned();
        self.structured.as_ref().and_then(found).or_else(|| {
            self.texts
                .iter()
                .filter_map(|text| serde_json::from_str::<Value>(text).ok())
                .find_map(|value| found(&value))
        })
    }

    /// Whether a `status` reply says there is no running job.
    pub fn job_ended(&self) -> bool {
        let state = self.field("state");
        let state = state.as_ref().and_then(Value::as_str);
        state.is_some_and(|s| {
            ["ended", "idle", "none"]
                .iter()
                .any(|end| s.eq_ignore_ascii_case(end))
        }) || self.field("end_reason").is_some()
            || self.field("exit_code").is_some()
    }
}

/// The bytes of the reply's one PNG image.
pub fn png(result: &CallToolResult) -> Result<Vec<u8>> {
    let mut images = result.content.iter().filter_map(|block| match block {
        ContentBlock::Image(image) => Some(image),
        _ => None,
    });
    let image = images.next().context("the reply holds no image")?;
    ensure!(images.next().is_none(), "the reply holds several images");
    decode_png(&image.data, MAX_IMAGE_BYTES)
}

fn decode_png(data: &str, max: usize) -> Result<Vec<u8>> {
    // Checked before decoding, so an oversized image is never allocated a second time.
    ensure!(
        data.len() <= max.div_ceil(3) * 4,
        "the image is larger than {max} bytes"
    );
    let bytes = BASE64.decode(data).context("the image is not base64")?;
    ensure!(bytes.len() <= max, "the image is larger than {max} bytes");
    ensure!(bytes.starts_with(PNG_MAGIC), "the image is not a PNG");
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(value: Value) -> CallToolResult {
        serde_json::from_value(value).unwrap()
    }

    fn text(text: &str) -> CallToolResult {
        result(json!({"content": [{"type": "text", "text": text}]}))
    }

    #[test]
    fn text_cap() {
        assert!(Reply::new(&text(&"a".repeat(MAX_TEXT_BYTES))).is_ok());
        assert!(Reply::new(&text(&"a".repeat(MAX_TEXT_BYTES + 1))).is_err());
        let big = json!({"content": [], "structuredContent": "a".repeat(2 * MAX_TEXT_BYTES)});
        assert!(Reply::new(&result(big)).is_err());
    }

    #[test]
    fn image_cap_and_kind() {
        let mut bytes = PNG_MAGIC.to_vec();
        bytes.extend([0; 4]);
        let data = BASE64.encode(&bytes);
        assert_eq!(decode_png(&data, bytes.len()).unwrap(), bytes);
        assert!(decode_png(&data, bytes.len() - 1).is_err());
        assert!(decode_png(&data, 3).is_err());
        assert!(decode_png(&BASE64.encode(b"MZ"), 100).is_err());
        assert!(decode_png("!!!!", 100).is_err());

        let reply = result(json!({"content": [
            {"type": "image", "data": data, "mimeType": "image/png"},
        ]}));
        assert_eq!(png(&reply).unwrap(), bytes);
        assert!(png(&text("no image")).is_err());
    }

    #[test]
    fn fields_and_end() {
        let running = Reply::new(&text(r#"{"state":"running","exit_code":null}"#)).unwrap();
        assert!(!running.job_ended());
        for ended in [
            r#"{"state":"ended"}"#,
            r#"{"state":"idle"}"#,
            r#"{"state":"x","end_reason":"lease"}"#,
            r#"{"exit_code":0}"#,
        ] {
            assert!(Reply::new(&text(ended)).unwrap().job_ended(), "{ended}");
        }
        let structured = result(json!({"content": [], "structuredContent": {"sha256": "ab"}}));
        assert_eq!(
            Reply::new(&structured).unwrap().field("sha256"),
            Some(json!("ab"))
        );
    }
}
