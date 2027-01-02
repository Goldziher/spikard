/** The error that a handler throws to answer with an RFC 9457 problem. */

"use strict";

const { STATUS_CODES } = require("node:http");

const PROBLEM_CONTENT_TYPE = "application/problem+json; charset=utf-8";
const FIRST_ERROR_STATUS = 400;
const LAST_ERROR_STATUS = 599;

// status: [code, type URI, title]
const PROBLEMS = Object.freeze({
  400: ["bad_request", "https://goldziher.github.io/spikard/errors/bad-request", "Bad Request"],
  401: ["unauthorized", "https://goldziher.github.io/spikard/errors/unauthorized", "Unauthorized"],
  403: ["forbidden", "https://goldziher.github.io/spikard/errors/forbidden", "Forbidden"],
  404: ["not_found", "https://goldziher.github.io/spikard/errors/not-found", "Resource Not Found"],
  405: ["method_not_allowed", "https://goldziher.github.io/spikard/errors/method-not-allowed", "Method Not Allowed"],
  408: ["request_timeout", "https://goldziher.github.io/spikard/errors/request-timeout", "Request Timeout"],
  409: ["conflict", "https://goldziher.github.io/spikard/errors/conflict", "Conflict"],
  413: ["payload_too_large", "https://goldziher.github.io/spikard/errors/payload-too-large", "Payload Too Large"],
  415: [
    "unsupported_media_type",
    "https://goldziher.github.io/spikard/errors/unsupported-media-type",
    "Unsupported Media Type",
  ],
  422: ["validation_error", "https://goldziher.github.io/spikard/errors/validation-error", "Request Validation Failed"],
  429: ["rate_limited", "https://goldziher.github.io/spikard/errors/rate-limited", "Rate Limit Exceeded"],
  431: [
    "headers_too_large",
    "https://goldziher.github.io/spikard/errors/headers-too-large",
    "Request Headers Too Large",
  ],
  500: [
    "internal_server_error",
    "https://goldziher.github.io/spikard/errors/internal-server-error",
    "Internal Server Error",
  ],
  503: ["service_unavailable", "https://goldziher.github.io/spikard/errors/service-unavailable", "Service Unavailable"],
  504: ["gateway_timeout", "https://goldziher.github.io/spikard/errors/gateway-timeout", "Gateway Timeout"],
});

class HttpError extends Error {
  constructor(status, detail, options = {}) {
    if (!Number.isInteger(status) || status < FIRST_ERROR_STATUS || status > LAST_ERROR_STATUS) {
      throw new RangeError(
        `status ${status} of an HttpError is not between ${FIRST_ERROR_STATUS} and ${LAST_ERROR_STATUS}`,
      );
    }
    super(detail ?? `HTTP ${status}`, options);
    this.name = "HttpError";
    this.status = status;
    this.detail = detail;
    this.extensions = { ...options.extensions };
  }
}

/** The wire response envelope of an `HttpError`. Throws when an extension has no JSON form. */
function problemEnvelope(error) {
  const [code, type, title] = PROBLEMS[error.status] ?? [
    "about_blank",
    "about:blank",
    STATUS_CODES[error.status] ?? `HTTP ${error.status}`,
  ];
  const problem = { ...error.extensions, type, title, status: error.status, code, detail: error.detail };
  return {
    status_code: error.status,
    // The round trip drops `undefined`, such as an absent detail.
    content: JSON.parse(JSON.stringify(problem)),
    headers: { "content-type": PROBLEM_CONTENT_TYPE },
  };
}

module.exports = { HttpError, problemEnvelope };
