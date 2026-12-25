package helloworld;

import static org.assertj.core.api.Assertions.assertThat;

import java.net.http.HttpResponse;
import org.junit.jupiter.api.Test;
import support.ExampleServer;

class HelloWorldTest {
    @Test
    void theRouteGreetsTheNameInThePath() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("GET", "/hello/Ada");

            assertThat(response.statusCode()).isEqualTo(200);
            assertThat(response.body()).isEqualTo("{\"message\":\"Hello, Ada!\"}");
        }
    }

    @Test
    void anUnknownPathIsNotFound() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("GET", "/goodbye/Ada");

            assertThat(response.statusCode()).isEqualTo(404);
            assertThat(response.body()).doesNotContain("Ada");
        }
    }
}
