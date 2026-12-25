package testing;

// region: app
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import com.fasterxml.jackson.databind.node.ObjectNode;
import dev.spikard.App;
import java.io.IOException;
import java.io.UncheckedIOException;

/** An application whose handlers can be tested directly. */
public final class Main {
    private static final ObjectMapper JSON = new ObjectMapper();

    private Main() {}

    static String add(final String requestJson) {
        int sum = 0;
        try {
            for (JsonNode number : JSON.readTree(requestJson).path("body").path("numbers")) {
                sum += number.asInt();
            }
        } catch (IOException failure) {
            throw new UncheckedIOException(failure);
        }
        ObjectNode response = JSON.createObjectNode().put("status_code", 200);
        response.putObject("headers");
        response.putObject("content").put("sum", sum);
        return response.toString();
    }

    static App newApp() {
        App app = new App();
        app.post("/sum", Main::add);
        return app;
    }

    public static void main(final String[] args) {
        try (App app = newApp()) {
            app.run();
        }
    }
}
// endregion
