package errorhandling;

// region: app
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import dev.spikard.App;
import java.io.IOException;
import java.io.UncheckedIOException;
import java.util.Map;

/** Answers failures as RFC 9457 problem details. */
public final class Main {
    private static final int OK = 200;
    private static final int NOT_FOUND = 404;
    private static final int CONFLICT = 409;
    private static final ObjectMapper JSON = new ObjectMapper();
    private static final Map<String, String> ORDERS = Map.of("1", "open", "2", "shipped");

    private Main() {}

    static String showOrder(final String requestJson) {
        String status = findOrder(requestJson);
        return status == null ? notFound() : respond(OK, "application/json", JSON.createObjectNode().put("status", status));
    }

    static String cancelOrder(final String requestJson) {
        return switch (findOrder(requestJson)) {
            case null -> notFound();
            case "shipped" -> problem(
                    CONFLICT, "order-shipped", "Order Already Shipped", "A shipped order cannot be cancelled");
            default -> respond(OK, "application/json", JSON.createObjectNode().put("status", "cancelled"));
        };
    }

    /** Fails. The client gets a 500 problem without the text of the exception. */
    static String exportOrders(final String requestJson) {
        throw new IllegalStateException("no connection to orders.internal");
    }

    private static String findOrder(final String requestJson) {
        try {
            JsonNode request = JSON.readTree(requestJson);
            return ORDERS.get(request.path("path_params").path("order_id").asText());
        } catch (IOException failure) {
            throw new UncheckedIOException(failure);
        }
    }

    private static String notFound() {
        return problem(NOT_FOUND, "no-order", "Order Not Found", "There is no such order");
    }

    private static String problem(final int status, final String type, final String title, final String detail) {
        ObjectNode problem = JSON.createObjectNode()
                .put("type", "https://example.com/problems/" + type)
                .put("title", title)
                .put("status", status)
                .put("detail", detail);
        return respond(status, "application/problem+json", problem);
    }

    private static String respond(final int status, final String contentType, final ObjectNode content) {
        ObjectNode response = JSON.createObjectNode().put("status_code", status);
        response.putObject("headers").put("content-type", contentType);
        response.set("content", content);
        return response.toString();
    }

    static App newApp() {
        App app = new App();
        app.get("/orders/{order_id}", Main::showOrder);
        app.delete("/orders/{order_id}", Main::cancelOrder);
        app.get("/export", Main::exportOrders);
        return app;
    }

    public static void main(final String[] args) {
        try (App app = newApp()) {
            app.run();
        }
    }
}
// endregion
