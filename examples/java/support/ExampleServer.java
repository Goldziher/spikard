package support;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import dev.spikard.App;
import dev.spikard.Server;
import dev.spikard.ServerConfig;
import java.io.IOException;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;

/** Serves an example on a free port and calls it over HTTP. */
public final class ExampleServer implements AutoCloseable {
    private static final Duration REQUEST_TIMEOUT = Duration.ofSeconds(20);
    private static final ObjectMapper JSON = new ObjectMapper();

    private final App app;
    private final HttpClient client = HttpClient.newHttpClient();
    private final Server server;

    public ExampleServer(final App app) {
        this.app = app;
        this.server = app.config(ServerConfig.builder().withHost("127.0.0.1").withPort(0).build()).start();
    }

    /** Sends one request without a body. */
    public HttpResponse<String> request(final String method, final String path)
            throws IOException, InterruptedException {
        return send(builder(path).method(method, HttpRequest.BodyPublishers.noBody()));
    }

    /** Sends one request with a JSON body. */
    public HttpResponse<String> request(final String method, final String path, final String body)
            throws IOException, InterruptedException {
        return send(builder(path)
                .header("content-type", "application/json")
                .method(method, HttpRequest.BodyPublishers.ofString(body)));
    }

    private HttpRequest.Builder builder(final String path) {
        return HttpRequest.newBuilder(URI.create("http://127.0.0.1:" + server.address().getPort() + path))
                .timeout(REQUEST_TIMEOUT);
    }

    private HttpResponse<String> send(final HttpRequest.Builder request)
            throws IOException, InterruptedException {
        return client.send(request.build(), HttpResponse.BodyHandlers.ofString());
    }

    /** Decodes the body of a response. */
    public static JsonNode json(final HttpResponse<String> response) throws IOException {
        return JSON.readTree(response.body());
    }

    @Override
    public void close() {
        client.close();
        app.close();
    }
}
