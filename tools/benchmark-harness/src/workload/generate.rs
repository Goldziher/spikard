//! Requests and expected responses built from the number of a request.

use std::collections::BTreeMap;

use bytes::Bytes;
use http::header::{AUTHORIZATION, CONTENT_TYPE};
use http::{HeaderMap, HeaderName, HeaderValue, Method, Uri};
use jsonwebtoken::{EncodingKey, Header};
use serde::Deserialize;
use serde_json::{Value, json};
use url::form_urlencoded;
use uuid::Uuid;

use super::{BodyTemplate, Case, FileTemplate, RequestTemplate, ResponseTemplate, Route, Variable};
use crate::{Error, template};

const BOUNDARY: &str = "spikard-benchmark-boundary-8f14e45fceea167a";
/// 2100-01-01, so that a token depends on the request number only.
const TOKEN_EXPIRY: u64 = 4_102_444_800;

/// A request that is ready to be sent.
#[derive(Debug, Clone)]
pub struct PreparedRequest {
    pub method: Method,
    pub target: Uri,
    pub headers: HeaderMap,
    pub body: Bytes,
}

/// The response a request must get.
#[derive(Debug, Clone)]
pub struct ExpectedResponse {
    pub status: u16,
    pub headers: BTreeMap<String, ExpectedHeader>,
    pub body: Option<ExpectedBody>,
}

/// What a response header must be.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedHeader {
    Equals(String),
    StartsWith(String),
}

/// What a response body must be.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExpectedBody {
    Text(String),
    Json(Value),
    Schema(Value),
}

impl<'suite> Case<'suite> {
    /// The request with this number. No two numbers give the same request.
    ///
    /// # Errors
    /// If the workload uses a variable it does not declare or the request is not valid HTTP.
    pub fn request(&self, sequence: u64) -> Result<PreparedRequest, Error> {
        self.build(&self.workload.request, sequence)
    }

    /// The response to the request with this number.
    ///
    /// # Errors
    /// If the workload uses a variable it does not declare.
    pub fn expected(&self, sequence: u64) -> Result<ExpectedResponse, Error> {
        self.expect(&self.workload.response, sequence)
    }

    /// The requests that are sent once before the load, by name.
    ///
    /// # Errors
    /// As for [`Case::request`].
    pub fn checks(&self, sequence: u64) -> Result<Vec<(&'suite str, PreparedRequest, ExpectedResponse)>, Error> {
        self.workload
            .checks
            .iter()
            .map(|check| {
                Ok((
                    check.name.as_str(),
                    self.build(&check.request, sequence)?,
                    self.expect(&check.response, sequence)?,
                ))
            })
            .collect()
    }

    fn build(&self, request: &RequestTemplate, sequence: u64) -> Result<PreparedRequest, Error> {
        let values = Values { case: self, sequence };
        let mut headers = HeaderMap::with_capacity(request.headers.len() + 1);
        for (name, value) in &request.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|error| self.invalid(&error))?;
            let mut value = HeaderValue::from_str(&values.render_text(value)?).map_err(|error| self.invalid(&error))?;
            value.set_sensitive(name == AUTHORIZATION);
            headers.insert(name, value);
        }

        let mut body = Bytes::new();
        if let Some(template) = &request.body {
            let (content_type, content) = values.body(template)?;
            headers.insert(CONTENT_TYPE, content_type);
            body = content;
        }

        Ok(PreparedRequest {
            method: self
                .route
                .method
                .parse::<Method>()
                .map_err(|error| self.invalid(&error))?,
            target: values
                .render_text(&request.target)?
                .parse::<Uri>()
                .map_err(|error| self.invalid(&error))?,
            headers,
            body,
        })
    }

    fn expect(&self, response: &ResponseTemplate, sequence: u64) -> Result<ExpectedResponse, Error> {
        let values = Values { case: self, sequence };
        let headers = response
            .headers
            .iter()
            .map(|(name, header)| {
                let header = match header {
                    ExpectedHeader::Equals(text) => ExpectedHeader::Equals(values.render_text(text)?),
                    ExpectedHeader::StartsWith(text) => ExpectedHeader::StartsWith(values.render_text(text)?),
                };
                Ok((name.clone(), header))
            })
            .collect::<Result<_, Error>>()?;
        let body = match &response.body {
            None => None,
            Some(ExpectedBody::Text(text)) => Some(ExpectedBody::Text(values.render_text(text)?)),
            Some(ExpectedBody::Json(value)) => Some(ExpectedBody::Json(values.render(value)?)),
            Some(ExpectedBody::Schema(schema)) => Some(ExpectedBody::Schema(schema.clone())),
        };
        Ok(ExpectedResponse {
            status: response.status,
            headers,
            body,
        })
    }

    fn invalid(&self, error: &dyn std::fmt::Display) -> Error {
        Error::Request {
            workload: self.workload.id.clone(),
            message: error.to_string(),
        }
    }
}

