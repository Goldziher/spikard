//! Multipart form-data parsing

use super::urlencoded::FormValues;
use crate::error::Error;
use bytes::{Bytes, BytesMut};
use serde_json::json;
use spikard_core::{MultipartConfig, ProblemCode};

/// The value of each limit that neither the server nor the route sets.
const DEFAULTS: MultipartConfig = MultipartConfig {
    max_parts: Some(100),
    max_part_size: Some(10 * 1024 * 1024),
    max_field_size: Some(1024 * 1024),
    max_filename_length: Some(255),
};

/// The multipart limits of the default server configuration.
///
/// `MultipartConfig::default()` has no values, because `None` on a route means that the route inherits.
// ~keep The name matters: alef reads a `…::default()` initializer as a nested default. It refuses to generate a
// field whose default is a path to a const, and makes the field required in C# and Kotlin when the default is a
// nested struct literal.
pub(crate) const fn default() -> MultipartConfig {
    DEFAULTS
}

/// The limits in effect for one route. `None` means that there is no limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MultipartLimits {
    /// Maximum size in bytes of the whole body
    pub max_body_size: Option<usize>,
    max_parts: Option<u64>,
    max_part_size: Option<u64>,
    max_field_size: Option<u64>,
    max_filename_length: Option<u64>,
}

impl MultipartLimits {
    /// Combine the settings of the server and of a route. For each limit the route wins, then the
    /// server, then the documented default; 0 turns the limit off. `max_body_size` is the body limit in
    /// effect for the route.
    pub(crate) fn resolve(
        server: &MultipartConfig,
        route: Option<&MultipartConfig>,
        max_body_size: Option<usize>,
    ) -> Self {
        let limit = |read: fn(&MultipartConfig) -> Option<u64>| {
            route
                .and_then(read)
                .or_else(|| read(server))
                .or_else(|| read(&DEFAULTS))
                .filter(|limit| *limit != 0)
        };

        Self {
            max_body_size,
            max_parts: limit(|config| config.max_parts.map(u64::from)),
            max_part_size: limit(|config| config.max_part_size),
            max_field_size: limit(|config| config.max_field_size),
            max_filename_length: limit(|config| config.max_filename_length.map(u64::from)),
        }
    }

    pub(crate) fn check_body_size(&self, size: usize) -> Result<(), Error> {
        match self.max_body_size {
            Some(limit) if size > limit => Err(Error::PayloadTooLarge { limit }),
            _ => Ok(()),
        }
    }

    fn check_part_count(&self, parts: u64) -> Result<(), Error> {
        match self.max_parts {
            Some(limit) if parts > limit => Err(rejected(
                ProblemCode::MultipartTooManyParts,
                format!("The body has more than {limit} parts"),
            )),
            _ => Ok(()),
        }
    }

    fn check_filename(&self, filename: &str) -> Result<(), Error> {
        match self.max_filename_length {
            Some(limit) if filename.len() as u64 > limit => Err(rejected(
                ProblemCode::MultipartFilenameTooLong,
                format!("A filename is longer than {limit} bytes"),
            )),
            _ => Ok(()),
        }
    }

    fn check_size(&self, size: u64, is_file: bool) -> Result<(), Error> {
        let (limit, code, subject) = if is_file {
            (self.max_part_size, ProblemCode::MultipartPartTooLarge, "file")
        } else {
            (self.max_field_size, ProblemCode::MultipartFieldTooLarge, "text field")
        };
        match limit {
            Some(limit) if size > limit => Err(rejected(code, format!("A {subject} is larger than {limit} bytes"))),
            _ => Ok(()),
        }
    }
}

impl Default for MultipartLimits {
    fn default() -> Self {
        Self::resolve(&DEFAULTS, None, None)
    }
}

fn rejected(code: ProblemCode, detail: String) -> Error {
    Error::Rejected {
        code,
        detail: Some(detail),
        retry_after: None,
    }
}

fn malformed(error: impl std::fmt::Display) -> Error {
    Error::MalformedBody {
        detail: format!("Invalid multipart body: {error}"),
    }
}

