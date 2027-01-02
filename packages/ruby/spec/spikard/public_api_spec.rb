# frozen_string_literal: true

require_relative "../../lib/spikard"

# Snapshots of the public API. A change here is a change for users: list it in CHANGELOG.md.
RSpec.describe Spikard do
  let(:constants) do
    %i[
      ApiKeyConfig
      App
      AppError
      AsyncApiConfig
      AuthenticationError
      AuthorizationConfig
      AuthorizationError
      BackgroundJobMetadata
      BackgroundTaskConfig
      BuildingFailedError
      ComplexityLimitExceededError
      CompressionConfig
      ContactInfo
      Cookie
      CorsConfig
      DecodeError
      DepthLimitExceededError
      ExecutionError
      FullSchemaConfig
      GraphQLError
      GraphQLErrorInfo
      GraphQLRouteConfig
      GraphQLSubscriptionSnapshot
      HTTPError
      Header
      HealthConfig
      HstsConfig
      InternalError
      Introspection
      IntrospectionDisabledError
      InvalidInputError
      JsonError
      JsonRpcConfig
      JsonRpcMethodInfo
      JwtConfig
      JwtKeySource
      JwtKeySourceJwks
      JwtKeySourcePublicKeyPem
      JwtKeySourceSecret
      LicenseInfo
      LifecycleHookRef
      LifecycleHooksConfig
      LiveTestClient
      MultipartConfig
      NotFoundError
      OpenApiConfig
      ParseError
      ParseRequest
      ParseResult
      ParsedChannel
      ParsedMessage
      ParsedOperation
      Path
      ProblemCode
      ProblemDetails
      ProblemFieldError
      Query
      QueryMutationConfig
      QueryOnlyConfig
      RateLimitConfig
      RateLimitExceededError
      RequestHandlingError
      RequestIdConfig
      Response
      ResponseSnapshot
      RouteError
      SchemaBuildError
      SchemaConfig
      SchemaError
      SecurityHeadersConfig
      SecuritySchemeInfo
      SecuritySchemeInfoApiKey
      SecuritySchemeInfoHttp
      SerializationError
      ServerConfig
      ServerError
      ServerInfo
      SseConfig
      SseContext
      SseEvent
      StaticFilesConfig
      TestClient
      TestingSseEvent
      ToolInfo
      UploadFile
      VERSION
      ValidateRequest
      ValidationError
      ValidationResponse
      WebSocket
      WebSocketConfig
      WebSocketMessage
      WebSocketMessages
    ]
  end

  let(:app_methods) do
    {
      "add_route" => "method, path, handler, body_type:, middleware:, params:",
      "config" => "config",
      "connect" => "path, middleware:, params:, &block",
      "delete" => "path, body:, middleware:, params:, &block",
      "get" => "path, middleware:, params:, &block",
      "head" => "path, middleware:, params:, &block",
      "into_router" => "",
      "options" => "path, middleware:, params:, &block",
      "patch" => "path, body:, middleware:, params:, &block",
      "post" => "path, body:, middleware:, params:, &block",
      "put" => "path, body:, middleware:, params:, &block",
      "route" => "method, path, body:, middleware:, params:, &block",
      "run" => "",
      "sse" => "path, on_disconnect:, &handler",
      "trace" => "path, middleware:, params:, &block",
      "websocket" => "path, &handler"
    }
  end

  # The constants reachable from `namespace` without its private ones, by full name.
  def reachable(namespace)
    namespace.constants(false).flat_map do |name|
      value = namespace.const_get(name, false)
      path = "#{namespace.name}::#{name}"
      value.is_a?(Module) && value.name == path ? [path, *reachable(value)] : [path]
    end
  end

  def signature(method)
    prefix = {block: "&", rest: "*", keyrest: "**"}
    suffix = {key: ":", keyreq: ":"}
    method.parameters.map { |kind, name| "#{prefix[kind]}#{name}#{suffix[kind]}" }.join(", ")
  end

  it "exports the listed constants" do
    expect(described_class.constants(false)).to(match_array(constants))
  end

  it "exports one App" do
    expect(reachable(described_class).grep(/::App\z/)).to(eq(["Spikard::App"]))
  end

  it "gives App the listed public methods" do
    methods = Spikard::App.public_instance_methods(false)
    signatures = methods.to_h { |name| [name.to_s, signature(Spikard::App.instance_method(name))] }

    expect(signatures).to(eq(app_methods))
    expect(signature(Spikard::App.instance_method(:initialize))).to(eq("config:, workers:"))
  end

  it "has no public module function that runs an application" do
    expect(described_class.singleton_methods(false)).to(
      match_array(%i[schema_full schema_query_mutation schema_query_only])
    )
  end

  it "keeps the native service functions private" do
    expect(described_class.const_get(:Native).singleton_methods(false)).to(
      match_array(%i[app_run app_into_router cookie_header test_server_start])
    )
    expect { Spikard::Native }.to(raise_error(NameError, /private constant Spikard::Native referenced/))
  end

  it "keeps the route builder private" do
    expect(described_class.const_get(:RouteBuilder)).to(be_a(Class))
    expect { Spikard::RouteBuilder }.to(raise_error(NameError, /private constant Spikard::RouteBuilder referenced/))
  end
end