/// The values the placeholders of one request stand for.
struct Values<'case> {
    case: &'case Case<'case>,
    sequence: u64,
}

impl Values<'_> {
    fn render(&self, value: &Value) -> Result<Value, Error> {
        Ok(template::render(value, &|name| self.lookup(name))?)
    }

    fn render_text(&self, text: &str) -> Result<String, Error> {
        Ok(template::render_text(text, &|name| self.lookup(name))?)
    }

    fn lookup(&self, name: &str) -> Option<Value> {
        match name {
            "n" => Some(json!(self.sequence)),
            "uuid" => Some(json!(request_uuid(self.sequence).to_string())),
            _ => match self.case.workload.variables.get(name)? {
                Variable::Items { min_bytes } => Some(items(self.sequence, *min_bytes)),
                Variable::Jwt => token(self.case.route, self.sequence).map(Value::String),
                Variable::Bytes { .. } => None,
            },
        }
    }

    fn bytes(&self, name: &str) -> Result<Vec<u8>, Error> {
        match self.case.workload.variables.get(name) {
            Some(Variable::Bytes { length }) => Ok(binary(self.sequence, *length)),
            _ => Err(self.case.invalid(&format!("'{name}' is not a bytes variable"))),
        }
    }

    fn body(&self, template: &BodyTemplate) -> Result<(HeaderValue, Bytes), Error> {
        match template {
            BodyTemplate::Json(value) => Ok((
                HeaderValue::from_static("application/json"),
                serde_json::to_vec(&self.render(value)?)?.into(),
            )),
            BodyTemplate::Form(fields) => {
                let mut form = form_urlencoded::Serializer::new(String::new());
                for (name, value) in fields {
                    form.append_pair(name, &self.render_text(value)?);
                }
                Ok((
                    HeaderValue::from_static("application/x-www-form-urlencoded"),
                    form.finish().into(),
                ))
            }
            BodyTemplate::Multipart { fields, file } => {
                let content_type = HeaderValue::from_str(&format!("multipart/form-data; boundary={BOUNDARY}"))
                    .map_err(|error| self.case.invalid(&error))?;
                Ok((content_type, self.multipart(fields, file)?))
            }
            BodyTemplate::Bytes(name) => Ok((
                HeaderValue::from_static("application/octet-stream"),
                self.bytes(name)?.into(),
            )),
        }
    }

    fn multipart(&self, fields: &BTreeMap<String, String>, file: &FileTemplate) -> Result<Bytes, Error> {
        let mut body = Vec::new();
        for (name, value) in fields {
            let value = self.render_text(value)?;
            let part = format!("--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n");
            body.extend_from_slice(part.as_bytes());
        }
        let head = format!(
            "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",
            file.name,
            self.render_text(&file.filename)?,
            file.content_type
        );
        body.extend_from_slice(head.as_bytes());
        body.extend(self.bytes(&file.content)?);
        body.extend_from_slice(format!("\r\n--{BOUNDARY}--\r\n").as_bytes());
        Ok(body.into())
    }
}

/// `SplitMix64`: a different, reproducible sequence of numbers for each seed.
struct Random(u64);

impl Random {
    const fn draw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut value = self.0;
        value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    }
}

fn request_uuid(sequence: u64) -> Uuid {
    let mut random = Random(sequence);
    let bits = (u128::from(random.draw()) << 64) | u128::from(random.draw());
    uuid::Builder::from_random_bytes(bits.to_be_bytes()).into_uuid()
}

fn items(sequence: u64, min_bytes: usize) -> Value {
    let mut items = Vec::new();
    // The brackets, and a comma after each item but the last.
    let mut length = 1;
    while length < min_bytes {
        let index = items.len() + 1;
        let item = json!({
            "sku": format!("SKU-{sequence}-{index}"),
            "quantity": index,
            "price": 19.99,
            "in_stock": index % 2 == 0
        });
        length += item.to_string().len() + 1;
        items.push(item);
    }
    Value::Array(items)
}

/// Starts with the sequence number, which makes it unique. The first byte is therefore zero, and never
/// the `--` that spikard takes for the start of a multipart body.
fn binary(sequence: u64, length: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(length + size_of::<u64>());
    data.extend(sequence.to_be_bytes());
    let mut random = Random(sequence);
    while data.len() < length {
        data.extend(random.draw().to_be_bytes());
    }
    data.truncate(length);
    data
}

/// `None` if the route has no secret or it cannot be used.
fn token(route: &Route, sequence: u64) -> Option<String> {
    let key = EncodingKey::from_secret(route.jwt_auth.as_ref()?.secret.as_bytes()).ok()?;
    let claims = json!({ "sub": format!("user-{sequence}"), "exp": TOKEN_EXPIRY });
    jsonwebtoken::encode(&Header::default(), &claims, &key).ok()
}
