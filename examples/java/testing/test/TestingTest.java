package testing;

// region: test
import static org.assertj.core.api.Assertions.assertThat;

import dev.spikard.App;
import dev.spikard.Server;
import dev.spikard.ServerConfig;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import org.junit.jupiter.api.Test;

class TestingTest {
    @Test
    void theHandlerAddsTheNumbers() {
        String response = Main.add("{\"body\":{\"numbers\":[1,2,3]}}");

        assertThat(response).isEqualTo("{\"status_code\":200,\"headers\":{},\"content\":{\"sum\":6}}");
    }

    @Test
    void theRouteAddsTheNumbers() throws Exception {
        // Port 0 makes the system choose a free port. Closing the app stops the server.
        ServerConfig config = ServerConfig.builder().withHost("127.0.0.1").withPort(0).build();
        try (App app = Main.newApp().config(config); HttpClient client = HttpClient.newHttpClient()) {
            Server server = app.start();
            HttpRequest request = HttpRequest.newBuilder(
                            URI.create("http://127.0.0.1:" + server.address().getPort() + "/sum"))
                    .header("content-type", "application/json")
                    .POST(HttpRequest.BodyPublishers.ofString("{\"numbers\":[4,5]}"))
                    .build();

            HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());

            assertThat(response.statusCode()).isEqualTo(200);
            assertThat(response.body()).isEqualTo("{\"sum\":9}");
        }
    }
}
// endregion
