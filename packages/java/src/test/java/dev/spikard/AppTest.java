package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;
import static org.assertj.core.api.Assertions.assertThatIllegalArgumentException;
import static org.assertj.core.api.Assertions.assertThatIllegalStateException;

import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.net.ConnectException;
import java.net.ServerSocket;
import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import java.util.concurrent.atomic.AtomicReference;
import java.util.logging.Handler;
import java.util.logging.Level;
import java.util.logging.LogRecord;
import java.util.logging.Logger;
import org.junit.jupiter.api.AfterAll;
import org.junit.jupiter.api.BeforeAll;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;

/** Drives the server that {@link App#run()} starts with a configured address. */
class AppTest {
    private static final ObjectMapper MAPPER = new ObjectMapper();
    private static final int START_ATTEMPTS = 100;
    private static final long START_INTERVAL_MILLIS = 100;

    /** {@link System.Logger} writes to this logger unless the application installs another provider. */
    private static final Logger LOGGER = Logger.getLogger(App.class.getName());

    private static final List<LogRecord> RECORDS = new CopyOnWriteArrayList<>();
    private static final Handler RECORDER = new Handler() {
        @Override
        public void publish(final LogRecord record) {
            RECORDS.add(record);
        }

        @Override
        public void flush() {
            // Nothing is buffered.
        }

        @Override
        public void close() {
            // Nothing is open.
        }
    };

    private static final AtomicReference<Throwable> SERVER_FAILURE = new AtomicReference<>();
    private static HttpClient client;
    private static App app;
    private static int port;

    @BeforeAll
    static void startServer() throws Exception {
        LOGGER.addHandler(RECORDER);
        client = HttpClient.newHttpClient();
        try (ServerSocket socket = new ServerSocket(0)) {
            port = socket.getLocalPort();
        }
        app = new App().config(ServerConfig.builder().withHost("127.0.0.1").withPort(port).build());
        app.get("/hello", request -> "{\"status_code\":200,\"headers\":{},\"content\":{\"text\":\"caf\u00e9 \u4f60\"}}");
        app.get("/throws", request -> {
            throw new IllegalArgumentException("secret detail");
        });
        app.get("/null", request -> null);
        app.get("/nul-byte", request -> "{\"status_code\":200,\"headers\":{},\"content\":\"a\0b\"}");
        // run() has no counterpart that ends it, so the server lives as long as the test JVM.
        Thread.ofPlatform().daemon().name("spikard-server").start(() -> {
            try {
                app.run();
            } catch (Throwable failure) {
                SERVER_FAILURE.set(failure);
            }
        });
        awaitServer();
    }

    @AfterAll
    static void stopRecording() {
        LOGGER.removeHandler(RECORDER);
        client.close();
    }

    @BeforeEach
    void forgetRecords() {
        RECORDS.clear();
    }

    @Test
    void servesOnTheConfiguredPort() throws Exception {
        HttpResponse<String> response = get("/hello");
        assertThat(response.statusCode()).isEqualTo(200);
        assertThat(MAPPER.readTree(response.body()).path("text").asText()).isEqualTo("caf\u00e9 \u4f60");
        assertThat(RECORDS).isEmpty();
    }

    @Test
    void aThrowingHandlerIsAProblemResponseAndALogRecord() throws Exception {
        assertProblem(get("/throws"));
        assertThat(RECORDS).singleElement().satisfies(record -> {
            assertThat(record.getLevel()).isEqualTo(Level.SEVERE);
            assertThat(record.getThrown())
                    .isInstanceOf(IllegalArgumentException.class)
                    .hasMessage("secret detail");
        });
    }

    @Test
    void aHandlerThatReturnsNullIsAFailure() throws Exception {
        assertProblem(get("/null"));
        assertThat(RECORDS).singleElement().satisfies(record ->
                assertThat(record.getThrown()).hasMessage("The handler returned null"));
    }

    @Test
    void aResponseThatIsNotJsonIsAFailure() throws Exception {
        assertProblem(get("/nul-byte"));
        assertThat(RECORDS).singleElement().satisfies(record ->
                assertThat(record.getThrown()).isInstanceOf(IllegalStateException.class));
    }

    @Test
    void aServingAppTakesNoMoreCalls() {
        assertThatIllegalStateException().isThrownBy(() -> app.get("/late", request -> "{}"));
        assertThatIllegalStateException().isThrownBy(app::run);
        assertThatIllegalStateException().isThrownBy(app::close).withMessageContaining("run()");
    }

    @Test
    void aClosedAppTakesNoMoreCalls() {
        App closed = new App();
        closed.close();
        closed.close();
        ServerConfig config = ServerConfig.builder().build();
        assertThatIllegalStateException().isThrownBy(() -> closed.config(config));
        assertThatIllegalStateException().isThrownBy(() -> closed.get("/", request -> "{}"));
        assertThatIllegalStateException().isThrownBy(closed::run);
        assertThatIllegalStateException().isThrownBy(closed::start);
    }

    @Test
    void theConfigurationCarriesEveryPort() throws Exception {
        for (int value : new int[] {0, 8000, 32768, 65535}) {
            JsonNode json = MAPPER.readTree(App.configJson(ServerConfig.builder().withPort(value).build()));
            assertThat(json.path("port").asInt(-1)).isEqualTo(value);
        }
        for (int value : new int[] {-1, 65536}) {
            assertThatIllegalArgumentException().isThrownBy(() -> ServerConfig.builder().withPort(value));
        }
    }

    private static void assertProblem(final HttpResponse<String> response) throws Exception {
        assertThat(response.statusCode()).isEqualTo(500);
        assertThat(response.headers().firstValue("content-type")).contains("application/problem+json; charset=utf-8");
        assertThat(response.body()).doesNotContain("secret detail");
        JsonNode problem = MAPPER.readTree(response.body());
        assertThat(problem.path("type").asText())
                .isEqualTo("https://goldziher.github.io/spikard/errors/internal-server-error");
        assertThat(problem.path("title").asText()).isEqualTo("Internal Server Error");
        assertThat(problem.path("status").asInt()).isEqualTo(500);
    }

    private static HttpResponse<String> get(final String path) throws Exception {
        URI uri = URI.create("http://127.0.0.1:" + port + path);
        return client.send(HttpRequest.newBuilder(uri).build(), HttpResponse.BodyHandlers.ofString());
    }

    private static void awaitServer() throws Exception {
        for (int attempt = 0; attempt < START_ATTEMPTS; attempt++) {
            if (SERVER_FAILURE.get() != null) {
                throw new AssertionError("The server failed to start", SERVER_FAILURE.get());
            }
            try {
                get("/");
                return;
            } catch (ConnectException notYet) {
                Thread.sleep(START_INTERVAL_MILLIS);
            }
        }
        throw new AssertionError("The server did not start on port " + port);
    }
}
