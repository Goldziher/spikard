package validation;

// region: app
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import dev.spikard.App;
import dev.spikard.Method;
import dev.spikard.RouteBuilder;
import dev.spikard.SpikardRsException;
import java.io.IOException;
import java.io.UncheckedIOException;

/** Checks a request body against a JSON Schema before the handler runs. */
public final class Main {
    private static final String ORDER_SCHEMA = """
            {
              "type": "object",
              "properties": {
                "item": {"type": "string"},
                "quantity": {"type": "integer", "minimum": 1}
              },
              "required": ["item", "quantity"]
            }
            """;
    private static final ObjectMapper JSON = new ObjectMapper();

    private Main() {}

    /** Answers with the order. The server has checked it against the schema. */
    static String createOrder(final String requestJson) {
        try {
            ObjectNode response = JSON.createObjectNode().put("status_code", 200);
            response.putObject("headers");
            response.set("content", JSON.readTree(requestJson).path("body"));
            return response.toString();
        } catch (IOException failure) {
            throw new UncheckedIOException(failure);
        }
    }

    static App newApp() throws SpikardRsException {
        App app = new App();
        // Each call consumes the builder and returns a new one. The app copies the route.
        try (RouteBuilder initial = RouteBuilder.create(Method.POST, "/orders");
                RouteBuilder route = initial.requestSchemaJson(ORDER_SCHEMA)) {
            app.registerAppRoute(Main::createOrder, route);
        }
        return app;
    }

    public static void main(final String[] args) throws SpikardRsException {
        try (App app = newApp()) {
            app.run();
        }
    }
}
// endregion
