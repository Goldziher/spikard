package helloworld;

// region: app
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import dev.spikard.App;
import java.io.IOException;
import java.io.UncheckedIOException;

/** Serves a route that returns JSON and reads a path parameter. */
public final class Main {
    private static final ObjectMapper JSON = new ObjectMapper();

    private Main() {}

    /** Answers {@code GET /hello/{name}}. A handler gets the request as JSON and returns the response as JSON. */
    static String hello(final String requestJson) {
        String name = parse(requestJson).path("path_params").path("name").asText();
        ObjectNode response = JSON.createObjectNode().put("status_code", 200);
        response.putObject("headers");
        response.putObject("content").put("message", "Hello, " + name + "!");
        return response.toString();
    }

    private static JsonNode parse(final String json) {
        try {
            return JSON.readTree(json);
        } catch (IOException failure) {
            throw new UncheckedIOException(failure);
        }
    }

    static App newApp() {
        App app = new App();
        app.get("/hello/{name}", Main::hello);
        return app;
    }

    public static void main(final String[] args) {
        try (App app = newApp()) {
            app.run();
        }
    }
}
// endregion
