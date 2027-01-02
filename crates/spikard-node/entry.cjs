/**
 * Entry of `@spikard/node` for `require`.
 *
 * It exports one `App`, the typed one. The low-level `App`, `Method` and `RouteBuilder` are exports of
 * `@spikard/node/service`.
 */

"use strict";

// First, because `index.js` can require it back: the other order would give it an unfinished module.
require("./service.cjs");
// `index.js` is alef's or, after a `napi build` without `--no-js`, napi's. Only alef's moves the error
// properties of `index.d.ts` onto the thrown errors, so do it here. A second time changes nothing.
const native = require("./binding.cjs")(require("./index.js"));
const { App, TestClient } = require("./app.cjs");
const { ProblemCode, problemCodeDetails } = require("./problem-code.cjs");
const { HttpError } = require("./http-error.cjs");

module.exports = {
  App,
  TestClient,
  HttpError,
  ProblemCode,
  problemCodeDetails,
  FrameOptions: native.FrameOptions,
  GraphQLRouteConfig: native.GraphQLRouteConfig,
  JwtAlgorithm: native.JwtAlgorithm,
  LifecycleHookPhase: native.LifecycleHookPhase,
  RateLimitKey: native.RateLimitKey,
  ReferrerPolicy: native.ReferrerPolicy,
  ResponseValidationMode: native.ResponseValidationMode,
  authorizationConfigDefault: native.authorizationConfigDefault,
  backgroundJobMetadataDefault: native.backgroundJobMetadataDefault,
  backgroundTaskConfigDefault: native.backgroundTaskConfigDefault,
  compressionConfigDefault: native.compressionConfigDefault,
  corsConfigDefault: native.corsConfigDefault,
  fullSchemaConfigDefault: native.fullSchemaConfigDefault,
  healthConfigDefault: native.healthConfigDefault,
  hstsConfigDefault: native.hstsConfigDefault,
  jsonRpcConfigDefault: native.jsonRpcConfigDefault,
  openApiConfigDefault: native.openApiConfigDefault,
  problemDetailsBadRequest: native.problemDetailsBadRequest,
  problemDetailsDefault: native.problemDetailsDefault,
  problemDetailsInternalServerError: native.problemDetailsInternalServerError,
  problemDetailsMethodNotAllowed: native.problemDetailsMethodNotAllowed,
  problemDetailsNotFound: native.problemDetailsNotFound,
  problemDetailsWithDetail: native.problemDetailsWithDetail,
  problemDetailsWithInstance: native.problemDetailsWithInstance,
  queryMutationConfigDefault: native.queryMutationConfigDefault,
  queryOnlyConfigDefault: native.queryOnlyConfigDefault,
  rateLimitConfigDefault: native.rateLimitConfigDefault,
  responseDefault: native.responseDefault,
  schemaConfigDefault: native.schemaConfigDefault,
  schemaConfigDevelopment: native.schemaConfigDevelopment,
  schemaFull: native.schemaFull,
  schemaFullAsync: native.schemaFullAsync,
  schemaQueryMutation: native.schemaQueryMutation,
  schemaQueryMutationAsync: native.schemaQueryMutationAsync,
  schemaQueryOnly: native.schemaQueryOnly,
  schemaQueryOnlyAsync: native.schemaQueryOnlyAsync,
  serverConfigDefault: native.serverConfigDefault,
  serverConfigDevelopment: native.serverConfigDevelopment,
  sseConfigDefault: native.sseConfigDefault,
  staticFilesConfigDefault: native.staticFilesConfigDefault,
  webSocketConfigDefault: native.webSocketConfigDefault,
};
