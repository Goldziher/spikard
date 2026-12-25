package dev.spikard

import org.junit.jupiter.api.Test
import java.net.ServerSocket
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest
import java.net.http.HttpResponse.BodyHandlers
import java.time.Duration
import kotlin.test.assertEquals
import kotlin.test.assertTrue

/** Starts and stops the server of the Java artifact with routes registered through the Kotlin DSL. */
class ServerTest {
    @Test
    fun `an app starts on a free port, answers and stops`() {
        val config = ServerConfig.builder().withHost("127.0.0.1").withPort(0).build()
        App().use { app ->
            app.config(config).routes { get("/hello") { respond("hello") } }
            val server = app.start()
            val address = server.address()
            assertTrue(address.port > 0)

            HttpClient.newHttpClient().use { client ->
                val request = HttpRequest.newBuilder(URI("http://127.0.0.1:${address.port}/hello")).build()
                val response = client.send(request, BodyHandlers.ofString())
                assertEquals(200, response.statusCode())
                assertTrue("hello" in response.body(), response.body())
            }

            server.stop(Duration.ofSeconds(10))
            // Binding the port shows that the server has let go of it.
            ServerSocket().use { socket ->
                socket.reuseAddress = true
                socket.bind(address)
            }
        }
    }
}
