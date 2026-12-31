package validation;

import static org.assertj.core.api.Assertions.assertThat;

import com.fasterxml.jackson.databind.JsonNode;
import java.net.http.HttpResponse;
import org.junit.jupiter.api.Test;
import support.ExampleServer;

class ValidationTest {
    @Test
    void aValidOrderReachesTheHandler() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("POST", "/orders", "{\"item\":\"tea\",\"quantity\":2}");

            assertThat(response.statusCode()).isEqualTo(200);
            assertThat(ExampleServer.json(response).path("quantity").asInt()).isEqualTo(2);
        }
    }

    @Test
    void anInvalidOrderIsAProblemThatNamesTheFields() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("POST", "/orders", "{\"quantity\":0}");

            assertThat(response.statusCode()).isEqualTo(422);
            JsonNode problem = ExampleServer.json(response);
            assertThat(problem.path("title").asText()).isEqualTo("Request Validation Failed");
            assertThat(problem.path("errors")).hasSize(2);
        }
    }

    @Test
    void aBodyThatIsNotJsonIsABadRequest() throws Exception {
        try (ExampleServer server = new ExampleServer(Main.newApp())) {
            HttpResponse<String> response = server.request("POST", "/orders", "{\"item\":");

            assertThat(response.statusCode()).isEqualTo(400);
        }
    }
}
