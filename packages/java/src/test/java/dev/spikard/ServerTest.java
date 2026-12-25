package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatIllegalStateException;
import static org.assertj.core.api.Assertions.assertThatThrownBy;

import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.ServerSocket;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import org.junit.jupiter.api.Test;

/** Starts and stops servers with {@link App#start()}. */
class ServerTest {
    private static final Duration TIMEOUT = Duration.ofSeconds(10);
    private static final String HELLO = "{\"status_code\":200,\"headers\":{},\"content\":\"hello\"}";

    @Test
    void startsOnAFreePortAnswersAndStops() throws Exception {
        try (App app = appOnPort(0); HttpClient client = HttpClient.newHttpClient()) {
            app.get("/hello", request -> HELLO);
            Server server = app.start();
            InetSocketAddress address = server.address();
            assertThat(address.getAddress().isLoopbackAddress()).isTrue();
            assertThat(address.getPort()).isPositive();

            HttpRequest request = HttpRequest.newBuilder(
                    URI.create("http://127.0.0.1:" + address.getPort() + "/hello")).build();
            HttpResponse<String> response = client.send(request, HttpResponse.BodyHandlers.ofString());
            assertThat(response.statusCode()).isEqualTo(200);
            assertThat(response.body()).contains("hello");

            server.stop(TIMEOUT);
            server.stop(TIMEOUT);
            // Binding the port shows that the server has let go of it.
            try (ServerSocket socket = new ServerSocket()) {
                socket.setReuseAddress(true);
                socket.bind(address);
            }
        }
    }

    @Test
    void closingTheAppStopsItsServer() {
        App app = appOnPort(0);
        app.get("/hello", request -> HELLO);
        InetSocketAddress address = app.start().address();
        app.close();
        try (HttpClient client = HttpClient.newHttpClient()) {
            HttpRequest request = HttpRequest.newBuilder(
                    URI.create("http://127.0.0.1:" + address.getPort() + "/hello")).build();
            assertThatThrownBy(
                            () -> client.send(request, HttpResponse.BodyHandlers.ofString()))
                    .isInstanceOf(IOException.class);
        }
    }

    @Test
    void anAddressInUseIsAnError() throws IOException {
        try (ServerSocket taken = new ServerSocket(0, 1, InetAddress.ofLiteral("127.0.0.1"));
                App app = appOnPort(taken.getLocalPort())) {
            assertThatIllegalStateException().isThrownBy(app::start).withMessageStartingWith("Failed to start the server");
        }
    }

    private static App appOnPort(final int port) {
        return new App().config(ServerConfig.builder().withHost("127.0.0.1").withPort(port).build());
    }
}