/// One part of a multipart body.
#[derive(Debug)]
pub(crate) struct Part {
    pub name: Option<String>,
    /// Set when the part is a file
    pub filename: Option<String>,
    pub content_type: Option<mime::Mime>,
    pub data: Bytes,
}

/// Split a multipart body into its parts.
///
/// The size of the whole body is checked first. The other limits are checked as the body is read, so a body
/// that exceeds one is rejected at the first part that does.
pub(crate) async fn read_parts(body: Bytes, boundary: String, limits: &MultipartLimits) -> Result<Vec<Part>, Error> {
    limits.check_body_size(body.len())?;

    let stream = futures::stream::once(async move { Ok::<_, std::convert::Infallible>(body) });
    let mut multipart = multer::Multipart::new(stream, boundary);
    let mut parts = Vec::new();

    while let Some(mut field) = multipart.next_field().await.map_err(malformed)? {
        limits.check_part_count(parts.len() as u64 + 1)?;
        let filename = field.file_name().map(str::to_string);
        if let Some(filename) = &filename {
            limits.check_filename(filename)?;
        }

        let mut data = BytesMut::new();
        while let Some(chunk) = field.chunk().await.map_err(malformed)? {
            limits.check_size(data.len() as u64 + chunk.len() as u64, filename.is_some())?;
            data.extend_from_slice(&chunk);
        }

        parts.push(Part {
            name: field.name().map(str::to_string),
            filename,
            content_type: field.content_type().cloned(),
            data: data.freeze(),
        });
    }

    Ok(parts)
}

/// Decode a text field with the charset that its content type declares, or as UTF-8.
fn decode_text(part: &Part) -> String {
    let encoding = part
        .content_type
        .as_ref()
        .and_then(|content_type| content_type.get_param(mime::CHARSET))
        .and_then(|charset| encoding_rs::Encoding::for_label(charset.as_str().as_bytes()))
        .unwrap_or(encoding_rs::UTF_8);
    encoding.decode(&part.data).0.into_owned()
}

/// Build the JSON object that represents one uploaded file.
///
/// `content` is the file as text when it is valid UTF-8. Otherwise it is base64 and
/// `content_encoding` is `"base64"`, so a consumer can always recover the original bytes.
pub fn file_part_to_json(filename: &str, content_type: &str, data: &[u8]) -> serde_json::Value {
    use base64::{Engine as _, engine::general_purpose::STANDARD};

    let size = data.len();
    match std::str::from_utf8(data) {
        Ok(text) => json!({
            "filename": filename,
            "size": size,
            "content": text,
            "content_type": content_type
        }),
        Err(_) => json!({
            "filename": filename,
            "size": size,
            "content": STANDARD.encode(data),
            "content_type": content_type,
            "content_encoding": "base64"
        }),
    }
}

/// Parse multipart/form-data to JSON, with [`FormValues::Typed`]
///
/// This handles:
/// - File uploads → {"filename": "...", "size": N, "content": "...", "content_type": "..."}
/// - Form fields → plain string values
/// - Mixed files and data → combined in single JSON object
/// - Files that are not valid UTF-8 → base64 content plus `"content_encoding": "base64"`
/// - Multiple values with same field name → aggregated into arrays
///
/// # Errors
///
/// Returns [`Error::MalformedBody`] when the body or its boundary is malformed, and
/// [`Error::PayloadTooLarge`] or [`Error::Rejected`] when the body exceeds one of the limits.
pub(crate) async fn parse_multipart_to_json(
    body: Bytes,
    content_type: &str,
    limits: &MultipartLimits,
) -> Result<serde_json::Value, Error> {
    parse_multipart(body, content_type, limits, FormValues::Typed).await
}

