/** The codes of the problem registry, the values of the `code` member of a problem document. */

"use strict";

const ProblemCode = Object.freeze({
  /** The request is malformed, for example its body is not valid JSON. */
  BadRequest: "bad_request",
  /** The `Content-Length` header does not match the size of the body. */
  ContentLengthMismatch: "content_length_mismatch",
  /** A file name in a multipart body is longer than the limit. */
  MultipartFilenameTooLong: "multipart_filename_too_long",
  /** The body is not a valid JSON-RPC 2.0 request. */
  JsonrpcInvalidRequest: "jsonrpc_invalid_request",
  /** The credentials are missing or invalid. */
  Unauthorized: "unauthorized",
  /** The caller is authenticated but not permitted to do this. */
  Forbidden: "forbidden",
  /** The `Origin` header is not in the list of allowed origins. */
  OriginNotAllowed: "origin_not_allowed",
  /** No route or resource matches the request. */
  NotFound: "not_found",
  /** No JSON-RPC method has the requested name. */
  JsonrpcMethodNotFound: "jsonrpc_method_not_found",
  /** The path exists but does not accept this HTTP method. */
  MethodNotAllowed: "method_not_allowed",
  /** The request was not received or answered within the time limit. */
  RequestTimeout: "request_timeout",
  /** The request conflicts with the current state of the resource. */
  Conflict: "conflict",
  /** The body is larger than the limit. */
  PayloadTooLarge: "payload_too_large",
  /** A multipart body has more parts than the limit. */
  MultipartTooManyParts: "multipart_too_many_parts",
  /** A file in a multipart body is larger than the limit. */
  MultipartPartTooLarge: "multipart_part_too_large",
  /** A text field in a multipart body is larger than the limit. */
  MultipartFieldTooLarge: "multipart_field_too_large",
  /** The route does not accept the content type of the body. */
  UnsupportedMediaType: "unsupported_media_type",
  /** The character set of the body is not supported. */
  UnsupportedCharset: "unsupported_charset",
  /** The request is well formed but does not match its schema; `errors` lists each failure. */
  ValidationError: "validation_error",
  /** Too many requests; the `Retry-After` header says when to try again. */
  RateLimited: "rate_limited",
  /** The request headers are larger than the limit. */
  HeadersTooLarge: "headers_too_large",
  /** The server failed to process the request. */
  InternalServerError: "internal_server_error",
  /** A dependency of the route could not be resolved. */
  DependencyError: "dependency_error",
  /** The server configuration does not allow the request to be processed. */
  ConfigurationError: "configuration_error",
  /** The response of the handler does not match its schema. */
  ResponseValidationFailed: "response_validation_failed",
  /** The server is not ready to process requests. */
  ServiceUnavailable: "service_unavailable",
  /** The server has reached its limit of open connections. */
  TooManyConnections: "too_many_connections",
  /** An upstream service did not answer in time; Spikard itself never sends this code. */
  GatewayTimeout: "gateway_timeout",
});

const problemCodeDetails = Object.freeze({
  bad_request: Object.freeze({
    status: 400,
    typeUri: "https://goldziher.github.io/spikard/errors/bad-request",
  }),
  content_length_mismatch: Object.freeze({
    status: 400,
    typeUri: "https://goldziher.github.io/spikard/errors/content-length-mismatch",
  }),
  multipart_filename_too_long: Object.freeze({
    status: 400,
    typeUri: "https://goldziher.github.io/spikard/errors/multipart-filename-too-long",
  }),
  jsonrpc_invalid_request: Object.freeze({
    status: 400,
    typeUri: "https://goldziher.github.io/spikard/errors/jsonrpc-invalid-request",
  }),
  unauthorized: Object.freeze({
    status: 401,
    typeUri: "https://goldziher.github.io/spikard/errors/unauthorized",
  }),
  forbidden: Object.freeze({
    status: 403,
    typeUri: "https://goldziher.github.io/spikard/errors/forbidden",
  }),
  origin_not_allowed: Object.freeze({
    status: 403,
    typeUri: "https://goldziher.github.io/spikard/errors/origin-not-allowed",
  }),
  not_found: Object.freeze({
    status: 404,
    typeUri: "https://goldziher.github.io/spikard/errors/not-found",
  }),
  jsonrpc_method_not_found: Object.freeze({
    status: 404,
    typeUri: "https://goldziher.github.io/spikard/errors/jsonrpc-method-not-found",
  }),
  method_not_allowed: Object.freeze({
    status: 405,
    typeUri: "https://goldziher.github.io/spikard/errors/method-not-allowed",
  }),
  request_timeout: Object.freeze({
    status: 408,
    typeUri: "https://goldziher.github.io/spikard/errors/request-timeout",
  }),
  conflict: Object.freeze({
    status: 409,
    typeUri: "https://goldziher.github.io/spikard/errors/conflict",
  }),
  payload_too_large: Object.freeze({
    status: 413,
    typeUri: "https://goldziher.github.io/spikard/errors/payload-too-large",
  }),
  multipart_too_many_parts: Object.freeze({
    status: 413,
    typeUri: "https://goldziher.github.io/spikard/errors/multipart-too-many-parts",
  }),
  multipart_part_too_large: Object.freeze({
    status: 413,
    typeUri: "https://goldziher.github.io/spikard/errors/multipart-part-too-large",
  }),
  multipart_field_too_large: Object.freeze({
    status: 413,
    typeUri: "https://goldziher.github.io/spikard/errors/multipart-field-too-large",
  }),
  unsupported_media_type: Object.freeze({
    status: 415,
    typeUri: "https://goldziher.github.io/spikard/errors/unsupported-media-type",
  }),
  unsupported_charset: Object.freeze({
    status: 415,
    typeUri: "https://goldziher.github.io/spikard/errors/unsupported-charset",
  }),
  validation_error: Object.freeze({
    status: 422,
    typeUri: "https://goldziher.github.io/spikard/errors/validation-error",
  }),
  rate_limited: Object.freeze({
    status: 429,
    typeUri: "https://goldziher.github.io/spikard/errors/rate-limited",
  }),
  headers_too_large: Object.freeze({
    status: 431,
    typeUri: "https://goldziher.github.io/spikard/errors/headers-too-large",
  }),
  internal_server_error: Object.freeze({
    status: 500,
    typeUri: "https://goldziher.github.io/spikard/errors/internal-server-error",
  }),
  dependency_error: Object.freeze({
    status: 500,
    typeUri: "https://goldziher.github.io/spikard/errors/dependency-error",
  }),
  configuration_error: Object.freeze({
    status: 500,
    typeUri: "https://goldziher.github.io/spikard/errors/configuration-error",
  }),
  response_validation_failed: Object.freeze({
    status: 500,
    typeUri: "https://goldziher.github.io/spikard/errors/response-validation-failed",
  }),
  service_unavailable: Object.freeze({
    status: 503,
    typeUri: "https://goldziher.github.io/spikard/errors/service-unavailable",
  }),
  too_many_connections: Object.freeze({
    status: 503,
    typeUri: "https://goldziher.github.io/spikard/errors/too-many-connections",
  }),
  gateway_timeout: Object.freeze({
    status: 504,
    typeUri: "https://goldziher.github.io/spikard/errors/gateway-timeout",
  }),
});

module.exports = { ProblemCode, problemCodeDetails };
