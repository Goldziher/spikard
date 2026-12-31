package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatIllegalStateException;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.util.List;
import java.util.Map;
import org.junit.jupiter.api.Test;

/** The JSON documents of a {@link RouteBuilder}, and what the app does with a route that it rejects. */
class RouteSchemaTest {
    private static final String SCHEMA_TEXT =
            "{\"type\":\"object\",\"properties\":{\"name\":{\"type\":\"string\"}},\"required\":[\"name\"]}";
    private static final Map<String, Object> SCHEMA_MAP = Map.of(
            "type", "object",
            "properties", Map.of("name", Map.of("type", "string")),
            "required", List.of("name"));
    private static final Callable OK = request -> "{\"status_code\":200,\"headers\":{},\"content\":{\"name\":1}}";

    @FunctionalInterface
    private interface Option {
        RouteBuilder apply(RouteBuilder builder) throws SpikardRsException;
    }

    private static App register(final App app, final Method method, final String path, final Option option)
            throws SpikardRsException {
        try (RouteBuilder initial = RouteBuilder.create(method, path);
                RouteBuilder route = option.apply(initial)) {
            return app.registerAppRoute(OK, route);
        }
    }

    @Test
    void aRequestSchemaFromTextOrAMapValidatesTheBody() throws Exception {
        try (App app = appOnFreePort();
                HttpClient client = HttpClient.newHttpClient()) {
            register(app, Method.POST, "/text", route -> route.requestSchemaJson(SCHEMA_TEXT));
            register(app, Method.POST, "/map", route -> route.requestSchemaJson(SCHEMA_MAP));
            int port = app.start().address().getPort();

            for (String path : List.of("/text", "/map")) {
                assertThat(post(client, port, path, "application/json", "{\"name\":\"a\"}").statusCode())
                        .isEqualTo(200);
                assertThat(post(client, port, path, "application/json", "{\"name\":1}").statusCode())
                        .isEqualTo(422);
            }
        }
    }

    @Test
    void aParameterSchemaValidatesTheQuery() throws Exception {
        Map<String, Object> schema = Map.of(
                "type", "object",
                "properties", Map.of("limit", Map.of("type", "integer", "source", "query")),
                "required", List.of("limit"));
        try (App app = appOnFreePort();
                HttpClient client = HttpClient.newHttpClient()) {
            register(app, Method.GET, "/items", route -> route.paramsSchemaJson(schema));
            int port = app.start().address().getPort();

            assertThat(get(client, port, "/items?limit=2").statusCode()).isEqualTo(200);
            assertThat(get(client, port, "/items?limit=two").statusCode()).isEqualTo(422);
        }
    }

    @Test
    void aResponseSchemaValidatesTheResponse() throws Exception {
        ServerConfig config = ServerConfig.builder()
                .withHost("127.0.0.1")
                .withPort(0)
                .withResponseValidation(ResponseValidationMode.ENFORCE)
                .build();
        try (App app = new App().config(config);
                HttpClient client = HttpClient.newHttpClient()) {
            register(app, Method.GET, "/name", route -> route.responseSchemaJson(SCHEMA_TEXT));
            int port = app.start().address().getPort();

            // The handler answers with a number where the schema wants a string.
            assertThat(get(client, port, "/name").statusCode()).isEqualTo(500);
        }
    }

    @Test
    void fileParametersAreTakenAsJsonValues() throws Exception {
        Map<String, Object> files = Map.of("file", Map.of("required", true, "content_type", List.of("image/png")));
        try (App app = appOnFreePort();
                HttpClient client = HttpClient.newHttpClient()) {
            register(app, Method.POST, "/upload", route -> route.fileParamsJson(files));
            int port = app.start().address().getPort();

            assertThat(upload(client, port, "image/png").statusCode()).isEqualTo(200);
        }
    }

    @Test
    void textThatIsNotJsonNamesTheParameterAndLeavesTheBuilderUsable() throws Exception {
        try (RouteBuilder builder = RouteBuilder.create(Method.POST, "/")) {
            for (String text : List.of("", "{", "{} {}", "name")) {
                assertThatThrownBy(() -> builder.requestSchemaJson(text))
                        .isInstanceOf(SpikardRsException.class)
                        .hasMessageContaining("parameter 'schema' is not valid JSON");
            }
            assertThatThrownBy(() -> builder.responseSchemaJson("{")).hasMessageContaining("parameter 'schema'");
            assertThatThrownBy(() -> builder.paramsSchemaJson("{")).hasMessageContaining("parameter 'schema'");
            assertThatThrownBy(() -> builder.fileParamsJson("{")).hasMessageContaining("parameter 'schema'");
            assertThatThrownBy(() -> builder.openrpcSpec("{")).hasMessageContaining("parameter 'spec'");
            try (RouteBuilder next = builder.openrpcSpec(Map.of("name", "create"))) {
                assertThat(next).isNotNull();
            }
        }
    }

    @Test
    void aRejectedRouteThrowsWithTheReason() throws Exception {
        // A pattern with a lookahead does not compile.
        String schema = "{\"type\":\"string\",\"pattern\":\"(?=a)\"}";
        try (App app = appOnFreePort();
                HttpClient client = HttpClient.newHttpClient()) {
            assertThatIllegalStateException()
                    .isThrownBy(() -> register(app, Method.POST, "/bad", route -> route.requestSchemaJson(schema)))
                    .withMessageContaining("Failed to register route")
                    .withMessageContaining("Schema compilation failed");

            // The app still takes routes, and returns itself for the next one.
            assertThat(app.get("/good", OK)).isSameAs(app);
            int port = app.start().address().getPort();
            assertThat(get(client, port, "/good").statusCode()).isEqualTo(200);
        }
    }

    private static App appOnFreePort() {
        return new App().config(ServerConfig.builder().withHost("127.0.0.1").withPort(0).build());
    }

    private static HttpResponse<String> get(final HttpClient client, final int port, final String path)
            throws Exception {
        URI uri = URI.create("http://127.0.0.1:" + port + path);
        return client.send(HttpRequest.newBuilder(uri).build(), HttpResponse.BodyHandlers.ofString());
    }

    private static HttpResponse<String> post(
            final HttpClient client, final int port, final String path, final String contentType, final String body)
            throws Exception {
        HttpRequest request = HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + port + path))
                .header("content-type", contentType)
                .POST(HttpRequest.BodyPublishers.ofString(body))
                .build();
        return client.send(request, HttpResponse.BodyHandlers.ofString());
    }

    private static HttpResponse<String> upload(final HttpClient client, final int port, final String contentType)
            throws Exception {
        String body = "--boundary\r\n"
                + "Content-Disposition: form-data; name=\"file\"; filename=\"a\"\r\n"
                + "Content-Type: " + contentType + "\r\n\r\n"
                + "data\r\n--boundary--\r\n";
        return post(client, port, "/upload", "multipart/form-data; boundary=boundary", body);
    }
}