/// Parse multipart/form-data to JSON. See [`parse_multipart_to_json`].
///
/// With [`FormValues::Typed`] a text field that holds a JSON object or array becomes that value.
pub(crate) async fn parse_multipart(
    body: Bytes,
    content_type: &str,
    limits: &MultipartLimits,
    values: FormValues,
) -> Result<serde_json::Value, Error> {
    use rustc_hash::FxHashMap;

    let boundary = multer::parse_boundary(content_type).map_err(malformed)?;
    let mut field_values: FxHashMap<String, Vec<serde_json::Value>> = FxHashMap::default();

    for part in read_parts(body, boundary, limits).await? {
        let field_value = if let Some(filename) = &part.filename {
            let content_type = part
                .content_type
                .as_ref()
                .map_or("application/octet-stream", |content_type| content_type.as_ref());
            file_part_to_json(filename, content_type, &part.data)
        } else {
            let value = decode_text(&part);

            let is_json_like =
                (value.starts_with('[') && value.ends_with(']')) || (value.starts_with('{') && value.ends_with('}'));
            if values == FormValues::Typed && is_json_like {
                if let Ok(parsed_json) = serde_json::from_str::<serde_json::Value>(&value) {
                    parsed_json
                } else {
                    json!(value)
                }
            } else {
                json!(value)
            }
        };

        let name = part.name.ok_or_else(|| malformed("a part has no name"))?;
        field_values.entry(name).or_default().push(field_value);
    }

    let result: serde_json::Map<String, serde_json::Value> = field_values
        .into_iter()
        .map(|(key, mut values)| {
            if values.len() == 1 {
                let val = values.pop().unwrap_or(serde_json::Value::Null);
                (key, val)
            } else {
                (key, serde_json::Value::Array(values))
            }
        })
        .collect();

    Ok(json!(result))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Parse the body of a request with the default limits.
    async fn parse(request: axum::http::Request<axum::body::Body>) -> Result<serde_json::Value, Error> {
        let (head, body) = request.into_parts();
        let body = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let content_type = head.headers["content-type"].to_str().unwrap();
        parse_multipart_to_json(body, content_type, &MultipartLimits::default()).await
    }

    /// Helper function to create a multipart boundary string
    fn create_multipart_body(boundary: &str, parts: Vec<String>) -> Vec<u8> {
        let mut body = Vec::new();
        for part in parts {
            body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
            body.extend_from_slice(part.as_bytes());
            body.extend_from_slice(b"\r\n");
        }
        body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());
        body
    }

    /// Decode the base64 `content` of a file object.
    fn decoded_content(file: &serde_json::Value) -> Vec<u8> {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        STANDARD.decode(file["content"].as_str().unwrap()).unwrap()
    }

    #[tokio::test]
    async fn test_single_file_upload() {
        let boundary = "boundary123";
        let file_content = "Hello, World!";
        let parts = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"test.txt\"\r\nContent-Type: text/plain\r\n\r\nHello, World!".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        assert!(result.is_object());
        let obj = result.as_object().unwrap();
        assert!(obj.contains_key("file"));

        let file_obj = &obj["file"];
        assert_eq!(file_obj["filename"], "test.txt");
        assert_eq!(file_obj["size"], 13);
        assert_eq!(file_obj["content"], file_content);
        assert_eq!(file_obj["content_type"], "text/plain");
        assert!(file_obj.get("content_encoding").is_none());
    }

    #[tokio::test]
    async fn test_multiple_files() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"file1\"; filename=\"file1.txt\"\r\nContent-Type: text/plain\r\n\r\nContent 1".to_string(),
            "Content-Disposition: form-data; name=\"file2\"; filename=\"file2.txt\"\r\nContent-Type: text/plain\r\n\r\nContent 2".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert!(obj.contains_key("file1"));
        assert!(obj.contains_key("file2"));
        assert_eq!(obj["file1"]["filename"], "file1.txt");
        assert_eq!(obj["file2"]["filename"], "file2.txt");
    }

    #[tokio::test]
    async fn test_mixed_form_data_and_files() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"username\"\r\n\r\njohn_doe".to_string(),
            "Content-Disposition: form-data; name=\"avatar\"; filename=\"avatar.png\"\r\nContent-Type: image/png\r\n\r\nPNG_BINARY_DATA".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["username"], "john_doe");
        assert_eq!(obj["avatar"]["filename"], "avatar.png");
        assert_eq!(obj["avatar"]["content_type"], "image/png");
    }

    #[tokio::test]
    async fn test_content_type_validation() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"data\"; filename=\"data.json\"\r\nContent-Type: application/json\r\n\r\n{}".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["data"]["content_type"], "application/json");
    }

    #[tokio::test]
    async fn test_text_file_handling() {
        let boundary = "boundary123";
        let text_content = "This is a plain text file\nwith multiple lines";
        let parts = vec![
            "Content-Disposition: form-data; name=\"document\"; filename=\"document.txt\"\r\nContent-Type: text/plain\r\n\r\nThis is a plain text file\nwith multiple lines".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["document"]["content"], text_content);
        assert!(obj["document"]["content"].is_string());
    }

    #[tokio::test]
    async fn test_binary_file_handling() {
        let boundary = "boundary123";
        let binary_data: Vec<u8> = vec![0xFF; 1024 * 1024 + 1];
        let mut body = Vec::new();
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"binary\"; filename=\"binary.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&binary_data);
        body.extend_from_slice(format!("\r\n--{}--\r\n", boundary).as_bytes());

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["binary"]["size"], 1_048_577);
        assert_eq!(obj["binary"]["content_encoding"], "base64");
        assert_eq!(decoded_content(&obj["binary"]), binary_data);
    }

    #[tokio::test]
    async fn test_json_field_parsing() {
        let boundary = "boundary123";
        let json_value = r#"{"key":"value","nested":{"inner":"data"}}"#;
        let parts = vec![format!(
            "Content-Disposition: form-data; name=\"metadata\"\r\n\r\n{}",
            json_value
        )];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        let metadata = &obj["metadata"];
        assert!(metadata.is_object());
        assert_eq!(metadata["key"], "value");
        assert_eq!(metadata["nested"]["inner"], "data");
    }

    #[tokio::test]
    async fn test_multiple_values_same_name() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"tags\"\r\n\r\nrust".to_string(),
            "Content-Disposition: form-data; name=\"tags\"\r\n\r\nweb".to_string(),
            "Content-Disposition: form-data; name=\"tags\"\r\n\r\nserver".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        let tags = &obj["tags"];
        assert!(tags.is_array());
        let tags_array = tags.as_array().unwrap();
        assert_eq!(tags_array.len(), 3);
        assert_eq!(tags_array[0], "rust");
        assert_eq!(tags_array[1], "web");
        assert_eq!(tags_array[2], "server");
    }

    #[tokio::test]
    async fn test_empty_field() {
        let boundary = "boundary123";
        let parts = vec!["Content-Disposition: form-data; name=\"empty_field\"\r\n\r\n".to_string()];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["empty_field"], "");
    }

    #[tokio::test]
    async fn test_default_content_type_when_missing() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"no_type.bin\"\r\n\r\nbinary content".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["file"]["content_type"], "application/octet-stream");
    }

    #[tokio::test]
    async fn test_json_array_field_parsing() {
        let boundary = "boundary123";
        let json_array = r#"[1,2,3,4,5]"#;
        let parts = vec![format!(
            "Content-Disposition: form-data; name=\"numbers\"\r\n\r\n{}",
            json_array
        )];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        let numbers = &obj["numbers"];
        assert!(numbers.is_array());
        assert_eq!(numbers[0], 1);
        assert_eq!(numbers[4], 5);
    }

    #[tokio::test]
    async fn test_mixed_json_and_text_files() {
        let boundary = "boundary123";
        let parts = vec![
            "Content-Disposition: form-data; name=\"config\"; filename=\"config.json\"\r\nContent-Type: application/json\r\n\r\n{\"enabled\":true}".to_string(),
            "Content-Disposition: form-data; name=\"readme\"; filename=\"README.txt\"\r\nContent-Type: text/plain\r\n\r\nThis is a readme".to_string(),
        ];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["config"]["content_type"], "application/json");
        assert_eq!(obj["readme"]["content_type"], "text/plain");
        assert!(obj["config"]["content"].is_string());
    }

    #[tokio::test]
    async fn test_file_size_calculation() {
        let boundary = "boundary123";
        let file_content = "Exact size test";
        let expected_size = file_content.len();
        let parts = vec![format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"size.txt\"\r\nContent-Type: text/plain\r\n\r\n{}",
            file_content
        )];
        let body = create_multipart_body(boundary, parts);

        let request = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result = parse(request).await.unwrap();

        let obj = result.as_object().unwrap();
        assert_eq!(obj["file"]["size"], expected_size);
    }

    #[tokio::test]
    async fn test_boundary_with_special_characters() {
        let boundary: &str = "boundary-with-dashes_and_underscores.123";
        let parts: Vec<String> = vec!["Content-Disposition: form-data; name=\"field\"\r\n\r\nvalue".to_string()];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert_eq!(obj["field"], "value");
    }

    #[tokio::test]
    async fn test_boundary_parsing_with_crlf() {
        let boundary: &str = "boundary123";
        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"field\"\r\n");
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(b"value");
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert!(obj.contains_key("field"));
        assert_eq!(obj["field"], "value");
    }

    #[tokio::test]
    async fn test_file_upload_with_no_content_type_header() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"nocontenttype.bin\"\r\n\r\nbinary_content_here"
                .to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let file_obj: &serde_json::Value = &obj["file"];

        assert_eq!(file_obj["content_type"], "application/octet-stream");
        assert_eq!(file_obj["filename"], "nocontenttype.bin");
    }

    #[tokio::test]
    async fn test_empty_file_upload() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"emptyfile\"; filename=\"empty.txt\"\r\nContent-Type: text/plain\r\n\r\n".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let file_obj: &serde_json::Value = &obj["emptyfile"];

        assert_eq!(file_obj["size"], 0);
        assert_eq!(file_obj["content"], "");
    }

    #[tokio::test]
    async fn test_very_large_field_name() {
        let boundary: &str = "boundary123";
        let long_field_name: String = "field_".repeat(100);
        let parts: Vec<String> = vec![format!(
            "Content-Disposition: form-data; name=\"{}\"\r\n\r\nvalue",
            long_field_name
        )];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert!(obj.contains_key(&long_field_name));
        assert_eq!(obj[&long_field_name], "value");
    }

    #[tokio::test]
    async fn test_very_large_field_value() {
        let boundary: &str = "boundary123";
        let large_value: String = "x".repeat(10_000);
        let parts: Vec<String> = vec![format!(
            "Content-Disposition: form-data; name=\"large\"\r\n\r\n{}",
            large_value
        )];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let retrieved_value: &str = obj["large"].as_str().unwrap();
        assert_eq!(retrieved_value.len(), 10_000);
    }

    #[tokio::test]
    async fn test_multiple_files_same_name() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"document\"; filename=\"doc1.txt\"\r\nContent-Type: text/plain\r\n\r\nContent 1".to_string(),
            "Content-Disposition: form-data; name=\"document\"; filename=\"doc2.txt\"\r\nContent-Type: text/plain\r\n\r\nContent 2".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let docs: &serde_json::Value = &obj["document"];
        assert!(docs.is_array());

        let docs_array: &Vec<serde_json::Value> = docs.as_array().unwrap();
        assert_eq!(docs_array.len(), 2);
        assert_eq!(docs_array[0]["filename"], "doc1.txt");
        assert_eq!(docs_array[1]["filename"], "doc2.txt");
    }

    #[tokio::test]
    async fn test_unicode_in_filename() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"файл_文件_🎯.txt\"\r\nContent-Type: text/plain\r\n\r\nUnicode content".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let filename: &str = obj["file"]["filename"].as_str().unwrap();
        assert!(filename.contains("файл"));
        assert!(filename.contains("文件"));
    }

    #[tokio::test]
    async fn test_file_with_crlf_in_content() {
        let boundary: &str = "boundary123";
        let content_with_crlf: &str = "Line 1\r\nLine 2\r\nLine 3";
        let parts: Vec<String> = vec![format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"crlf.txt\"\r\nContent-Type: text/plain\r\n\r\n{}",
            content_with_crlf
        )];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let retrieved_content: &str = obj["file"]["content"].as_str().unwrap();
        assert!(retrieved_content.contains("Line 1"));
        assert!(retrieved_content.contains("Line 2"));
    }

    #[tokio::test]
    async fn test_boundary_on_line_boundary() {
        let boundary: &str = "boundary";
        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"field1\"\r\n\r\nvalue1\r\n");
        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"field2\"\r\n\r\nvalue2\r\n");
        body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert_eq!(obj["field1"], "value1");
        assert_eq!(obj["field2"], "value2");
    }

    #[tokio::test]
    async fn test_content_type_with_charset_parameter() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"utf8.txt\"\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nUTF-8 content".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let content_type: &str = obj["file"]["content_type"].as_str().unwrap();
        assert!(content_type.contains("text/plain"));
    }

    #[tokio::test]
    async fn test_null_bytes_in_binary_file() {
        let boundary: &str = "boundary123";
        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"binary\"; filename=\"nullbytes.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&[0x00, 0x01, 0x02, 0xFF, 0xFE, 0xFD]);
        body.extend_from_slice(b"\r\n");
        body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let file_obj: &serde_json::Value = &obj["binary"];
        assert_eq!(file_obj["size"], 6);
        assert_eq!(file_obj["content_encoding"], "base64");
        assert_eq!(decoded_content(file_obj), [0x00, 0x01, 0x02, 0xFF, 0xFE, 0xFD]);
    }

    #[tokio::test]
    async fn test_form_field_with_malformed_json_stays_string() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> =
            vec!["Content-Disposition: form-data; name=\"malformed\"\r\n\r\n{invalid json}".to_string()];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert!(obj["malformed"].is_string());
        assert_eq!(obj["malformed"], "{invalid json}");
    }

    #[tokio::test]
    async fn test_multiple_files_different_sizes_around_threshold() {
        let boundary: &str = "boundary123";
        let small_content: Vec<u8> = "small".repeat(100).into_bytes();
        let large_content: Vec<u8> = vec![0x42; 1024 * 1024 + 1];

        let mut body: Vec<u8> = Vec::new();

        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"small\"; filename=\"small.txt\"\r\nContent-Type: text/plain\r\n\r\n");
        body.extend_from_slice(&small_content);
        body.extend_from_slice(b"\r\n");

        body.extend_from_slice(format!("--{}\r\n", boundary).as_bytes());
        body.extend_from_slice(b"Content-Disposition: form-data; name=\"large\"; filename=\"large.bin\"\r\nContent-Type: application/octet-stream\r\n\r\n");
        body.extend_from_slice(&large_content);
        body.extend_from_slice(b"\r\n");

        body.extend_from_slice(format!("--{}--\r\n", boundary).as_bytes());

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();

        assert!(obj.contains_key("small"));
        assert!(obj["small"]["content"].is_string());
        let small_str = obj["small"]["content"].as_str().unwrap();
        assert_eq!(small_str.len(), 500);

        assert!(obj.contains_key("large"));
        let large_content_str = obj["large"]["content"].as_str().unwrap();
        assert_eq!(large_content_str.as_bytes(), large_content);
    }

    #[tokio::test]
    async fn test_header_case_insensitivity() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> =
            vec!["content-disposition: form-data; name=\"field\"\r\nContent-TYPE: text/plain\r\n\r\nvalue".to_string()];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert_eq!(obj["field"], "value");
    }

    #[tokio::test]
    async fn test_field_value_containing_boundary_string() {
        let boundary: &str = "boundary123";
        let value_with_boundary: &str = "This contains --boundary123 but is not a real boundary";
        let parts: Vec<String> = vec![format!(
            "Content-Disposition: form-data; name=\"field\"\r\n\r\n{}",
            value_with_boundary
        )];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert_eq!(obj["field"], value_with_boundary);
    }

    #[tokio::test]
    async fn test_json_object_and_array_aggregation_with_files() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"config\"\r\n\r\n{\"debug\":true}".to_string(),
            "Content-Disposition: form-data; name=\"file\"; filename=\"data.txt\"\r\nContent-Type: text/plain\r\n\r\nfile content".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert!(obj["config"].is_object());
        assert!(obj["file"].is_object());
        assert_eq!(obj["file"]["filename"], "data.txt");
    }

    #[tokio::test]
    async fn test_consecutive_empty_fields() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"field1\"\r\n\r\n".to_string(),
            "Content-Disposition: form-data; name=\"field2\"\r\n\r\n".to_string(),
            "Content-Disposition: form-data; name=\"field3\"\r\n\r\nactual_value".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        assert_eq!(obj["field1"], "");
        assert_eq!(obj["field2"], "");
        assert_eq!(obj["field3"], "actual_value");
    }

    #[tokio::test]
    async fn test_filename_with_quotes_and_special_chars() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"file\"; filename=\"file[2024].txt\"\r\nContent-Type: text/plain\r\n\r\nContent".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let filename: &str = obj["file"]["filename"].as_str().unwrap();
        assert_eq!(filename, "file[2024].txt");
    }

    #[tokio::test]
    async fn test_text_like_content_type_variant_detection() {
        let boundary: &str = "boundary123";
        let parts: Vec<String> = vec![
            "Content-Disposition: form-data; name=\"html\"; filename=\"page.html\"\r\nContent-Type: text/html\r\n\r\n<html></html>".to_string(),
            "Content-Disposition: form-data; name=\"xml\"; filename=\"data.xml\"\r\nContent-Type: application/xml\r\n\r\n<data></data>".to_string(),
        ];
        let body: Vec<u8> = create_multipart_body(boundary, parts);

        let request: axum::http::Request<axum::body::Body> = axum::http::Request::builder()
            .method("POST")
            .header("content-type", format!("multipart/form-data; boundary={}", boundary))
            .body(axum::body::Body::from(body))
            .unwrap();

        let result: serde_json::Value = parse(request).await.unwrap();

        let obj: &serde_json::Map<String, serde_json::Value> = result.as_object().unwrap();
        let html_content: &str = obj["html"]["content"].as_str().unwrap();
        let xml_content: &str = obj["xml"]["content"].as_str().unwrap();

        assert_eq!(html_content, "<html></html>");
        assert_eq!(xml_content, "<data></data>");
    }

    #[test]
    fn should_take_each_limit_from_the_route_then_the_server_then_the_default() {
        let server = MultipartConfig {
            max_parts: Some(7),
            max_part_size: Some(700),
            ..MultipartConfig::default()
        };
        let route = MultipartConfig {
            max_parts: Some(3),
            max_filename_length: Some(0),
            ..MultipartConfig::default()
        };

        assert_eq!(
            MultipartLimits::resolve(&server, Some(&route), Some(4096)),
            MultipartLimits {
                max_body_size: Some(4096),
                max_parts: Some(3),
                max_part_size: Some(700),
                max_field_size: Some(1_048_576),
                max_filename_length: None,
            }
        );
    }

    #[test]
    fn should_have_the_documented_defaults() {
        assert_eq!(
            MultipartLimits::resolve(&MultipartConfig::default(), None, None),
            MultipartLimits {
                max_body_size: None,
                max_parts: Some(100),
                max_part_size: Some(10_485_760),
                max_field_size: Some(1_048_576),
                max_filename_length: Some(255),
            }
        );
    }

    #[tokio::test]
    async fn should_decode_a_text_field_with_its_declared_charset() {
        let mut body =
            b"--b\r\nContent-Disposition: form-data; name=\"city\"\r\nContent-Type: text/plain; charset=iso-8859-1\r\n\r\nK".to_vec();
        body.push(0xF6);
        body.extend_from_slice(b"ln\r\n--b--\r\n");
        let request = axum::http::Request::builder()
            .header("content-type", "multipart/form-data; boundary=b")
            .body(axum::body::Body::from(body))
            .unwrap();

        assert_eq!(parse(request).await.unwrap(), json!({ "city": "K\u{f6}ln" }));
    }

    #[tokio::test]
    async fn should_reject_a_part_without_a_name() {
        let body = create_multipart_body("b", vec!["Content-Disposition: form-data\r\n\r\nvalue".to_string()]);
        let request = axum::http::Request::builder()
            .header("content-type", "multipart/form-data; boundary=b")
            .body(axum::body::Body::from(body))
            .unwrap();

        assert!(matches!(parse(request).await, Err(Error::MalformedBody { .. })));
    }
}
