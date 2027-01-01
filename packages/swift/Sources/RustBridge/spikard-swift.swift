// swift-format-ignore-file
import RustBridgeC

public func corsConfigAllowedMethodsJoinedFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$cors_config_allowed_methods_joined_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func corsConfigAllowedHeadersJoinedFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$cors_config_allowed_headers_joined_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func corsConfigIsOriginAllowedFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ origin: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$cors_config_is_origin_allowed_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = origin.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func corsConfigIsMethodAllowedFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ method: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$cors_config_is_method_allowed_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = method.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func graphQlRouteConfigPath<GenericIntoRustString: IntoRustString>(_ client: GraphQLRouteConfigRef, _ path: GenericIntoRustString) -> GraphQLRouteConfig {
    GraphQLRouteConfig(ptr: __swift_bridge__$graph_ql_route_config_path(client.ptr, { let rustString = path.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func graphQlRouteConfigMethod<GenericIntoRustString: IntoRustString>(_ client: GraphQLRouteConfigRef, _ method: GenericIntoRustString) -> GraphQLRouteConfig {
    GraphQLRouteConfig(ptr: __swift_bridge__$graph_ql_route_config_method(client.ptr, { let rustString = method.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func graphQlRouteConfigDescription<GenericIntoRustString: IntoRustString>(_ client: GraphQLRouteConfigRef, _ description: GenericIntoRustString) -> GraphQLRouteConfig {
    GraphQLRouteConfig(ptr: __swift_bridge__$graph_ql_route_config_description(client.ptr, { let rustString = description.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func graphQlRouteConfigGetPath(_ client: GraphQLRouteConfigRef) -> RustString {
    RustString(ptr: __swift_bridge__$graph_ql_route_config_get_path(client.ptr))
}
public func graphQlRouteConfigGetMethod(_ client: GraphQLRouteConfigRef) -> RustString {
    RustString(ptr: __swift_bridge__$graph_ql_route_config_get_method(client.ptr))
}
public func graphQlRouteConfigGetDescription(_ client: GraphQLRouteConfigRef) -> RustString {
    RustString(ptr: __swift_bridge__$graph_ql_route_config_get_description(client.ptr))
}
public func problemDetailsWithDetailFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ detail: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$problem_details_with_detail_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = detail.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func problemDetailsWithInstanceFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ instance: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$problem_details_with_instance_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = instance.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func problemDetailsToJsonFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$problem_details_to_json_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func problemDetailsToJsonPrettyFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$problem_details_to_json_pretty_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func responseSetHeaderFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ key: GenericIntoRustString, _ value: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$response_set_header_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = key.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = value.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func responseSetCookieFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString, _ key: GenericIntoRustString, _ value: GenericIntoRustString, _ secure: Bool, _ http_only: Bool, _ max_age: Optional<Int64>, _ domain: Optional<GenericIntoRustString>, _ path: Optional<GenericIntoRustString>, _ same_site: Optional<GenericIntoRustString>) throws -> RustString {
    try { let val = __swift_bridge__$response_set_cookie_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = key.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = value.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), secure, http_only, max_age.intoFfiRepr(), { if let rustString = optionalStringIntoRustString(domain) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), { if let rustString = optionalStringIntoRustString(path) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), { if let rustString = optionalStringIntoRustString(same_site) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func routeBuilderHandlerName<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ name: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_handler_name(client.ptr, { let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderRequestSchemaJson<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ schema: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_request_schema_json(client.ptr, { let rustString = schema.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderResponseSchemaJson<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ schema: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_response_schema_json(client.ptr, { let rustString = schema.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderParamsSchemaJson<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ schema: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_params_schema_json(client.ptr, { let rustString = schema.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderFileParamsJson<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ schema: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_file_params_json(client.ptr, { let rustString = schema.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderCors(_ client: RouteBuilderRef, _ cors: CorsConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_cors(client.ptr, {cors.isOwned = false; return cors.ptr;}()))
}
public func routeBuilderCompression(_ client: RouteBuilderRef, _ compression: CompressionConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_compression(client.ptr, {compression.isOwned = false; return compression.ptr;}()))
}
public func routeBuilderBodyLimit(_ client: RouteBuilderRef, _ max_bytes: UInt) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_body_limit(client.ptr, max_bytes))
}
public func routeBuilderMultipart(_ client: RouteBuilderRef, _ multipart: MultipartConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_multipart(client.ptr, {multipart.isOwned = false; return multipart.ptr;}()))
}
public func routeBuilderRequestTimeout(_ client: RouteBuilderRef, _ seconds: UInt64) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_request_timeout(client.ptr, seconds))
}
public func routeBuilderStreamIdleTimeoutMs(_ client: RouteBuilderRef, _ millis: UInt64) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_stream_idle_timeout_ms(client.ptr, millis))
}
public func routeBuilderRateLimit(_ client: RouteBuilderRef, _ rate_limit: RateLimitConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_rate_limit(client.ptr, {rate_limit.isOwned = false; return rate_limit.ptr;}()))
}
public func routeBuilderRequestId(_ client: RouteBuilderRef, _ enabled: Bool) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_request_id(client.ptr, enabled))
}
public func routeBuilderJwtAuth(_ client: RouteBuilderRef, _ config: JwtConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_jwt_auth(client.ptr, {config.isOwned = false; return config.ptr;}()))
}
public func routeBuilderApiKeyAuth(_ client: RouteBuilderRef, _ config: ApiKeyConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_api_key_auth(client.ptr, {config.isOwned = false; return config.ptr;}()))
}
public func routeBuilderAuthorization(_ client: RouteBuilderRef, _ config: AuthorizationConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_authorization(client.ptr, {config.isOwned = false; return config.ptr;}()))
}
public func routeBuilderLifecycleHooks(_ client: RouteBuilderRef, _ hooks: LifecycleHooksConfig) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_lifecycle_hooks(client.ptr, {hooks.isOwned = false; return hooks.ptr;}()))
}
public func routeBuilderJsonrpcMethod(_ client: RouteBuilderRef, _ info: JsonRpcMethodInfo) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_jsonrpc_method(client.ptr, {info.isOwned = false; return info.ptr;}()))
}
public func routeBuilderOpenrpcSpec<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ spec: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_openrpc_spec(client.ptr, { let rustString = spec.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderTool(_ client: RouteBuilderRef, _ tool: ToolInfo) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_tool(client.ptr, {tool.isOwned = false; return tool.ptr;}()))
}
public func routeBuilderSync(_ client: RouteBuilderRef) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_sync(client.ptr))
}
public func routeBuilderHandlerDependencies<GenericIntoRustString: IntoRustString>(_ client: RouteBuilderRef, _ dependencies: RustVec<GenericIntoRustString>) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_handler_dependencies(client.ptr, { let val = dependencies; val.isOwned = false; return val.ptr }()))
}
public func route_handler_pair_noop(_ client: RouteHandlerPairRef) {
    __swift_bridge__$route_handler_pair_noop(client.ptr)
}
public func uploadFileAsBytesFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$upload_file_as_bytes_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func uploadFileReadToStringFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$upload_file_read_to_string_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func uploadFileContentTypeOrDefaultFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RustString {
    try { let val = __swift_bridge__$upload_file_content_type_or_default_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RustString(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func schemaFull() -> FullSchemaConfig {
    FullSchemaConfig(ptr: __swift_bridge__$schema_full())
}
public func schemaQueryMutation() -> QueryMutationConfig {
    QueryMutationConfig(ptr: __swift_bridge__$schema_query_mutation())
}
public func schemaQueryOnly() -> QueryOnlyConfig {
    QueryOnlyConfig(ptr: __swift_bridge__$schema_query_only())
}
public func appRawPtr(_ client: AppRefMut) -> UInt {
    __swift_bridge__$app_raw_ptr(client.ptr)
}
public func config(_ client: AppRefMut) {
    __swift_bridge__$config(client.ptr)
}
public func run(_ client: AppRefMut) -> RustString {
    RustString(ptr: __swift_bridge__$run(client.ptr))
}
public func routeBuilderNew<GenericIntoRustString: IntoRustString>(_ method: MethodRef, _ path: GenericIntoRustString) -> RouteBuilder {
    RouteBuilder(ptr: __swift_bridge__$route_builder_new(method.ptr, { let rustString = path.intoRustString(); rustString.isOwned = false; return rustString.ptr }()))
}
public func routeBuilderRawPtr(_ client: RouteBuilderRefMut) -> UInt {
    __swift_bridge__$route_builder_raw_ptr(client.ptr)
}
public func apiKeyConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ApiKeyConfig {
    try { let val = __swift_bridge__$api_key_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ApiKeyConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func asyncApiConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> AsyncApiConfig {
    try { let val = __swift_bridge__$async_api_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return AsyncApiConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func authorizationConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> AuthorizationConfig {
    try { let val = __swift_bridge__$authorization_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return AuthorizationConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func backgroundJobMetadataFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> BackgroundJobMetadata {
    try { let val = __swift_bridge__$background_job_metadata_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return BackgroundJobMetadata(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func backgroundTaskConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> BackgroundTaskConfig {
    try { let val = __swift_bridge__$background_task_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return BackgroundTaskConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func compressionConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> CompressionConfig {
    try { let val = __swift_bridge__$compression_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return CompressionConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func contactInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ContactInfo {
    try { let val = __swift_bridge__$contact_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ContactInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func corsConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> CorsConfig {
    try { let val = __swift_bridge__$cors_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return CorsConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func fullSchemaConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> FullSchemaConfig {
    try { let val = __swift_bridge__$full_schema_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return FullSchemaConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func graphQlRouteConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> GraphQLRouteConfig {
    try { let val = __swift_bridge__$graph_ql_route_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return GraphQLRouteConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func healthConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> HealthConfig {
    try { let val = __swift_bridge__$health_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return HealthConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func hstsConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> HstsConfig {
    try { let val = __swift_bridge__$hsts_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return HstsConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func jsonRpcConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> JsonRpcConfig {
    try { let val = __swift_bridge__$json_rpc_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return JsonRpcConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func jsonRpcMethodInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> JsonRpcMethodInfo {
    try { let val = __swift_bridge__$json_rpc_method_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return JsonRpcMethodInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func jwtConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> JwtConfig {
    try { let val = __swift_bridge__$jwt_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return JwtConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func licenseInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> LicenseInfo {
    try { let val = __swift_bridge__$license_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return LicenseInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func lifecycleHookRefFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> LifecycleHookRef {
    try { let val = __swift_bridge__$lifecycle_hook_ref_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return LifecycleHookRef(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func lifecycleHooksConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> LifecycleHooksConfig {
    try { let val = __swift_bridge__$lifecycle_hooks_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return LifecycleHooksConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func multipartConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> MultipartConfig {
    try { let val = __swift_bridge__$multipart_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return MultipartConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func openApiConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> OpenApiConfig {
    try { let val = __swift_bridge__$open_api_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return OpenApiConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func parsedChannelFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ParsedChannel {
    try { let val = __swift_bridge__$parsed_channel_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ParsedChannel(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func parsedMessageFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ParsedMessage {
    try { let val = __swift_bridge__$parsed_message_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ParsedMessage(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func parsedOperationFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ParsedOperation {
    try { let val = __swift_bridge__$parsed_operation_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ParsedOperation(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func problemDetailsFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ProblemDetails {
    try { let val = __swift_bridge__$problem_details_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ProblemDetails(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func problemFieldErrorFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ProblemFieldError {
    try { let val = __swift_bridge__$problem_field_error_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ProblemFieldError(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func queryMutationConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> QueryMutationConfig {
    try { let val = __swift_bridge__$query_mutation_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return QueryMutationConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func queryOnlyConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> QueryOnlyConfig {
    try { let val = __swift_bridge__$query_only_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return QueryOnlyConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func rateLimitConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RateLimitConfig {
    try { let val = __swift_bridge__$rate_limit_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RateLimitConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func responseFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> Response {
    try { let val = __swift_bridge__$response_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return Response(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func schemaConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> SchemaConfig {
    try { let val = __swift_bridge__$schema_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return SchemaConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func securityHeadersConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> SecurityHeadersConfig {
    try { let val = __swift_bridge__$security_headers_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return SecurityHeadersConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func serverConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ServerConfig {
    try { let val = __swift_bridge__$server_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ServerConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func serverInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ServerInfo {
    try { let val = __swift_bridge__$server_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ServerInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func sseConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> SseConfig {
    try { let val = __swift_bridge__$sse_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return SseConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func staticFilesConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> StaticFilesConfig {
    try { let val = __swift_bridge__$static_files_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return StaticFilesConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func toolInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ToolInfo {
    try { let val = __swift_bridge__$tool_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ToolInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func webSocketConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> WebSocketConfig {
    try { let val = __swift_bridge__$web_socket_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return WebSocketConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func parseResultFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ParseResult {
    try { let val = __swift_bridge__$parse_result_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ParseResult(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func requestIdConfigFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RequestIdConfig {
    try { let val = __swift_bridge__$request_id_config_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RequestIdConfig(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func uploadFileFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> UploadFile {
    try { let val = __swift_bridge__$upload_file_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return UploadFile(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func frameOptionsFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> FrameOptions {
    try { let val = __swift_bridge__$frame_options_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return FrameOptions(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func jwtAlgorithmFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> JwtAlgorithm {
    try { let val = __swift_bridge__$jwt_algorithm_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return JwtAlgorithm(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func jwtKeySourceFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> JwtKeySource {
    try { let val = __swift_bridge__$jwt_key_source_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return JwtKeySource(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func methodFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> Method {
    try { let val = __swift_bridge__$method_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return Method(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func rateLimitKeyFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> RateLimitKey {
    try { let val = __swift_bridge__$rate_limit_key_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return RateLimitKey(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func referrerPolicyFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ReferrerPolicy {
    try { let val = __swift_bridge__$referrer_policy_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ReferrerPolicy(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func responseValidationModeFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> ResponseValidationMode {
    try { let val = __swift_bridge__$response_validation_mode_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return ResponseValidationMode(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func securitySchemeInfoFromJson<GenericIntoRustString: IntoRustString>(_ json: GenericIntoRustString) throws -> SecuritySchemeInfo {
    try { let val = __swift_bridge__$security_scheme_info_from_json({ let rustString = json.intoRustString(); rustString.isOwned = false; return rustString.ptr }()); if val.is_ok { return SecuritySchemeInfo(ptr: val.ok_or_err!) } else { throw AlefBridgeError(ptr: val.ok_or_err!) } }()
}
public func __alef_phantom_vec_api_key_config() -> RustVec<ApiKeyConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_api_key_config())
}
public func __alef_phantom_vec_async_api_config() -> RustVec<AsyncApiConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_async_api_config())
}
public func __alef_phantom_vec_authorization_config() -> RustVec<AuthorizationConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_authorization_config())
}
public func __alef_phantom_vec_background_job_metadata() -> RustVec<BackgroundJobMetadata> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_background_job_metadata())
}
public func __alef_phantom_vec_background_task_config() -> RustVec<BackgroundTaskConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_background_task_config())
}
public func __alef_phantom_vec_compression_config() -> RustVec<CompressionConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_compression_config())
}
public func __alef_phantom_vec_contact_info() -> RustVec<ContactInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_contact_info())
}
public func __alef_phantom_vec_cors_config() -> RustVec<CorsConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_cors_config())
}
public func __alef_phantom_vec_full_schema_config() -> RustVec<FullSchemaConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_full_schema_config())
}
public func __alef_phantom_vec_graph_ql_route_config() -> RustVec<GraphQLRouteConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_graph_ql_route_config())
}
public func __alef_phantom_vec_hsts_config() -> RustVec<HstsConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_hsts_config())
}
public func __alef_phantom_vec_json_rpc_config() -> RustVec<JsonRpcConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_json_rpc_config())
}
public func __alef_phantom_vec_json_rpc_method_info() -> RustVec<JsonRpcMethodInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_json_rpc_method_info())
}
public func __alef_phantom_vec_jwt_config() -> RustVec<JwtConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_jwt_config())
}
public func __alef_phantom_vec_license_info() -> RustVec<LicenseInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_license_info())
}
public func __alef_phantom_vec_lifecycle_hook_ref() -> RustVec<LifecycleHookRef> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_lifecycle_hook_ref())
}
public func __alef_phantom_vec_lifecycle_hooks_config() -> RustVec<LifecycleHooksConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_lifecycle_hooks_config())
}
public func __alef_phantom_vec_multipart_config() -> RustVec<MultipartConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_multipart_config())
}
public func __alef_phantom_vec_open_api_config() -> RustVec<OpenApiConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_open_api_config())
}
public func __alef_phantom_vec_parse_result() -> RustVec<ParseResult> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_parse_result())
}
public func __alef_phantom_vec_parsed_channel() -> RustVec<ParsedChannel> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_parsed_channel())
}
public func __alef_phantom_vec_parsed_message() -> RustVec<ParsedMessage> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_parsed_message())
}
public func __alef_phantom_vec_parsed_operation() -> RustVec<ParsedOperation> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_parsed_operation())
}
public func __alef_phantom_vec_problem_details() -> RustVec<ProblemDetails> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_problem_details())
}
public func __alef_phantom_vec_problem_field_error() -> RustVec<ProblemFieldError> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_problem_field_error())
}
public func __alef_phantom_vec_query_mutation_config() -> RustVec<QueryMutationConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_query_mutation_config())
}
public func __alef_phantom_vec_query_only_config() -> RustVec<QueryOnlyConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_query_only_config())
}
public func __alef_phantom_vec_rate_limit_config() -> RustVec<RateLimitConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_rate_limit_config())
}
public func __alef_phantom_vec_request_id_config() -> RustVec<RequestIdConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_request_id_config())
}
public func __alef_phantom_vec_response() -> RustVec<Response> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_response())
}
public func __alef_phantom_vec_route_builder() -> RustVec<RouteBuilder> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_route_builder())
}
public func __alef_phantom_vec_schema_config() -> RustVec<SchemaConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_schema_config())
}
public func __alef_phantom_vec_security_headers_config() -> RustVec<SecurityHeadersConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_security_headers_config())
}
public func __alef_phantom_vec_server_config() -> RustVec<ServerConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_server_config())
}
public func __alef_phantom_vec_server_info() -> RustVec<ServerInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_server_info())
}
public func __alef_phantom_vec_sse_config() -> RustVec<SseConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_sse_config())
}
public func __alef_phantom_vec_static_files_config() -> RustVec<StaticFilesConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_static_files_config())
}
public func __alef_phantom_vec_tool_info() -> RustVec<ToolInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_tool_info())
}
public func __alef_phantom_vec_upload_file() -> RustVec<UploadFile> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_upload_file())
}
public func __alef_phantom_vec_web_socket_config() -> RustVec<WebSocketConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_web_socket_config())
}
public func __alef_phantom_vec_frame_options() -> RustVec<FrameOptions> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_frame_options())
}
public func __alef_phantom_vec_jwt_algorithm() -> RustVec<JwtAlgorithm> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_jwt_algorithm())
}
public func __alef_phantom_vec_jwt_key_source() -> RustVec<JwtKeySource> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_jwt_key_source())
}
public func __alef_phantom_vec_lifecycle_hook_phase() -> RustVec<LifecycleHookPhase> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_lifecycle_hook_phase())
}
public func __alef_phantom_vec_method() -> RustVec<Method> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_method())
}
public func __alef_phantom_vec_rate_limit_key() -> RustVec<RateLimitKey> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_rate_limit_key())
}
public func __alef_phantom_vec_referrer_policy() -> RustVec<ReferrerPolicy> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_referrer_policy())
}
public func __alef_phantom_vec_response_validation_mode() -> RustVec<ResponseValidationMode> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_response_validation_mode())
}
public func __alef_phantom_vec_security_scheme_info() -> RustVec<SecuritySchemeInfo> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_security_scheme_info())
}
public func __alef_phantom_vec_health_config() -> RustVec<HealthConfig> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_health_config())
}
public func __alef_phantom_vec_route_handler_pair() -> RustVec<RouteHandlerPair> {
    RustVec(ptr: __swift_bridge__$__alef_phantom_vec_route_handler_pair())
}

public class AlefBridgeError: AlefBridgeErrorRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$AlefBridgeError$_free(ptr)
        }
    }
}
public class AlefBridgeErrorRefMut: AlefBridgeErrorRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class AlefBridgeErrorRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension AlefBridgeErrorRef {
    public func message() -> RustString {
        RustString(ptr: __swift_bridge__$AlefBridgeError$message(ptr))
    }

    public func errorType() -> RustString {
        RustString(ptr: __swift_bridge__$AlefBridgeError$error_type(ptr))
    }

    public func kind() -> RustString {
        RustString(ptr: __swift_bridge__$AlefBridgeError$kind(ptr))
    }

    public func payload() -> RustString {
        RustString(ptr: __swift_bridge__$AlefBridgeError$payload(ptr))
    }

    public func status() -> Int32 {
        __swift_bridge__$AlefBridgeError$status(ptr)
    }

    public func retryAfterMs() -> Int64 {
        __swift_bridge__$AlefBridgeError$retry_after_ms(ptr)
    }
}
extension AlefBridgeError: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_AlefBridgeError$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_AlefBridgeError$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: AlefBridgeError) {
        __swift_bridge__$Vec_AlefBridgeError$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_AlefBridgeError$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (AlefBridgeError(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AlefBridgeErrorRef> {
        let pointer = __swift_bridge__$Vec_AlefBridgeError$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AlefBridgeErrorRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AlefBridgeErrorRefMut> {
        let pointer = __swift_bridge__$Vec_AlefBridgeError$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AlefBridgeErrorRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<AlefBridgeErrorRef> {
        UnsafePointer<AlefBridgeErrorRef>(OpaquePointer(__swift_bridge__$Vec_AlefBridgeError$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_AlefBridgeError$len(vecPtr)
    }
}


public class ApiKeyConfig: ApiKeyConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ApiKeyConfig$_free(ptr)
        }
    }
}
extension ApiKeyConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ keys: RustVec<GenericIntoRustString>, _ header_name: Optional<GenericIntoRustString>, _ query_parameter: Optional<GenericIntoRustString>) {
        self.init(ptr: __swift_bridge__$ApiKeyConfig$new({ let val = keys; val.isOwned = false; return val.ptr }(), { if let rustString = optionalStringIntoRustString(header_name) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), { if let rustString = optionalStringIntoRustString(query_parameter) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()))
    }
}
public class ApiKeyConfigRefMut: ApiKeyConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ApiKeyConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ApiKeyConfigRef {
    public func __alef_owned_vec_keys() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ApiKeyConfig$keys(ptr))
    }

    public func headerName() -> Optional<RustString> {
        { let val = __swift_bridge__$ApiKeyConfig$header_name(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func queryParameter() -> Optional<RustString> {
        { let val = __swift_bridge__$ApiKeyConfig$query_parameter(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ApiKeyConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ApiKeyConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ApiKeyConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ApiKeyConfig) {
        __swift_bridge__$Vec_ApiKeyConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ApiKeyConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ApiKeyConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ApiKeyConfigRef> {
        let pointer = __swift_bridge__$Vec_ApiKeyConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ApiKeyConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ApiKeyConfigRefMut> {
        let pointer = __swift_bridge__$Vec_ApiKeyConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ApiKeyConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ApiKeyConfigRef> {
        UnsafePointer<ApiKeyConfigRef>(OpaquePointer(__swift_bridge__$Vec_ApiKeyConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ApiKeyConfig$len(vecPtr)
    }
}


public class AsyncApiConfig: AsyncApiConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$AsyncApiConfig$_free(ptr)
        }
    }
}
extension AsyncApiConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ enabled: Bool, _ spec: Optional<GenericIntoRustString>, _ enable_dev_endpoints: Bool) {
        self.init(ptr: __swift_bridge__$AsyncApiConfig$new(enabled, { if let rustString = optionalStringIntoRustString(spec) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), enable_dev_endpoints))
    }
}
public class AsyncApiConfigRefMut: AsyncApiConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class AsyncApiConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension AsyncApiConfigRef {
    public func enabled() -> Bool {
        __swift_bridge__$AsyncApiConfig$enabled(ptr)
    }

    public func spec() -> Optional<RustString> {
        { let val = __swift_bridge__$AsyncApiConfig$spec(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func enableDevEndpoints() -> Bool {
        __swift_bridge__$AsyncApiConfig$enable_dev_endpoints(ptr)
    }
}
extension AsyncApiConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_AsyncApiConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_AsyncApiConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: AsyncApiConfig) {
        __swift_bridge__$Vec_AsyncApiConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_AsyncApiConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (AsyncApiConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AsyncApiConfigRef> {
        let pointer = __swift_bridge__$Vec_AsyncApiConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AsyncApiConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AsyncApiConfigRefMut> {
        let pointer = __swift_bridge__$Vec_AsyncApiConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AsyncApiConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<AsyncApiConfigRef> {
        UnsafePointer<AsyncApiConfigRef>(OpaquePointer(__swift_bridge__$Vec_AsyncApiConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_AsyncApiConfig$len(vecPtr)
    }
}


public class AuthorizationConfig: AuthorizationConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$AuthorizationConfig$_free(ptr)
        }
    }
}
extension AuthorizationConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ required_roles: RustVec<GenericIntoRustString>, _ required_scopes: RustVec<GenericIntoRustString>, _ required_permissions: RustVec<GenericIntoRustString>, _ require_all: Bool) {
        self.init(ptr: __swift_bridge__$AuthorizationConfig$new({ let val = required_roles; val.isOwned = false; return val.ptr }(), { let val = required_scopes; val.isOwned = false; return val.ptr }(), { let val = required_permissions; val.isOwned = false; return val.ptr }(), require_all))
    }
}
public class AuthorizationConfigRefMut: AuthorizationConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class AuthorizationConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension AuthorizationConfigRef {
    public func __alef_owned_vec_required_roles() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$AuthorizationConfig$required_roles(ptr))
    }

    public func __alef_owned_vec_required_scopes() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$AuthorizationConfig$required_scopes(ptr))
    }

    public func __alef_owned_vec_required_permissions() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$AuthorizationConfig$required_permissions(ptr))
    }

    public func requireAll() -> Bool {
        __swift_bridge__$AuthorizationConfig$require_all(ptr)
    }
}
extension AuthorizationConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_AuthorizationConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_AuthorizationConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: AuthorizationConfig) {
        __swift_bridge__$Vec_AuthorizationConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_AuthorizationConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (AuthorizationConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AuthorizationConfigRef> {
        let pointer = __swift_bridge__$Vec_AuthorizationConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AuthorizationConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AuthorizationConfigRefMut> {
        let pointer = __swift_bridge__$Vec_AuthorizationConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AuthorizationConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<AuthorizationConfigRef> {
        UnsafePointer<AuthorizationConfigRef>(OpaquePointer(__swift_bridge__$Vec_AuthorizationConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_AuthorizationConfig$len(vecPtr)
    }
}


public class BackgroundJobMetadata: BackgroundJobMetadataRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$BackgroundJobMetadata$_free(ptr)
        }
    }
}
extension BackgroundJobMetadata {
    public convenience init<GenericIntoRustString: IntoRustString>(_ name: GenericIntoRustString, _ request_id: Optional<GenericIntoRustString>) {
        self.init(ptr: __swift_bridge__$BackgroundJobMetadata$new({ let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { if let rustString = optionalStringIntoRustString(request_id) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()))
    }
}
public class BackgroundJobMetadataRefMut: BackgroundJobMetadataRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class BackgroundJobMetadataRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension BackgroundJobMetadataRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$BackgroundJobMetadata$name(ptr))
    }

    public func requestId() -> Optional<RustString> {
        { let val = __swift_bridge__$BackgroundJobMetadata$request_id(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension BackgroundJobMetadata: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_BackgroundJobMetadata$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_BackgroundJobMetadata$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: BackgroundJobMetadata) {
        __swift_bridge__$Vec_BackgroundJobMetadata$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_BackgroundJobMetadata$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (BackgroundJobMetadata(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<BackgroundJobMetadataRef> {
        let pointer = __swift_bridge__$Vec_BackgroundJobMetadata$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return BackgroundJobMetadataRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<BackgroundJobMetadataRefMut> {
        let pointer = __swift_bridge__$Vec_BackgroundJobMetadata$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return BackgroundJobMetadataRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<BackgroundJobMetadataRef> {
        UnsafePointer<BackgroundJobMetadataRef>(OpaquePointer(__swift_bridge__$Vec_BackgroundJobMetadata$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_BackgroundJobMetadata$len(vecPtr)
    }
}


public class BackgroundTaskConfig: BackgroundTaskConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$BackgroundTaskConfig$_free(ptr)
        }
    }
}
extension BackgroundTaskConfig {
    public convenience init(_ enabled: Bool, _ max_queue_size: UInt, _ max_concurrent_tasks: UInt, _ drain_timeout_secs: UInt64) {
        self.init(ptr: __swift_bridge__$BackgroundTaskConfig$new(enabled, max_queue_size, max_concurrent_tasks, drain_timeout_secs))
    }
}
public class BackgroundTaskConfigRefMut: BackgroundTaskConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class BackgroundTaskConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension BackgroundTaskConfigRef {
    public func enabled() -> Bool {
        __swift_bridge__$BackgroundTaskConfig$enabled(ptr)
    }

    public func maxQueueSize() -> UInt {
        __swift_bridge__$BackgroundTaskConfig$max_queue_size(ptr)
    }

    public func maxConcurrentTasks() -> UInt {
        __swift_bridge__$BackgroundTaskConfig$max_concurrent_tasks(ptr)
    }

    public func drainTimeoutSecs() -> UInt64 {
        __swift_bridge__$BackgroundTaskConfig$drain_timeout_secs(ptr)
    }
}
extension BackgroundTaskConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_BackgroundTaskConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_BackgroundTaskConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: BackgroundTaskConfig) {
        __swift_bridge__$Vec_BackgroundTaskConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_BackgroundTaskConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (BackgroundTaskConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<BackgroundTaskConfigRef> {
        let pointer = __swift_bridge__$Vec_BackgroundTaskConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return BackgroundTaskConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<BackgroundTaskConfigRefMut> {
        let pointer = __swift_bridge__$Vec_BackgroundTaskConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return BackgroundTaskConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<BackgroundTaskConfigRef> {
        UnsafePointer<BackgroundTaskConfigRef>(OpaquePointer(__swift_bridge__$Vec_BackgroundTaskConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_BackgroundTaskConfig$len(vecPtr)
    }
}


public class CompressionConfig: CompressionConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$CompressionConfig$_free(ptr)
        }
    }
}
extension CompressionConfig {
    public convenience init(_ gzip: Bool, _ brotli: Bool, _ min_size: UInt, _ quality: UInt32) {
        self.init(ptr: __swift_bridge__$CompressionConfig$new(gzip, brotli, min_size, quality))
    }
}
public class CompressionConfigRefMut: CompressionConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class CompressionConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension CompressionConfigRef {
    public func gzip() -> Bool {
        __swift_bridge__$CompressionConfig$gzip(ptr)
    }

    public func brotli() -> Bool {
        __swift_bridge__$CompressionConfig$brotli(ptr)
    }

    public func minSize() -> UInt {
        __swift_bridge__$CompressionConfig$min_size(ptr)
    }

    public func quality() -> UInt32 {
        __swift_bridge__$CompressionConfig$quality(ptr)
    }
}
extension CompressionConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_CompressionConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_CompressionConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: CompressionConfig) {
        __swift_bridge__$Vec_CompressionConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_CompressionConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (CompressionConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<CompressionConfigRef> {
        let pointer = __swift_bridge__$Vec_CompressionConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return CompressionConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<CompressionConfigRefMut> {
        let pointer = __swift_bridge__$Vec_CompressionConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return CompressionConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<CompressionConfigRef> {
        UnsafePointer<CompressionConfigRef>(OpaquePointer(__swift_bridge__$Vec_CompressionConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_CompressionConfig$len(vecPtr)
    }
}


public class ContactInfo: ContactInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ContactInfo$_free(ptr)
        }
    }
}
public class ContactInfoRefMut: ContactInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ContactInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ContactInfoRef {
    public func name() -> Optional<RustString> {
        { let val = __swift_bridge__$ContactInfo$name(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func email() -> Optional<RustString> {
        { let val = __swift_bridge__$ContactInfo$email(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func url() -> Optional<RustString> {
        { let val = __swift_bridge__$ContactInfo$url(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ContactInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ContactInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ContactInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ContactInfo) {
        __swift_bridge__$Vec_ContactInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ContactInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ContactInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ContactInfoRef> {
        let pointer = __swift_bridge__$Vec_ContactInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ContactInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ContactInfoRefMut> {
        let pointer = __swift_bridge__$Vec_ContactInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ContactInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ContactInfoRef> {
        UnsafePointer<ContactInfoRef>(OpaquePointer(__swift_bridge__$Vec_ContactInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ContactInfo$len(vecPtr)
    }
}


public class CorsConfig: CorsConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$CorsConfig$_free(ptr)
        }
    }
}
public class CorsConfigRefMut: CorsConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class CorsConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension CorsConfigRef {
    public func __alef_owned_vec_allowed_origins() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$CorsConfig$allowed_origins(ptr))
    }

    public func __alef_owned_vec_allowed_methods() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$CorsConfig$allowed_methods(ptr))
    }

    public func __alef_owned_vec_allowed_headers() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$CorsConfig$allowed_headers(ptr))
    }

    public func exposeHeaders() -> RustString {
        RustString(ptr: __swift_bridge__$CorsConfig$expose_headers(ptr))
    }

    public func maxAge() -> Optional<UInt32> {
        __swift_bridge__$CorsConfig$max_age(ptr).intoSwiftRepr()
    }

    public func allowCredentials() -> Optional<Bool> {
        __swift_bridge__$CorsConfig$allow_credentials(ptr).intoSwiftRepr()
    }
}
extension CorsConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_CorsConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_CorsConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: CorsConfig) {
        __swift_bridge__$Vec_CorsConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_CorsConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (CorsConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<CorsConfigRef> {
        let pointer = __swift_bridge__$Vec_CorsConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return CorsConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<CorsConfigRefMut> {
        let pointer = __swift_bridge__$Vec_CorsConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return CorsConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<CorsConfigRef> {
        UnsafePointer<CorsConfigRef>(OpaquePointer(__swift_bridge__$Vec_CorsConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_CorsConfig$len(vecPtr)
    }
}


public class FullSchemaConfig: FullSchemaConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FullSchemaConfig$_free(ptr)
        }
    }
}
extension FullSchemaConfig {
    public convenience init(_ introspection_enabled: Bool, _ complexity_limit: Optional<UInt>, _ depth_limit: Optional<UInt>) {
        self.init(ptr: __swift_bridge__$FullSchemaConfig$new(introspection_enabled, complexity_limit.intoFfiRepr(), depth_limit.intoFfiRepr()))
    }
}
public class FullSchemaConfigRefMut: FullSchemaConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FullSchemaConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FullSchemaConfigRef {
    public func introspectionEnabled() -> Bool {
        __swift_bridge__$FullSchemaConfig$introspection_enabled(ptr)
    }

    public func complexityLimit() -> Optional<UInt> {
        __swift_bridge__$FullSchemaConfig$complexity_limit(ptr).intoSwiftRepr()
    }

    public func depthLimit() -> Optional<UInt> {
        __swift_bridge__$FullSchemaConfig$depth_limit(ptr).intoSwiftRepr()
    }
}
extension FullSchemaConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FullSchemaConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FullSchemaConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FullSchemaConfig) {
        __swift_bridge__$Vec_FullSchemaConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FullSchemaConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FullSchemaConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FullSchemaConfigRef> {
        let pointer = __swift_bridge__$Vec_FullSchemaConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FullSchemaConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FullSchemaConfigRefMut> {
        let pointer = __swift_bridge__$Vec_FullSchemaConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FullSchemaConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FullSchemaConfigRef> {
        UnsafePointer<FullSchemaConfigRef>(OpaquePointer(__swift_bridge__$Vec_FullSchemaConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FullSchemaConfig$len(vecPtr)
    }
}


public class GraphQLRouteConfig: GraphQLRouteConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$GraphQLRouteConfig$_free(ptr)
        }
    }
}
public class GraphQLRouteConfigRefMut: GraphQLRouteConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class GraphQLRouteConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension GraphQLRouteConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_GraphQLRouteConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_GraphQLRouteConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: GraphQLRouteConfig) {
        __swift_bridge__$Vec_GraphQLRouteConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_GraphQLRouteConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (GraphQLRouteConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<GraphQLRouteConfigRef> {
        let pointer = __swift_bridge__$Vec_GraphQLRouteConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return GraphQLRouteConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<GraphQLRouteConfigRefMut> {
        let pointer = __swift_bridge__$Vec_GraphQLRouteConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return GraphQLRouteConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<GraphQLRouteConfigRef> {
        UnsafePointer<GraphQLRouteConfigRef>(OpaquePointer(__swift_bridge__$Vec_GraphQLRouteConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_GraphQLRouteConfig$len(vecPtr)
    }
}


public class HealthConfig: HealthConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$HealthConfig$_free(ptr)
        }
    }
}
extension HealthConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ liveness_path: GenericIntoRustString, _ readiness_path: GenericIntoRustString, _ check_timeout_ms: Optional<UInt64>) {
        self.init(ptr: __swift_bridge__$HealthConfig$new({ let rustString = liveness_path.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = readiness_path.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), check_timeout_ms.intoFfiRepr()))
    }
}
public class HealthConfigRefMut: HealthConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class HealthConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension HealthConfigRef {
    public func livenessPath() -> RustString {
        RustString(ptr: __swift_bridge__$HealthConfig$liveness_path(ptr))
    }

    public func readinessPath() -> RustString {
        RustString(ptr: __swift_bridge__$HealthConfig$readiness_path(ptr))
    }

    public func checkTimeoutMs() -> Optional<UInt64> {
        __swift_bridge__$HealthConfig$check_timeout_ms(ptr).intoSwiftRepr()
    }
}
extension HealthConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_HealthConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_HealthConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: HealthConfig) {
        __swift_bridge__$Vec_HealthConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_HealthConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (HealthConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<HealthConfigRef> {
        let pointer = __swift_bridge__$Vec_HealthConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return HealthConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<HealthConfigRefMut> {
        let pointer = __swift_bridge__$Vec_HealthConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return HealthConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<HealthConfigRef> {
        UnsafePointer<HealthConfigRef>(OpaquePointer(__swift_bridge__$Vec_HealthConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_HealthConfig$len(vecPtr)
    }
}


public class HstsConfig: HstsConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$HstsConfig$_free(ptr)
        }
    }
}
extension HstsConfig {
    public convenience init(_ max_age_secs: UInt64, _ include_subdomains: Bool, _ preload: Bool) {
        self.init(ptr: __swift_bridge__$HstsConfig$new(max_age_secs, include_subdomains, preload))
    }
}
public class HstsConfigRefMut: HstsConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class HstsConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension HstsConfigRef {
    public func maxAgeSecs() -> UInt64 {
        __swift_bridge__$HstsConfig$max_age_secs(ptr)
    }

    public func includeSubdomains() -> Bool {
        __swift_bridge__$HstsConfig$include_subdomains(ptr)
    }

    public func preload() -> Bool {
        __swift_bridge__$HstsConfig$preload(ptr)
    }
}
extension HstsConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_HstsConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_HstsConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: HstsConfig) {
        __swift_bridge__$Vec_HstsConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_HstsConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (HstsConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<HstsConfigRef> {
        let pointer = __swift_bridge__$Vec_HstsConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return HstsConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<HstsConfigRefMut> {
        let pointer = __swift_bridge__$Vec_HstsConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return HstsConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<HstsConfigRef> {
        UnsafePointer<HstsConfigRef>(OpaquePointer(__swift_bridge__$Vec_HstsConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_HstsConfig$len(vecPtr)
    }
}


public class JsonRpcConfig: JsonRpcConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$JsonRpcConfig$_free(ptr)
        }
    }
}
extension JsonRpcConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ enabled: Bool, _ endpoint_path: GenericIntoRustString, _ enable_batch: Bool, _ max_batch_size: UInt) {
        self.init(ptr: __swift_bridge__$JsonRpcConfig$new(enabled, { let rustString = endpoint_path.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), enable_batch, max_batch_size))
    }
}
public class JsonRpcConfigRefMut: JsonRpcConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class JsonRpcConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension JsonRpcConfigRef {
    public func enabled() -> Bool {
        __swift_bridge__$JsonRpcConfig$enabled(ptr)
    }

    public func endpointPath() -> RustString {
        RustString(ptr: __swift_bridge__$JsonRpcConfig$endpoint_path(ptr))
    }

    public func enableBatch() -> Bool {
        __swift_bridge__$JsonRpcConfig$enable_batch(ptr)
    }

    public func maxBatchSize() -> UInt {
        __swift_bridge__$JsonRpcConfig$max_batch_size(ptr)
    }
}
extension JsonRpcConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_JsonRpcConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_JsonRpcConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: JsonRpcConfig) {
        __swift_bridge__$Vec_JsonRpcConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_JsonRpcConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (JsonRpcConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JsonRpcConfigRef> {
        let pointer = __swift_bridge__$Vec_JsonRpcConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JsonRpcConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JsonRpcConfigRefMut> {
        let pointer = __swift_bridge__$Vec_JsonRpcConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JsonRpcConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<JsonRpcConfigRef> {
        UnsafePointer<JsonRpcConfigRef>(OpaquePointer(__swift_bridge__$Vec_JsonRpcConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_JsonRpcConfig$len(vecPtr)
    }
}


public class JsonRpcMethodInfo: JsonRpcMethodInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$JsonRpcMethodInfo$_free(ptr)
        }
    }
}
public class JsonRpcMethodInfoRefMut: JsonRpcMethodInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class JsonRpcMethodInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension JsonRpcMethodInfoRef {
    public func methodName() -> RustString {
        RustString(ptr: __swift_bridge__$JsonRpcMethodInfo$method_name(ptr))
    }

    public func description() -> Optional<RustString> {
        { let val = __swift_bridge__$JsonRpcMethodInfo$description(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func paramsSchema() -> Optional<RustString> {
        { let val = __swift_bridge__$JsonRpcMethodInfo$params_schema(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func resultSchema() -> Optional<RustString> {
        { let val = __swift_bridge__$JsonRpcMethodInfo$result_schema(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func deprecated() -> Bool {
        __swift_bridge__$JsonRpcMethodInfo$deprecated(ptr)
    }

    public func __alef_owned_vec_tags() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$JsonRpcMethodInfo$tags(ptr))
    }
}
extension JsonRpcMethodInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_JsonRpcMethodInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_JsonRpcMethodInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: JsonRpcMethodInfo) {
        __swift_bridge__$Vec_JsonRpcMethodInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_JsonRpcMethodInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (JsonRpcMethodInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JsonRpcMethodInfoRef> {
        let pointer = __swift_bridge__$Vec_JsonRpcMethodInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JsonRpcMethodInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JsonRpcMethodInfoRefMut> {
        let pointer = __swift_bridge__$Vec_JsonRpcMethodInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JsonRpcMethodInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<JsonRpcMethodInfoRef> {
        UnsafePointer<JsonRpcMethodInfoRef>(OpaquePointer(__swift_bridge__$Vec_JsonRpcMethodInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_JsonRpcMethodInfo$len(vecPtr)
    }
}


public class JwtConfig: JwtConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$JwtConfig$_free(ptr)
        }
    }
}
extension JwtConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ algorithm: JwtAlgorithm, _ key: Optional<JwtKeySource>, _ audience: RustVec<GenericIntoRustString>, _ issuer: Optional<GenericIntoRustString>, _ leeway_secs: UInt64) {
        self.init(ptr: __swift_bridge__$JwtConfig$new({algorithm.isOwned = false; return algorithm.ptr;}(), { if let val = key { val.isOwned = false; return val.ptr } else { return nil } }(), { let val = audience; val.isOwned = false; return val.ptr }(), { if let rustString = optionalStringIntoRustString(issuer) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), leeway_secs))
    }
}
public class JwtConfigRefMut: JwtConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class JwtConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension JwtConfigRef {
    public func algorithm() -> RustString {
        RustString(ptr: __swift_bridge__$JwtConfig$algorithm(ptr))
    }

    public func key() -> Optional<RustString> {
        { let val = __swift_bridge__$JwtConfig$key(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_audience() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$JwtConfig$audience(ptr))
    }

    public func issuer() -> Optional<RustString> {
        { let val = __swift_bridge__$JwtConfig$issuer(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func leewaySecs() -> UInt64 {
        __swift_bridge__$JwtConfig$leeway_secs(ptr)
    }
}
extension JwtConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_JwtConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_JwtConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: JwtConfig) {
        __swift_bridge__$Vec_JwtConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_JwtConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (JwtConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtConfigRef> {
        let pointer = __swift_bridge__$Vec_JwtConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtConfigRefMut> {
        let pointer = __swift_bridge__$Vec_JwtConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<JwtConfigRef> {
        UnsafePointer<JwtConfigRef>(OpaquePointer(__swift_bridge__$Vec_JwtConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_JwtConfig$len(vecPtr)
    }
}


public class LicenseInfo: LicenseInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$LicenseInfo$_free(ptr)
        }
    }
}
public class LicenseInfoRefMut: LicenseInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class LicenseInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension LicenseInfoRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$LicenseInfo$name(ptr))
    }

    public func url() -> Optional<RustString> {
        { let val = __swift_bridge__$LicenseInfo$url(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension LicenseInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_LicenseInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_LicenseInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: LicenseInfo) {
        __swift_bridge__$Vec_LicenseInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_LicenseInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (LicenseInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LicenseInfoRef> {
        let pointer = __swift_bridge__$Vec_LicenseInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LicenseInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LicenseInfoRefMut> {
        let pointer = __swift_bridge__$Vec_LicenseInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LicenseInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<LicenseInfoRef> {
        UnsafePointer<LicenseInfoRef>(OpaquePointer(__swift_bridge__$Vec_LicenseInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_LicenseInfo$len(vecPtr)
    }
}


public class LifecycleHookRef: LifecycleHookRefRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$LifecycleHookRef$_free(ptr)
        }
    }
}
extension LifecycleHookRef {
    public convenience init<GenericIntoRustString: IntoRustString>(_ name: GenericIntoRustString, _ handler: GenericIntoRustString, _ dependencies: RustVec<GenericIntoRustString>, _ config: Optional<GenericIntoRustString>, _ order: Optional<UInt32>) {
        self.init(ptr: __swift_bridge__$LifecycleHookRef$new({ let rustString = name.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = handler.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let val = dependencies; val.isOwned = false; return val.ptr }(), { if let rustString = optionalStringIntoRustString(config) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), order.intoFfiRepr()))
    }
}
public class LifecycleHookRefRefMut: LifecycleHookRefRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class LifecycleHookRefRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension LifecycleHookRefRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$LifecycleHookRef$name(ptr))
    }

    public func handler() -> RustString {
        RustString(ptr: __swift_bridge__$LifecycleHookRef$handler(ptr))
    }

    public func __alef_owned_vec_dependencies() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$LifecycleHookRef$dependencies(ptr))
    }

    public func config() -> Optional<RustString> {
        { let val = __swift_bridge__$LifecycleHookRef$config(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func order() -> Optional<UInt32> {
        __swift_bridge__$LifecycleHookRef$order(ptr).intoSwiftRepr()
    }
}
extension LifecycleHookRef: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_LifecycleHookRef$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_LifecycleHookRef$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: LifecycleHookRef) {
        __swift_bridge__$Vec_LifecycleHookRef$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_LifecycleHookRef$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (LifecycleHookRef(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHookRefRef> {
        let pointer = __swift_bridge__$Vec_LifecycleHookRef$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHookRefRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHookRefRefMut> {
        let pointer = __swift_bridge__$Vec_LifecycleHookRef$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHookRefRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<LifecycleHookRefRef> {
        UnsafePointer<LifecycleHookRefRef>(OpaquePointer(__swift_bridge__$Vec_LifecycleHookRef$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_LifecycleHookRef$len(vecPtr)
    }
}


public class LifecycleHooksConfig: LifecycleHooksConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$LifecycleHooksConfig$_free(ptr)
        }
    }
}
extension LifecycleHooksConfig {
    public convenience init(_ on_request: RustVec<LifecycleHookRef>, _ pre_validation: RustVec<LifecycleHookRef>, _ pre_handler: RustVec<LifecycleHookRef>, _ on_response: RustVec<LifecycleHookRef>, _ on_error: RustVec<LifecycleHookRef>) {
        self.init(ptr: __swift_bridge__$LifecycleHooksConfig$new({ let val = on_request; val.isOwned = false; return val.ptr }(), { let val = pre_validation; val.isOwned = false; return val.ptr }(), { let val = pre_handler; val.isOwned = false; return val.ptr }(), { let val = on_response; val.isOwned = false; return val.ptr }(), { let val = on_error; val.isOwned = false; return val.ptr }()))
    }
}
public class LifecycleHooksConfigRefMut: LifecycleHooksConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class LifecycleHooksConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension LifecycleHooksConfigRef {
    public func __alef_owned_vec_on_request() -> RustVec<LifecycleHookRef> {
        RustVec(ptr: __swift_bridge__$LifecycleHooksConfig$on_request(ptr))
    }

    public func __alef_owned_vec_pre_validation() -> RustVec<LifecycleHookRef> {
        RustVec(ptr: __swift_bridge__$LifecycleHooksConfig$pre_validation(ptr))
    }

    public func __alef_owned_vec_pre_handler() -> RustVec<LifecycleHookRef> {
        RustVec(ptr: __swift_bridge__$LifecycleHooksConfig$pre_handler(ptr))
    }

    public func __alef_owned_vec_on_response() -> RustVec<LifecycleHookRef> {
        RustVec(ptr: __swift_bridge__$LifecycleHooksConfig$on_response(ptr))
    }

    public func __alef_owned_vec_on_error() -> RustVec<LifecycleHookRef> {
        RustVec(ptr: __swift_bridge__$LifecycleHooksConfig$on_error(ptr))
    }
}
extension LifecycleHooksConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_LifecycleHooksConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_LifecycleHooksConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: LifecycleHooksConfig) {
        __swift_bridge__$Vec_LifecycleHooksConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_LifecycleHooksConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (LifecycleHooksConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHooksConfigRef> {
        let pointer = __swift_bridge__$Vec_LifecycleHooksConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHooksConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHooksConfigRefMut> {
        let pointer = __swift_bridge__$Vec_LifecycleHooksConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHooksConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<LifecycleHooksConfigRef> {
        UnsafePointer<LifecycleHooksConfigRef>(OpaquePointer(__swift_bridge__$Vec_LifecycleHooksConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_LifecycleHooksConfig$len(vecPtr)
    }
}


public class MultipartConfig: MultipartConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$MultipartConfig$_free(ptr)
        }
    }
}
extension MultipartConfig {
    public convenience init(_ max_parts: Optional<UInt32>, _ max_part_size: Optional<UInt64>, _ max_field_size: Optional<UInt64>, _ max_filename_length: Optional<UInt32>) {
        self.init(ptr: __swift_bridge__$MultipartConfig$new(max_parts.intoFfiRepr(), max_part_size.intoFfiRepr(), max_field_size.intoFfiRepr(), max_filename_length.intoFfiRepr()))
    }
}
public class MultipartConfigRefMut: MultipartConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class MultipartConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension MultipartConfigRef {
    public func maxParts() -> Optional<UInt32> {
        __swift_bridge__$MultipartConfig$max_parts(ptr).intoSwiftRepr()
    }

    public func maxPartSize() -> Optional<UInt64> {
        __swift_bridge__$MultipartConfig$max_part_size(ptr).intoSwiftRepr()
    }

    public func maxFieldSize() -> Optional<UInt64> {
        __swift_bridge__$MultipartConfig$max_field_size(ptr).intoSwiftRepr()
    }

    public func maxFilenameLength() -> Optional<UInt32> {
        __swift_bridge__$MultipartConfig$max_filename_length(ptr).intoSwiftRepr()
    }
}
extension MultipartConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_MultipartConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_MultipartConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: MultipartConfig) {
        __swift_bridge__$Vec_MultipartConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_MultipartConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (MultipartConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<MultipartConfigRef> {
        let pointer = __swift_bridge__$Vec_MultipartConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return MultipartConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<MultipartConfigRefMut> {
        let pointer = __swift_bridge__$Vec_MultipartConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return MultipartConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<MultipartConfigRef> {
        UnsafePointer<MultipartConfigRef>(OpaquePointer(__swift_bridge__$Vec_MultipartConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_MultipartConfig$len(vecPtr)
    }
}


public class OpenApiConfig: OpenApiConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$OpenApiConfig$_free(ptr)
        }
    }
}
public class OpenApiConfigRefMut: OpenApiConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class OpenApiConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension OpenApiConfigRef {
    public func enabled() -> Bool {
        __swift_bridge__$OpenApiConfig$enabled(ptr)
    }

    public func title() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$title(ptr))
    }

    public func version() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$version(ptr))
    }

    public func description() -> Optional<RustString> {
        { let val = __swift_bridge__$OpenApiConfig$description(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func swaggerUiPath() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$swagger_ui_path(ptr))
    }

    public func redocPath() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$redoc_path(ptr))
    }

    public func openapiJsonPath() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$openapi_json_path(ptr))
    }

    public func contact() -> Optional<ContactInfo> {
        { let val = __swift_bridge__$OpenApiConfig$contact(ptr); if val != nil { return ContactInfo(ptr: val!) } else { return nil } }()
    }

    public func license() -> Optional<LicenseInfo> {
        { let val = __swift_bridge__$OpenApiConfig$license(ptr); if val != nil { return LicenseInfo(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_servers() -> RustVec<ServerInfo> {
        RustVec(ptr: __swift_bridge__$OpenApiConfig$servers(ptr))
    }

    public func securitySchemes() -> RustString {
        RustString(ptr: __swift_bridge__$OpenApiConfig$security_schemes(ptr))
    }
}
extension OpenApiConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_OpenApiConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_OpenApiConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: OpenApiConfig) {
        __swift_bridge__$Vec_OpenApiConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_OpenApiConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (OpenApiConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<OpenApiConfigRef> {
        let pointer = __swift_bridge__$Vec_OpenApiConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return OpenApiConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<OpenApiConfigRefMut> {
        let pointer = __swift_bridge__$Vec_OpenApiConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return OpenApiConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<OpenApiConfigRef> {
        UnsafePointer<OpenApiConfigRef>(OpaquePointer(__swift_bridge__$Vec_OpenApiConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_OpenApiConfig$len(vecPtr)
    }
}


public class ParseResult: ParseResultRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ParseResult$_free(ptr)
        }
    }
}
public class ParseResultRefMut: ParseResultRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ParseResultRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ParseResultRef {
    public func specVersion() -> RustString {
        RustString(ptr: __swift_bridge__$ParseResult$spec_version(ptr))
    }

    public func title() -> RustString {
        RustString(ptr: __swift_bridge__$ParseResult$title(ptr))
    }

    public func apiVersion() -> RustString {
        RustString(ptr: __swift_bridge__$ParseResult$api_version(ptr))
    }

    public func __alef_owned_vec_channels() -> RustVec<ParsedChannel> {
        RustVec(ptr: __swift_bridge__$ParseResult$channels(ptr))
    }

    public func __alef_owned_vec_operations() -> RustVec<ParsedOperation> {
        RustVec(ptr: __swift_bridge__$ParseResult$operations(ptr))
    }

    public func __alef_owned_vec_messages() -> RustVec<ParsedMessage> {
        RustVec(ptr: __swift_bridge__$ParseResult$messages(ptr))
    }
}
extension ParseResult: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ParseResult$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ParseResult$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ParseResult) {
        __swift_bridge__$Vec_ParseResult$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ParseResult$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ParseResult(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParseResultRef> {
        let pointer = __swift_bridge__$Vec_ParseResult$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParseResultRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParseResultRefMut> {
        let pointer = __swift_bridge__$Vec_ParseResult$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParseResultRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ParseResultRef> {
        UnsafePointer<ParseResultRef>(OpaquePointer(__swift_bridge__$Vec_ParseResult$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ParseResult$len(vecPtr)
    }
}


public class ParsedChannel: ParsedChannelRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ParsedChannel$_free(ptr)
        }
    }
}
public class ParsedChannelRefMut: ParsedChannelRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ParsedChannelRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ParsedChannelRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedChannel$name(ptr))
    }

    public func address() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedChannel$address(ptr))
    }

    public func __alef_owned_vec_messages() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ParsedChannel$messages(ptr))
    }

    public func bindings() -> Optional<RustString> {
        { let val = __swift_bridge__$ParsedChannel$bindings(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ParsedChannel: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ParsedChannel$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ParsedChannel$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ParsedChannel) {
        __swift_bridge__$Vec_ParsedChannel$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ParsedChannel$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ParsedChannel(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedChannelRef> {
        let pointer = __swift_bridge__$Vec_ParsedChannel$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedChannelRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedChannelRefMut> {
        let pointer = __swift_bridge__$Vec_ParsedChannel$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedChannelRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ParsedChannelRef> {
        UnsafePointer<ParsedChannelRef>(OpaquePointer(__swift_bridge__$Vec_ParsedChannel$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ParsedChannel$len(vecPtr)
    }
}


public class ParsedMessage: ParsedMessageRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ParsedMessage$_free(ptr)
        }
    }
}
public class ParsedMessageRefMut: ParsedMessageRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ParsedMessageRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ParsedMessageRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedMessage$name(ptr))
    }

    public func schema() -> Optional<RustString> {
        { let val = __swift_bridge__$ParsedMessage$schema(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ParsedMessage: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ParsedMessage$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ParsedMessage$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ParsedMessage) {
        __swift_bridge__$Vec_ParsedMessage$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ParsedMessage$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ParsedMessage(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedMessageRef> {
        let pointer = __swift_bridge__$Vec_ParsedMessage$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedMessageRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedMessageRefMut> {
        let pointer = __swift_bridge__$Vec_ParsedMessage$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedMessageRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ParsedMessageRef> {
        UnsafePointer<ParsedMessageRef>(OpaquePointer(__swift_bridge__$Vec_ParsedMessage$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ParsedMessage$len(vecPtr)
    }
}


public class ParsedOperation: ParsedOperationRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ParsedOperation$_free(ptr)
        }
    }
}
public class ParsedOperationRefMut: ParsedOperationRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ParsedOperationRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ParsedOperationRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedOperation$name(ptr))
    }

    public func action() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedOperation$action(ptr))
    }

    public func channel() -> RustString {
        RustString(ptr: __swift_bridge__$ParsedOperation$channel(ptr))
    }
}
extension ParsedOperation: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ParsedOperation$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ParsedOperation$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ParsedOperation) {
        __swift_bridge__$Vec_ParsedOperation$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ParsedOperation$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ParsedOperation(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedOperationRef> {
        let pointer = __swift_bridge__$Vec_ParsedOperation$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedOperationRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ParsedOperationRefMut> {
        let pointer = __swift_bridge__$Vec_ParsedOperation$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ParsedOperationRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ParsedOperationRef> {
        UnsafePointer<ParsedOperationRef>(OpaquePointer(__swift_bridge__$Vec_ParsedOperation$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ParsedOperation$len(vecPtr)
    }
}


public class ProblemDetails: ProblemDetailsRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ProblemDetails$_free(ptr)
        }
    }
}
public class ProblemDetailsRefMut: ProblemDetailsRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ProblemDetailsRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ProblemDetailsRef {
    public func typeUri() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemDetails$type_uri(ptr))
    }

    public func title() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemDetails$title(ptr))
    }

    public func status() -> UInt16 {
        __swift_bridge__$ProblemDetails$status(ptr)
    }

    public func detail() -> Optional<RustString> {
        { let val = __swift_bridge__$ProblemDetails$detail(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func instance() -> Optional<RustString> {
        { let val = __swift_bridge__$ProblemDetails$instance(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func code() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemDetails$code(ptr))
    }

    public func __alef_owned_vec_errors() -> RustVec<ProblemFieldError> {
        RustVec(ptr: __swift_bridge__$ProblemDetails$errors(ptr))
    }

    public func extensions() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemDetails$extensions(ptr))
    }
}
extension ProblemDetails: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ProblemDetails$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ProblemDetails$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ProblemDetails) {
        __swift_bridge__$Vec_ProblemDetails$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ProblemDetails$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ProblemDetails(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ProblemDetailsRef> {
        let pointer = __swift_bridge__$Vec_ProblemDetails$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ProblemDetailsRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ProblemDetailsRefMut> {
        let pointer = __swift_bridge__$Vec_ProblemDetails$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ProblemDetailsRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ProblemDetailsRef> {
        UnsafePointer<ProblemDetailsRef>(OpaquePointer(__swift_bridge__$Vec_ProblemDetails$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ProblemDetails$len(vecPtr)
    }
}


public class ProblemFieldError: ProblemFieldErrorRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ProblemFieldError$_free(ptr)
        }
    }
}
extension ProblemFieldError {
    public convenience init<GenericIntoRustString: IntoRustString>(_ error_type: GenericIntoRustString, _ loc: RustVec<GenericIntoRustString>, _ msg: GenericIntoRustString, _ input: Optional<GenericIntoRustString>, _ ctx: Optional<GenericIntoRustString>) {
        self.init(ptr: __swift_bridge__$ProblemFieldError$new({ let rustString = error_type.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let val = loc; val.isOwned = false; return val.ptr }(), { let rustString = msg.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { if let rustString = optionalStringIntoRustString(input) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), { if let rustString = optionalStringIntoRustString(ctx) { rustString.isOwned = false; return rustString.ptr } else { return nil } }()))
    }
}
public class ProblemFieldErrorRefMut: ProblemFieldErrorRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ProblemFieldErrorRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ProblemFieldErrorRef {
    public func errorType() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemFieldError$error_type(ptr))
    }

    public func __alef_owned_vec_loc() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ProblemFieldError$loc(ptr))
    }

    public func msg() -> RustString {
        RustString(ptr: __swift_bridge__$ProblemFieldError$msg(ptr))
    }

    public func input() -> Optional<RustString> {
        { let val = __swift_bridge__$ProblemFieldError$input(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func ctx() -> Optional<RustString> {
        { let val = __swift_bridge__$ProblemFieldError$ctx(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ProblemFieldError: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ProblemFieldError$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ProblemFieldError$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ProblemFieldError) {
        __swift_bridge__$Vec_ProblemFieldError$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ProblemFieldError$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ProblemFieldError(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ProblemFieldErrorRef> {
        let pointer = __swift_bridge__$Vec_ProblemFieldError$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ProblemFieldErrorRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ProblemFieldErrorRefMut> {
        let pointer = __swift_bridge__$Vec_ProblemFieldError$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ProblemFieldErrorRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ProblemFieldErrorRef> {
        UnsafePointer<ProblemFieldErrorRef>(OpaquePointer(__swift_bridge__$Vec_ProblemFieldError$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ProblemFieldError$len(vecPtr)
    }
}


public class QueryMutationConfig: QueryMutationConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$QueryMutationConfig$_free(ptr)
        }
    }
}
extension QueryMutationConfig {
    public convenience init(_ introspection_enabled: Bool, _ complexity_limit: Optional<UInt>, _ depth_limit: Optional<UInt>) {
        self.init(ptr: __swift_bridge__$QueryMutationConfig$new(introspection_enabled, complexity_limit.intoFfiRepr(), depth_limit.intoFfiRepr()))
    }
}
public class QueryMutationConfigRefMut: QueryMutationConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class QueryMutationConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension QueryMutationConfigRef {
    public func introspectionEnabled() -> Bool {
        __swift_bridge__$QueryMutationConfig$introspection_enabled(ptr)
    }

    public func complexityLimit() -> Optional<UInt> {
        __swift_bridge__$QueryMutationConfig$complexity_limit(ptr).intoSwiftRepr()
    }

    public func depthLimit() -> Optional<UInt> {
        __swift_bridge__$QueryMutationConfig$depth_limit(ptr).intoSwiftRepr()
    }
}
extension QueryMutationConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_QueryMutationConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_QueryMutationConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: QueryMutationConfig) {
        __swift_bridge__$Vec_QueryMutationConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_QueryMutationConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (QueryMutationConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<QueryMutationConfigRef> {
        let pointer = __swift_bridge__$Vec_QueryMutationConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return QueryMutationConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<QueryMutationConfigRefMut> {
        let pointer = __swift_bridge__$Vec_QueryMutationConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return QueryMutationConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<QueryMutationConfigRef> {
        UnsafePointer<QueryMutationConfigRef>(OpaquePointer(__swift_bridge__$Vec_QueryMutationConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_QueryMutationConfig$len(vecPtr)
    }
}


public class QueryOnlyConfig: QueryOnlyConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$QueryOnlyConfig$_free(ptr)
        }
    }
}
extension QueryOnlyConfig {
    public convenience init(_ introspection_enabled: Bool, _ complexity_limit: Optional<UInt>, _ depth_limit: Optional<UInt>) {
        self.init(ptr: __swift_bridge__$QueryOnlyConfig$new(introspection_enabled, complexity_limit.intoFfiRepr(), depth_limit.intoFfiRepr()))
    }
}
public class QueryOnlyConfigRefMut: QueryOnlyConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class QueryOnlyConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension QueryOnlyConfigRef {
    public func introspectionEnabled() -> Bool {
        __swift_bridge__$QueryOnlyConfig$introspection_enabled(ptr)
    }

    public func complexityLimit() -> Optional<UInt> {
        __swift_bridge__$QueryOnlyConfig$complexity_limit(ptr).intoSwiftRepr()
    }

    public func depthLimit() -> Optional<UInt> {
        __swift_bridge__$QueryOnlyConfig$depth_limit(ptr).intoSwiftRepr()
    }
}
extension QueryOnlyConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_QueryOnlyConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_QueryOnlyConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: QueryOnlyConfig) {
        __swift_bridge__$Vec_QueryOnlyConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_QueryOnlyConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (QueryOnlyConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<QueryOnlyConfigRef> {
        let pointer = __swift_bridge__$Vec_QueryOnlyConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return QueryOnlyConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<QueryOnlyConfigRefMut> {
        let pointer = __swift_bridge__$Vec_QueryOnlyConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return QueryOnlyConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<QueryOnlyConfigRef> {
        UnsafePointer<QueryOnlyConfigRef>(OpaquePointer(__swift_bridge__$Vec_QueryOnlyConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_QueryOnlyConfig$len(vecPtr)
    }
}


public class RateLimitConfig: RateLimitConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$RateLimitConfig$_free(ptr)
        }
    }
}
extension RateLimitConfig {
    public convenience init(_ requests: UInt32, _ period_ms: UInt64, _ burst: Optional<UInt32>, _ key: RateLimitKey, _ max_keys: Optional<UInt32>, _ ipv6_prefix_length: Optional<UInt8>) {
        self.init(ptr: __swift_bridge__$RateLimitConfig$new(requests, period_ms, burst.intoFfiRepr(), {key.isOwned = false; return key.ptr;}(), max_keys.intoFfiRepr(), ipv6_prefix_length.intoFfiRepr()))
    }
}
public class RateLimitConfigRefMut: RateLimitConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class RateLimitConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension RateLimitConfigRef {
    public func requests() -> UInt32 {
        __swift_bridge__$RateLimitConfig$requests(ptr)
    }

    public func periodMs() -> UInt64 {
        __swift_bridge__$RateLimitConfig$period_ms(ptr)
    }

    public func burst() -> Optional<UInt32> {
        __swift_bridge__$RateLimitConfig$burst(ptr).intoSwiftRepr()
    }

    public func key() -> RustString {
        RustString(ptr: __swift_bridge__$RateLimitConfig$key(ptr))
    }

    public func maxKeys() -> Optional<UInt32> {
        __swift_bridge__$RateLimitConfig$max_keys(ptr).intoSwiftRepr()
    }

    public func ipv6PrefixLength() -> Optional<UInt8> {
        __swift_bridge__$RateLimitConfig$ipv6_prefix_length(ptr).intoSwiftRepr()
    }
}
extension RateLimitConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_RateLimitConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_RateLimitConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: RateLimitConfig) {
        __swift_bridge__$Vec_RateLimitConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_RateLimitConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (RateLimitConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RateLimitConfigRef> {
        let pointer = __swift_bridge__$Vec_RateLimitConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RateLimitConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RateLimitConfigRefMut> {
        let pointer = __swift_bridge__$Vec_RateLimitConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RateLimitConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<RateLimitConfigRef> {
        UnsafePointer<RateLimitConfigRef>(OpaquePointer(__swift_bridge__$Vec_RateLimitConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_RateLimitConfig$len(vecPtr)
    }
}


public class RequestIdConfig: RequestIdConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$RequestIdConfig$_free(ptr)
        }
    }
}
extension RequestIdConfig {
    public convenience init(_ enabled: Bool) {
        self.init(ptr: __swift_bridge__$RequestIdConfig$new(enabled))
    }
}
public class RequestIdConfigRefMut: RequestIdConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class RequestIdConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension RequestIdConfigRef {
    public func enabled() -> Bool {
        __swift_bridge__$RequestIdConfig$enabled(ptr)
    }
}
extension RequestIdConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_RequestIdConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_RequestIdConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: RequestIdConfig) {
        __swift_bridge__$Vec_RequestIdConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_RequestIdConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (RequestIdConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RequestIdConfigRef> {
        let pointer = __swift_bridge__$Vec_RequestIdConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RequestIdConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RequestIdConfigRefMut> {
        let pointer = __swift_bridge__$Vec_RequestIdConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RequestIdConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<RequestIdConfigRef> {
        UnsafePointer<RequestIdConfigRef>(OpaquePointer(__swift_bridge__$Vec_RequestIdConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_RequestIdConfig$len(vecPtr)
    }
}


public class Response: ResponseRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$Response$_free(ptr)
        }
    }
}
public class ResponseRefMut: ResponseRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ResponseRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ResponseRef {
    public func content() -> Optional<RustString> {
        { let val = __swift_bridge__$Response$content(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func statusCode() -> UInt16 {
        __swift_bridge__$Response$status_code(ptr)
    }

    public func headers() -> RustString {
        RustString(ptr: __swift_bridge__$Response$headers(ptr))
    }
}
extension Response: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_Response$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_Response$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Response) {
        __swift_bridge__$Vec_Response$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_Response$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (Response(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ResponseRef> {
        let pointer = __swift_bridge__$Vec_Response$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ResponseRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ResponseRefMut> {
        let pointer = __swift_bridge__$Vec_Response$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ResponseRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ResponseRef> {
        UnsafePointer<ResponseRef>(OpaquePointer(__swift_bridge__$Vec_Response$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_Response$len(vecPtr)
    }
}


public class RouteBuilder: RouteBuilderRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$RouteBuilder$_free(ptr)
        }
    }
}
public class RouteBuilderRefMut: RouteBuilderRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class RouteBuilderRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension RouteBuilder: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_RouteBuilder$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_RouteBuilder$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: RouteBuilder) {
        __swift_bridge__$Vec_RouteBuilder$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_RouteBuilder$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (RouteBuilder(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RouteBuilderRef> {
        let pointer = __swift_bridge__$Vec_RouteBuilder$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RouteBuilderRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RouteBuilderRefMut> {
        let pointer = __swift_bridge__$Vec_RouteBuilder$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RouteBuilderRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<RouteBuilderRef> {
        UnsafePointer<RouteBuilderRef>(OpaquePointer(__swift_bridge__$Vec_RouteBuilder$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_RouteBuilder$len(vecPtr)
    }
}


public class RouteHandlerPair: RouteHandlerPairRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$RouteHandlerPair$_free(ptr)
        }
    }
}
public class RouteHandlerPairRefMut: RouteHandlerPairRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class RouteHandlerPairRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension RouteHandlerPair: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_RouteHandlerPair$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_RouteHandlerPair$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: RouteHandlerPair) {
        __swift_bridge__$Vec_RouteHandlerPair$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_RouteHandlerPair$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (RouteHandlerPair(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RouteHandlerPairRef> {
        let pointer = __swift_bridge__$Vec_RouteHandlerPair$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RouteHandlerPairRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RouteHandlerPairRefMut> {
        let pointer = __swift_bridge__$Vec_RouteHandlerPair$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RouteHandlerPairRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<RouteHandlerPairRef> {
        UnsafePointer<RouteHandlerPairRef>(OpaquePointer(__swift_bridge__$Vec_RouteHandlerPair$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_RouteHandlerPair$len(vecPtr)
    }
}


public class SchemaConfig: SchemaConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$SchemaConfig$_free(ptr)
        }
    }
}
extension SchemaConfig {
    public convenience init(_ introspection_enabled: Bool, _ complexity_limit: Optional<UInt>, _ depth_limit: Optional<UInt>) {
        self.init(ptr: __swift_bridge__$SchemaConfig$new(introspection_enabled, complexity_limit.intoFfiRepr(), depth_limit.intoFfiRepr()))
    }
}
public class SchemaConfigRefMut: SchemaConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class SchemaConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension SchemaConfigRef {
    public func introspectionEnabled() -> Bool {
        __swift_bridge__$SchemaConfig$introspection_enabled(ptr)
    }

    public func complexityLimit() -> Optional<UInt> {
        __swift_bridge__$SchemaConfig$complexity_limit(ptr).intoSwiftRepr()
    }

    public func depthLimit() -> Optional<UInt> {
        __swift_bridge__$SchemaConfig$depth_limit(ptr).intoSwiftRepr()
    }
}
extension SchemaConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_SchemaConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_SchemaConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: SchemaConfig) {
        __swift_bridge__$Vec_SchemaConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_SchemaConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (SchemaConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SchemaConfigRef> {
        let pointer = __swift_bridge__$Vec_SchemaConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SchemaConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SchemaConfigRefMut> {
        let pointer = __swift_bridge__$Vec_SchemaConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SchemaConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<SchemaConfigRef> {
        UnsafePointer<SchemaConfigRef>(OpaquePointer(__swift_bridge__$Vec_SchemaConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_SchemaConfig$len(vecPtr)
    }
}


public class SecurityHeadersConfig: SecurityHeadersConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$SecurityHeadersConfig$_free(ptr)
        }
    }
}
extension SecurityHeadersConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ hsts: Optional<HstsConfig>, _ frame_options: Optional<FrameOptions>, _ frame_ancestors: RustVec<GenericIntoRustString>, _ referrer_policy: Optional<ReferrerPolicy>) {
        self.init(ptr: __swift_bridge__$SecurityHeadersConfig$new({ if let val = hsts { val.isOwned = false; return val.ptr } else { return nil } }(), { if let val = frame_options { val.isOwned = false; return val.ptr } else { return nil } }(), { let val = frame_ancestors; val.isOwned = false; return val.ptr }(), { if let val = referrer_policy { val.isOwned = false; return val.ptr } else { return nil } }()))
    }
}
public class SecurityHeadersConfigRefMut: SecurityHeadersConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class SecurityHeadersConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension SecurityHeadersConfigRef {
    public func hsts() -> Optional<HstsConfig> {
        { let val = __swift_bridge__$SecurityHeadersConfig$hsts(ptr); if val != nil { return HstsConfig(ptr: val!) } else { return nil } }()
    }

    public func frameOptions() -> Optional<RustString> {
        { let val = __swift_bridge__$SecurityHeadersConfig$frame_options(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_frame_ancestors() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$SecurityHeadersConfig$frame_ancestors(ptr))
    }

    public func referrerPolicy() -> Optional<RustString> {
        { let val = __swift_bridge__$SecurityHeadersConfig$referrer_policy(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension SecurityHeadersConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_SecurityHeadersConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_SecurityHeadersConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: SecurityHeadersConfig) {
        __swift_bridge__$Vec_SecurityHeadersConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_SecurityHeadersConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (SecurityHeadersConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SecurityHeadersConfigRef> {
        let pointer = __swift_bridge__$Vec_SecurityHeadersConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SecurityHeadersConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SecurityHeadersConfigRefMut> {
        let pointer = __swift_bridge__$Vec_SecurityHeadersConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SecurityHeadersConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<SecurityHeadersConfigRef> {
        UnsafePointer<SecurityHeadersConfigRef>(OpaquePointer(__swift_bridge__$Vec_SecurityHeadersConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_SecurityHeadersConfig$len(vecPtr)
    }
}


public class ServerConfig: ServerConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ServerConfig$_free(ptr)
        }
    }
}
extension ServerConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ host: GenericIntoRustString, _ port: UInt16, _ workers: UInt, _ enable_request_id: Bool, _ max_body_size: Optional<UInt>, _ header_read_timeout_ms: Optional<UInt64>, _ response_headers_timeout_ms: Optional<UInt64>, _ stream_idle_timeout_ms: Optional<UInt64>, _ max_connections: Optional<UInt32>, _ multipart: MultipartConfig, _ compression: Optional<CompressionConfig>, _ rate_limit: Optional<RateLimitConfig>, _ trusted_proxies: RustVec<GenericIntoRustString>, _ jwt_auth: Optional<JwtConfig>, _ api_key_auth: Optional<ApiKeyConfig>, _ public_routes: RustVec<GenericIntoRustString>, _ static_files: RustVec<StaticFilesConfig>, _ shutdown_timeout_ms: Optional<UInt64>, _ stop_accept_window_ms: Optional<UInt64>, _ handle_signals: Bool, _ asyncapi: Optional<AsyncApiConfig>, _ openapi: Optional<OpenApiConfig>, _ jsonrpc: Optional<JsonRpcConfig>, _ background_tasks: BackgroundTaskConfig, _ health: Optional<HealthConfig>, _ recorded_headers: RustVec<GenericIntoRustString>, _ expose_error_details: Bool, _ development: Bool, _ response_validation: ResponseValidationMode, _ security_headers: SecurityHeadersConfig, _ websocket: WebSocketConfig, _ sse: SseConfig) {
        self.init(ptr: __swift_bridge__$ServerConfig$new({ let rustString = host.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), port, workers, enable_request_id, max_body_size.intoFfiRepr(), header_read_timeout_ms.intoFfiRepr(), response_headers_timeout_ms.intoFfiRepr(), stream_idle_timeout_ms.intoFfiRepr(), max_connections.intoFfiRepr(), {multipart.isOwned = false; return multipart.ptr;}(), { if let val = compression { val.isOwned = false; return val.ptr } else { return nil } }(), { if let val = rate_limit { val.isOwned = false; return val.ptr } else { return nil } }(), { let val = trusted_proxies; val.isOwned = false; return val.ptr }(), { if let val = jwt_auth { val.isOwned = false; return val.ptr } else { return nil } }(), { if let val = api_key_auth { val.isOwned = false; return val.ptr } else { return nil } }(), { let val = public_routes; val.isOwned = false; return val.ptr }(), { let val = static_files; val.isOwned = false; return val.ptr }(), shutdown_timeout_ms.intoFfiRepr(), stop_accept_window_ms.intoFfiRepr(), handle_signals, { if let val = asyncapi { val.isOwned = false; return val.ptr } else { return nil } }(), { if let val = openapi { val.isOwned = false; return val.ptr } else { return nil } }(), { if let val = jsonrpc { val.isOwned = false; return val.ptr } else { return nil } }(), {background_tasks.isOwned = false; return background_tasks.ptr;}(), { if let val = health { val.isOwned = false; return val.ptr } else { return nil } }(), { let val = recorded_headers; val.isOwned = false; return val.ptr }(), expose_error_details, development, {response_validation.isOwned = false; return response_validation.ptr;}(), {security_headers.isOwned = false; return security_headers.ptr;}(), {websocket.isOwned = false; return websocket.ptr;}(), {sse.isOwned = false; return sse.ptr;}()))
    }
}
public class ServerConfigRefMut: ServerConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ServerConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ServerConfigRef {
    public func host() -> RustString {
        RustString(ptr: __swift_bridge__$ServerConfig$host(ptr))
    }

    public func port() -> UInt16 {
        __swift_bridge__$ServerConfig$port(ptr)
    }

    public func workers() -> UInt {
        __swift_bridge__$ServerConfig$workers(ptr)
    }

    public func enableRequestId() -> Bool {
        __swift_bridge__$ServerConfig$enable_request_id(ptr)
    }

    public func maxBodySize() -> Optional<UInt> {
        __swift_bridge__$ServerConfig$max_body_size(ptr).intoSwiftRepr()
    }

    public func headerReadTimeoutMs() -> Optional<UInt64> {
        __swift_bridge__$ServerConfig$header_read_timeout_ms(ptr).intoSwiftRepr()
    }

    public func responseHeadersTimeoutMs() -> Optional<UInt64> {
        __swift_bridge__$ServerConfig$response_headers_timeout_ms(ptr).intoSwiftRepr()
    }

    public func streamIdleTimeoutMs() -> Optional<UInt64> {
        __swift_bridge__$ServerConfig$stream_idle_timeout_ms(ptr).intoSwiftRepr()
    }

    public func maxConnections() -> Optional<UInt32> {
        __swift_bridge__$ServerConfig$max_connections(ptr).intoSwiftRepr()
    }

    public func multipart() -> MultipartConfig {
        MultipartConfig(ptr: __swift_bridge__$ServerConfig$multipart(ptr))
    }

    public func compression() -> Optional<CompressionConfig> {
        { let val = __swift_bridge__$ServerConfig$compression(ptr); if val != nil { return CompressionConfig(ptr: val!) } else { return nil } }()
    }

    public func rateLimit() -> Optional<RateLimitConfig> {
        { let val = __swift_bridge__$ServerConfig$rate_limit(ptr); if val != nil { return RateLimitConfig(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_trusted_proxies() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ServerConfig$trusted_proxies(ptr))
    }

    public func jwtAuth() -> Optional<JwtConfig> {
        { let val = __swift_bridge__$ServerConfig$jwt_auth(ptr); if val != nil { return JwtConfig(ptr: val!) } else { return nil } }()
    }

    public func apiKeyAuth() -> Optional<ApiKeyConfig> {
        { let val = __swift_bridge__$ServerConfig$api_key_auth(ptr); if val != nil { return ApiKeyConfig(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_public_routes() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ServerConfig$public_routes(ptr))
    }

    public func __alef_owned_vec_static_files() -> RustVec<StaticFilesConfig> {
        RustVec(ptr: __swift_bridge__$ServerConfig$static_files(ptr))
    }

    public func shutdownTimeoutMs() -> Optional<UInt64> {
        __swift_bridge__$ServerConfig$shutdown_timeout_ms(ptr).intoSwiftRepr()
    }

    public func stopAcceptWindowMs() -> Optional<UInt64> {
        __swift_bridge__$ServerConfig$stop_accept_window_ms(ptr).intoSwiftRepr()
    }

    public func handleSignals() -> Bool {
        __swift_bridge__$ServerConfig$handle_signals(ptr)
    }

    public func asyncapi() -> Optional<AsyncApiConfig> {
        { let val = __swift_bridge__$ServerConfig$asyncapi(ptr); if val != nil { return AsyncApiConfig(ptr: val!) } else { return nil } }()
    }

    public func openapi() -> Optional<OpenApiConfig> {
        { let val = __swift_bridge__$ServerConfig$openapi(ptr); if val != nil { return OpenApiConfig(ptr: val!) } else { return nil } }()
    }

    public func jsonrpc() -> Optional<JsonRpcConfig> {
        { let val = __swift_bridge__$ServerConfig$jsonrpc(ptr); if val != nil { return JsonRpcConfig(ptr: val!) } else { return nil } }()
    }

    public func backgroundTasks() -> BackgroundTaskConfig {
        BackgroundTaskConfig(ptr: __swift_bridge__$ServerConfig$background_tasks(ptr))
    }

    public func health() -> Optional<HealthConfig> {
        { let val = __swift_bridge__$ServerConfig$health(ptr); if val != nil { return HealthConfig(ptr: val!) } else { return nil } }()
    }

    public func __alef_owned_vec_recorded_headers() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$ServerConfig$recorded_headers(ptr))
    }

    public func exposeErrorDetails() -> Bool {
        __swift_bridge__$ServerConfig$expose_error_details(ptr)
    }

    public func development() -> Bool {
        __swift_bridge__$ServerConfig$development(ptr)
    }

    public func responseValidation() -> RustString {
        RustString(ptr: __swift_bridge__$ServerConfig$response_validation(ptr))
    }

    public func securityHeaders() -> SecurityHeadersConfig {
        SecurityHeadersConfig(ptr: __swift_bridge__$ServerConfig$security_headers(ptr))
    }

    public func websocket() -> WebSocketConfig {
        WebSocketConfig(ptr: __swift_bridge__$ServerConfig$websocket(ptr))
    }

    public func sse() -> SseConfig {
        SseConfig(ptr: __swift_bridge__$ServerConfig$sse(ptr))
    }
}
extension ServerConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ServerConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ServerConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ServerConfig) {
        __swift_bridge__$Vec_ServerConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ServerConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ServerConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ServerConfigRef> {
        let pointer = __swift_bridge__$Vec_ServerConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ServerConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ServerConfigRefMut> {
        let pointer = __swift_bridge__$Vec_ServerConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ServerConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ServerConfigRef> {
        UnsafePointer<ServerConfigRef>(OpaquePointer(__swift_bridge__$Vec_ServerConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ServerConfig$len(vecPtr)
    }
}


public class ServerInfo: ServerInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ServerInfo$_free(ptr)
        }
    }
}
public class ServerInfoRefMut: ServerInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ServerInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ServerInfoRef {
    public func url() -> RustString {
        RustString(ptr: __swift_bridge__$ServerInfo$url(ptr))
    }

    public func description() -> Optional<RustString> {
        { let val = __swift_bridge__$ServerInfo$description(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension ServerInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ServerInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ServerInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ServerInfo) {
        __swift_bridge__$Vec_ServerInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ServerInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ServerInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ServerInfoRef> {
        let pointer = __swift_bridge__$Vec_ServerInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ServerInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ServerInfoRefMut> {
        let pointer = __swift_bridge__$Vec_ServerInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ServerInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ServerInfoRef> {
        UnsafePointer<ServerInfoRef>(OpaquePointer(__swift_bridge__$Vec_ServerInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ServerInfo$len(vecPtr)
    }
}


public class SseConfig: SseConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$SseConfig$_free(ptr)
        }
    }
}
extension SseConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ keep_alive_ms: Optional<UInt64>, _ keep_alive_text: Optional<GenericIntoRustString>, _ buffer: Optional<UInt32>, _ max_connections: Optional<UInt32>) {
        self.init(ptr: __swift_bridge__$SseConfig$new(keep_alive_ms.intoFfiRepr(), { if let rustString = optionalStringIntoRustString(keep_alive_text) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), buffer.intoFfiRepr(), max_connections.intoFfiRepr()))
    }
}
public class SseConfigRefMut: SseConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class SseConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension SseConfigRef {
    public func keepAliveMs() -> Optional<UInt64> {
        __swift_bridge__$SseConfig$keep_alive_ms(ptr).intoSwiftRepr()
    }

    public func keepAliveText() -> Optional<RustString> {
        { let val = __swift_bridge__$SseConfig$keep_alive_text(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func buffer() -> Optional<UInt32> {
        __swift_bridge__$SseConfig$buffer(ptr).intoSwiftRepr()
    }

    public func maxConnections() -> Optional<UInt32> {
        __swift_bridge__$SseConfig$max_connections(ptr).intoSwiftRepr()
    }
}
extension SseConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_SseConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_SseConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: SseConfig) {
        __swift_bridge__$Vec_SseConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_SseConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (SseConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SseConfigRef> {
        let pointer = __swift_bridge__$Vec_SseConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SseConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SseConfigRefMut> {
        let pointer = __swift_bridge__$Vec_SseConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SseConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<SseConfigRef> {
        UnsafePointer<SseConfigRef>(OpaquePointer(__swift_bridge__$Vec_SseConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_SseConfig$len(vecPtr)
    }
}


public class StaticFilesConfig: StaticFilesConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$StaticFilesConfig$_free(ptr)
        }
    }
}
extension StaticFilesConfig {
    public convenience init<GenericIntoRustString: IntoRustString>(_ directory: GenericIntoRustString, _ route_prefix: GenericIntoRustString, _ index_file: Bool, _ cache_control: Optional<GenericIntoRustString>, _ allow_well_known: Bool, _ allow_external_symlinks: Bool) {
        self.init(ptr: __swift_bridge__$StaticFilesConfig$new({ let rustString = directory.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), { let rustString = route_prefix.intoRustString(); rustString.isOwned = false; return rustString.ptr }(), index_file, { if let rustString = optionalStringIntoRustString(cache_control) { rustString.isOwned = false; return rustString.ptr } else { return nil } }(), allow_well_known, allow_external_symlinks))
    }
}
public class StaticFilesConfigRefMut: StaticFilesConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class StaticFilesConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension StaticFilesConfigRef {
    public func directory() -> RustString {
        RustString(ptr: __swift_bridge__$StaticFilesConfig$directory(ptr))
    }

    public func routePrefix() -> RustString {
        RustString(ptr: __swift_bridge__$StaticFilesConfig$route_prefix(ptr))
    }

    public func indexFile() -> Bool {
        __swift_bridge__$StaticFilesConfig$index_file(ptr)
    }

    public func cacheControl() -> Optional<RustString> {
        { let val = __swift_bridge__$StaticFilesConfig$cache_control(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func allowWellKnown() -> Bool {
        __swift_bridge__$StaticFilesConfig$allow_well_known(ptr)
    }

    public func allowExternalSymlinks() -> Bool {
        __swift_bridge__$StaticFilesConfig$allow_external_symlinks(ptr)
    }
}
extension StaticFilesConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_StaticFilesConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_StaticFilesConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: StaticFilesConfig) {
        __swift_bridge__$Vec_StaticFilesConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_StaticFilesConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (StaticFilesConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<StaticFilesConfigRef> {
        let pointer = __swift_bridge__$Vec_StaticFilesConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return StaticFilesConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<StaticFilesConfigRefMut> {
        let pointer = __swift_bridge__$Vec_StaticFilesConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return StaticFilesConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<StaticFilesConfigRef> {
        UnsafePointer<StaticFilesConfigRef>(OpaquePointer(__swift_bridge__$Vec_StaticFilesConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_StaticFilesConfig$len(vecPtr)
    }
}


public class ToolInfo: ToolInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ToolInfo$_free(ptr)
        }
    }
}
public class ToolInfoRefMut: ToolInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ToolInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ToolInfoRef {
    public func name() -> RustString {
        RustString(ptr: __swift_bridge__$ToolInfo$name(ptr))
    }

    public func description() -> RustString {
        RustString(ptr: __swift_bridge__$ToolInfo$description(ptr))
    }

    public func title() -> Optional<RustString> {
        { let val = __swift_bridge__$ToolInfo$title(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func readOnly() -> Optional<Bool> {
        __swift_bridge__$ToolInfo$read_only(ptr).intoSwiftRepr()
    }

    public func destructive() -> Optional<Bool> {
        __swift_bridge__$ToolInfo$destructive(ptr).intoSwiftRepr()
    }

    public func idempotent() -> Optional<Bool> {
        __swift_bridge__$ToolInfo$idempotent(ptr).intoSwiftRepr()
    }

    public func flattenInput() -> Optional<Bool> {
        __swift_bridge__$ToolInfo$flatten_input(ptr).intoSwiftRepr()
    }
}
extension ToolInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ToolInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ToolInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ToolInfo) {
        __swift_bridge__$Vec_ToolInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ToolInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ToolInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ToolInfoRef> {
        let pointer = __swift_bridge__$Vec_ToolInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ToolInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ToolInfoRefMut> {
        let pointer = __swift_bridge__$Vec_ToolInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ToolInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ToolInfoRef> {
        UnsafePointer<ToolInfoRef>(OpaquePointer(__swift_bridge__$Vec_ToolInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ToolInfo$len(vecPtr)
    }
}


public class UploadFile: UploadFileRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$UploadFile$_free(ptr)
        }
    }
}
public class UploadFileRefMut: UploadFileRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class UploadFileRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension UploadFileRef {
    public func filename() -> RustString {
        RustString(ptr: __swift_bridge__$UploadFile$filename(ptr))
    }

    public func contentType() -> Optional<RustString> {
        { let val = __swift_bridge__$UploadFile$content_type(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }

    public func size() -> Optional<UInt> {
        __swift_bridge__$UploadFile$size(ptr).intoSwiftRepr()
    }

    public func content() -> RustVec<UInt8> {
        RustVec(ptr: __swift_bridge__$UploadFile$content(ptr))
    }

    public func contentEncoding() -> Optional<RustString> {
        { let val = __swift_bridge__$UploadFile$content_encoding(ptr); if val != nil { return RustString(ptr: val!) } else { return nil } }()
    }
}
extension UploadFile: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_UploadFile$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_UploadFile$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: UploadFile) {
        __swift_bridge__$Vec_UploadFile$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_UploadFile$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (UploadFile(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<UploadFileRef> {
        let pointer = __swift_bridge__$Vec_UploadFile$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return UploadFileRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<UploadFileRefMut> {
        let pointer = __swift_bridge__$Vec_UploadFile$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return UploadFileRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<UploadFileRef> {
        UnsafePointer<UploadFileRef>(OpaquePointer(__swift_bridge__$Vec_UploadFile$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_UploadFile$len(vecPtr)
    }
}


public class WebSocketConfig: WebSocketConfigRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$WebSocketConfig$_free(ptr)
        }
    }
}
public class WebSocketConfigRefMut: WebSocketConfigRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class WebSocketConfigRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension WebSocketConfigRef {
    public func maxFrameSize() -> Optional<UInt32> {
        __swift_bridge__$WebSocketConfig$max_frame_size(ptr).intoSwiftRepr()
    }

    public func maxMessageSize() -> Optional<UInt32> {
        __swift_bridge__$WebSocketConfig$max_message_size(ptr).intoSwiftRepr()
    }

    public func sendBuffer() -> Optional<UInt32> {
        __swift_bridge__$WebSocketConfig$send_buffer(ptr).intoSwiftRepr()
    }

    public func pingIntervalMs() -> Optional<UInt64> {
        __swift_bridge__$WebSocketConfig$ping_interval_ms(ptr).intoSwiftRepr()
    }

    public func maxConnections() -> Optional<UInt32> {
        __swift_bridge__$WebSocketConfig$max_connections(ptr).intoSwiftRepr()
    }

    public func allowedOrigins() -> RustString {
        RustString(ptr: __swift_bridge__$WebSocketConfig$allowed_origins(ptr))
    }

    public func __alef_owned_vec_subprotocols() -> RustVec<RustString> {
        RustVec(ptr: __swift_bridge__$WebSocketConfig$subprotocols(ptr))
    }
}
extension WebSocketConfig: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_WebSocketConfig$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_WebSocketConfig$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: WebSocketConfig) {
        __swift_bridge__$Vec_WebSocketConfig$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_WebSocketConfig$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (WebSocketConfig(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<WebSocketConfigRef> {
        let pointer = __swift_bridge__$Vec_WebSocketConfig$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return WebSocketConfigRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<WebSocketConfigRefMut> {
        let pointer = __swift_bridge__$Vec_WebSocketConfig$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return WebSocketConfigRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<WebSocketConfigRef> {
        UnsafePointer<WebSocketConfigRef>(OpaquePointer(__swift_bridge__$Vec_WebSocketConfig$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_WebSocketConfig$len(vecPtr)
    }
}


public class FrameOptions: FrameOptionsRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$FrameOptions$_free(ptr)
        }
    }
}
public class FrameOptionsRefMut: FrameOptionsRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class FrameOptionsRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension FrameOptionsRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$FrameOptions$to_string(ptr))
    }
}
extension FrameOptions: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_FrameOptions$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_FrameOptions$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: FrameOptions) {
        __swift_bridge__$Vec_FrameOptions$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_FrameOptions$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (FrameOptions(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FrameOptionsRef> {
        let pointer = __swift_bridge__$Vec_FrameOptions$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FrameOptionsRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<FrameOptionsRefMut> {
        let pointer = __swift_bridge__$Vec_FrameOptions$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return FrameOptionsRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<FrameOptionsRef> {
        UnsafePointer<FrameOptionsRef>(OpaquePointer(__swift_bridge__$Vec_FrameOptions$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_FrameOptions$len(vecPtr)
    }
}


public class JwtAlgorithm: JwtAlgorithmRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$JwtAlgorithm$_free(ptr)
        }
    }
}
public class JwtAlgorithmRefMut: JwtAlgorithmRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class JwtAlgorithmRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension JwtAlgorithmRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$JwtAlgorithm$to_string(ptr))
    }
}
extension JwtAlgorithm: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_JwtAlgorithm$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_JwtAlgorithm$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: JwtAlgorithm) {
        __swift_bridge__$Vec_JwtAlgorithm$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_JwtAlgorithm$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (JwtAlgorithm(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtAlgorithmRef> {
        let pointer = __swift_bridge__$Vec_JwtAlgorithm$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtAlgorithmRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtAlgorithmRefMut> {
        let pointer = __swift_bridge__$Vec_JwtAlgorithm$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtAlgorithmRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<JwtAlgorithmRef> {
        UnsafePointer<JwtAlgorithmRef>(OpaquePointer(__swift_bridge__$Vec_JwtAlgorithm$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_JwtAlgorithm$len(vecPtr)
    }
}


public class JwtKeySource: JwtKeySourceRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$JwtKeySource$_free(ptr)
        }
    }
}
public class JwtKeySourceRefMut: JwtKeySourceRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class JwtKeySourceRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension JwtKeySourceRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$JwtKeySource$to_string(ptr))
    }
}
extension JwtKeySource: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_JwtKeySource$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_JwtKeySource$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: JwtKeySource) {
        __swift_bridge__$Vec_JwtKeySource$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_JwtKeySource$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (JwtKeySource(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtKeySourceRef> {
        let pointer = __swift_bridge__$Vec_JwtKeySource$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtKeySourceRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<JwtKeySourceRefMut> {
        let pointer = __swift_bridge__$Vec_JwtKeySource$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return JwtKeySourceRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<JwtKeySourceRef> {
        UnsafePointer<JwtKeySourceRef>(OpaquePointer(__swift_bridge__$Vec_JwtKeySource$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_JwtKeySource$len(vecPtr)
    }
}


public class LifecycleHookPhase: LifecycleHookPhaseRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$LifecycleHookPhase$_free(ptr)
        }
    }
}
public class LifecycleHookPhaseRefMut: LifecycleHookPhaseRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class LifecycleHookPhaseRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension LifecycleHookPhaseRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$LifecycleHookPhase$to_string(ptr))
    }
}
extension LifecycleHookPhase: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_LifecycleHookPhase$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_LifecycleHookPhase$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: LifecycleHookPhase) {
        __swift_bridge__$Vec_LifecycleHookPhase$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_LifecycleHookPhase$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (LifecycleHookPhase(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHookPhaseRef> {
        let pointer = __swift_bridge__$Vec_LifecycleHookPhase$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHookPhaseRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<LifecycleHookPhaseRefMut> {
        let pointer = __swift_bridge__$Vec_LifecycleHookPhase$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return LifecycleHookPhaseRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<LifecycleHookPhaseRef> {
        UnsafePointer<LifecycleHookPhaseRef>(OpaquePointer(__swift_bridge__$Vec_LifecycleHookPhase$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_LifecycleHookPhase$len(vecPtr)
    }
}


public class Method: MethodRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$Method$_free(ptr)
        }
    }
}
public class MethodRefMut: MethodRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class MethodRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension MethodRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$Method$to_string(ptr))
    }
}
extension Method: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_Method$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_Method$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: Method) {
        __swift_bridge__$Vec_Method$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_Method$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (Method(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<MethodRef> {
        let pointer = __swift_bridge__$Vec_Method$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return MethodRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<MethodRefMut> {
        let pointer = __swift_bridge__$Vec_Method$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return MethodRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<MethodRef> {
        UnsafePointer<MethodRef>(OpaquePointer(__swift_bridge__$Vec_Method$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_Method$len(vecPtr)
    }
}


public class RateLimitKey: RateLimitKeyRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$RateLimitKey$_free(ptr)
        }
    }
}
public class RateLimitKeyRefMut: RateLimitKeyRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class RateLimitKeyRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension RateLimitKeyRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$RateLimitKey$to_string(ptr))
    }
}
extension RateLimitKey: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_RateLimitKey$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_RateLimitKey$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: RateLimitKey) {
        __swift_bridge__$Vec_RateLimitKey$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_RateLimitKey$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (RateLimitKey(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RateLimitKeyRef> {
        let pointer = __swift_bridge__$Vec_RateLimitKey$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RateLimitKeyRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<RateLimitKeyRefMut> {
        let pointer = __swift_bridge__$Vec_RateLimitKey$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return RateLimitKeyRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<RateLimitKeyRef> {
        UnsafePointer<RateLimitKeyRef>(OpaquePointer(__swift_bridge__$Vec_RateLimitKey$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_RateLimitKey$len(vecPtr)
    }
}


public class ReferrerPolicy: ReferrerPolicyRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ReferrerPolicy$_free(ptr)
        }
    }
}
public class ReferrerPolicyRefMut: ReferrerPolicyRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ReferrerPolicyRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ReferrerPolicyRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$ReferrerPolicy$to_string(ptr))
    }
}
extension ReferrerPolicy: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ReferrerPolicy$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ReferrerPolicy$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ReferrerPolicy) {
        __swift_bridge__$Vec_ReferrerPolicy$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ReferrerPolicy$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ReferrerPolicy(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ReferrerPolicyRef> {
        let pointer = __swift_bridge__$Vec_ReferrerPolicy$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ReferrerPolicyRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ReferrerPolicyRefMut> {
        let pointer = __swift_bridge__$Vec_ReferrerPolicy$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ReferrerPolicyRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ReferrerPolicyRef> {
        UnsafePointer<ReferrerPolicyRef>(OpaquePointer(__swift_bridge__$Vec_ReferrerPolicy$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ReferrerPolicy$len(vecPtr)
    }
}


public class ResponseValidationMode: ResponseValidationModeRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$ResponseValidationMode$_free(ptr)
        }
    }
}
public class ResponseValidationModeRefMut: ResponseValidationModeRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class ResponseValidationModeRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension ResponseValidationModeRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$ResponseValidationMode$to_string(ptr))
    }
}
extension ResponseValidationMode: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_ResponseValidationMode$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_ResponseValidationMode$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: ResponseValidationMode) {
        __swift_bridge__$Vec_ResponseValidationMode$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_ResponseValidationMode$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (ResponseValidationMode(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ResponseValidationModeRef> {
        let pointer = __swift_bridge__$Vec_ResponseValidationMode$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ResponseValidationModeRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<ResponseValidationModeRefMut> {
        let pointer = __swift_bridge__$Vec_ResponseValidationMode$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return ResponseValidationModeRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<ResponseValidationModeRef> {
        UnsafePointer<ResponseValidationModeRef>(OpaquePointer(__swift_bridge__$Vec_ResponseValidationMode$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_ResponseValidationMode$len(vecPtr)
    }
}


public class SecuritySchemeInfo: SecuritySchemeInfoRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$SecuritySchemeInfo$_free(ptr)
        }
    }
}
public class SecuritySchemeInfoRefMut: SecuritySchemeInfoRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class SecuritySchemeInfoRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension SecuritySchemeInfoRef {
    public func to_string() -> RustString {
        RustString(ptr: __swift_bridge__$SecuritySchemeInfo$to_string(ptr))
    }
}
extension SecuritySchemeInfo: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_SecuritySchemeInfo$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_SecuritySchemeInfo$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: SecuritySchemeInfo) {
        __swift_bridge__$Vec_SecuritySchemeInfo$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_SecuritySchemeInfo$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (SecuritySchemeInfo(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SecuritySchemeInfoRef> {
        let pointer = __swift_bridge__$Vec_SecuritySchemeInfo$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SecuritySchemeInfoRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<SecuritySchemeInfoRefMut> {
        let pointer = __swift_bridge__$Vec_SecuritySchemeInfo$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return SecuritySchemeInfoRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<SecuritySchemeInfoRef> {
        UnsafePointer<SecuritySchemeInfoRef>(OpaquePointer(__swift_bridge__$Vec_SecuritySchemeInfo$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_SecuritySchemeInfo$len(vecPtr)
    }
}


public class App: AppRefMut {
    public var isOwned: Bool = true

    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }

    deinit {
        if isOwned {
            __swift_bridge__$App$_free(ptr)
        }
    }
}
extension App {
    public convenience init() {
        self.init(ptr: __swift_bridge__$App$new())
    }
}
public class AppRefMut: AppRef {
    public override init(ptr: UnsafeMutableRawPointer) {
        super.init(ptr: ptr)
    }
}
public class AppRef {
    public var ptr: UnsafeMutableRawPointer

    public init(ptr: UnsafeMutableRawPointer) {
        self.ptr = ptr
    }
}
extension App: Vectorizable {
    public static func vecOfSelfNew() -> UnsafeMutableRawPointer {
        __swift_bridge__$Vec_App$new()
    }

    public static func vecOfSelfFree(vecPtr: UnsafeMutableRawPointer) {
        __swift_bridge__$Vec_App$drop(vecPtr)
    }

    public static func vecOfSelfPush(vecPtr: UnsafeMutableRawPointer, value: App) {
        __swift_bridge__$Vec_App$push(vecPtr, {value.isOwned = false; return value.ptr;}())
    }

    public static func vecOfSelfPop(vecPtr: UnsafeMutableRawPointer) -> Optional<Self> {
        let pointer = __swift_bridge__$Vec_App$pop(vecPtr)
        if pointer == nil {
            return nil
        } else {
            return (App(ptr: pointer!) as! Self)
        }
    }

    public static func vecOfSelfGet(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AppRef> {
        let pointer = __swift_bridge__$Vec_App$get(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AppRef(ptr: pointer!)
        }
    }

    public static func vecOfSelfGetMut(vecPtr: UnsafeMutableRawPointer, index: UInt) -> Optional<AppRefMut> {
        let pointer = __swift_bridge__$Vec_App$get_mut(vecPtr, index)
        if pointer == nil {
            return nil
        } else {
            return AppRefMut(ptr: pointer!)
        }
    }

    public static func vecOfSelfAsPtr(vecPtr: UnsafeMutableRawPointer) -> UnsafePointer<AppRef> {
        UnsafePointer<AppRef>(OpaquePointer(__swift_bridge__$Vec_App$as_ptr(vecPtr)))
    }

    public static func vecOfSelfLen(vecPtr: UnsafeMutableRawPointer) -> UInt {
        __swift_bridge__$Vec_App$len(vecPtr)
    }
}
