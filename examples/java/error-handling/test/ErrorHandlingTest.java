package errorhandling;

import static org.assertj.core.api.Assertions.assertThat;

import com.fasterxml.jackson.databind.JsonNode;
import java.io.IOException;
import java.net.http.HttpResponse;
import org.junit.jupiter.api.Test;
import support.ExampleServer;

class ErrorHandlingTest {
    @Test
    void aKnownOrderIsReturned() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("GET", "/orders/1");

            assertThat(response.statusCode()).isEqualTo(200);
            assertThat(response.body()).isEqualTo("{\"status\":\"open\"}");
        }
    }

    @Test
    void anUnknownOrderIsANotFoundProblem() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            assertProblem(
                    server.request("GET", "/orders/9"), 404, "no-order", "Order Not Found", "There is no such order");
        }
    }

    @Test
    void theCancellationOfAShippedOrderIsAConflict() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            assertProblem(
                    server.request("DELETE", "/orders/2"),
                    409,
                    "order-shipped",
                    "Order Already Shipped",
                    "A shipped order cannot be cancelled");

            HttpResponse<String> cancelled = server.request("DELETE", "/orders/1");
            assertThat(cancelled.statusCode()).isEqualTo(200);
            assertThat(cancelled.body()).isEqualTo("{\"status\":\"cancelled\"}");
        }
    }

    @Test
    void anUnexpectedExceptionDoesNotReachTheClient() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("GET", "/export");

            assertThat(response.statusCode()).isEqualTo(500);
            assertThat(contentType(response)).startsWith("application/problem+json");
            assertThat(response.body()).doesNotContain("orders.internal");
        }
    }

    private static void assertProblem(
            final HttpResponse<String> response,
            final int status,
            final String type,
            final String title,
            final String detail)
            throws IOException {
        assertThat(response.statusCode()).isEqualTo(status);
        assertThat(contentType(response)).isEqualTo("application/problem+json");
        JsonNode problem = ExampleServer.json(response);
        assertThat(problem.path("type").asText()).isEqualTo("https://example.com/problems/" + type);
        assertThat(problem.path("title").asText()).isEqualTo(title);
        assertThat(problem.path("status").asInt()).isEqualTo(status);
        assertThat(problem.path("detail").asText()).isEqualTo(detail);
    }

    private static String contentType(final HttpResponse<String> response) {
        return response.headers().firstValue("content-type").orElse("");
    }
}
