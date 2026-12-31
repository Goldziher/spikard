package dev.spikard

import kotlinx.coroutines.delay
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.AfterAll
import org.junit.jupiter.api.BeforeAll
import org.junit.jupiter.api.Test
import org.junit.jupiter.api.TestInstance
import java.net.ConnectException
import java.net.ServerSocket
import java.net.URI
import java.net.http.HttpClient
import java.net.http.HttpRequest.BodyPublishers
import java.net.http.HttpResponse
import java.net.http.HttpResponse.BodyHandlers
import java.util.concurrent.atomic.AtomicReference
import kotlin.concurrent.thread
import kotlin.test.assertEquals
import kotlin.test.assertFailsWith
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.test.fail

/** Drives the server of the Java artifact with routes registered through the Kotlin DSL. */
@TestInstance(TestInstance.Lifecycle.PER_CLASS)
class RoutesTest {
    private data class Item(
        val name: String,
        val quantity: Int,
    )

    private val port = ServerSocket(0).use { it.localPort }
    private val base = "http://127.0.0.1:$port"
    private val client = HttpClient.newHttpClient()
    private val serverFailure = AtomicReference<Throwable>()

    @BeforeAll
    fun startServer() {
        val app =
            App().config(ServerConfig.builder().withHost("127.0.0.1").withPort(port).build()).routes {
                get("/users/{id}") { request ->
                    delay(SUSPENSION_MILLIS)
                    respond(mapOf("id" to request.pathParam<Long>("id"), "thread" to Thread.currentThread().name))
                }
                post("/items", { handlerName("create_item") }) { request ->
                    val item = request.body<Item>()
                    respond(item.copy(quantity = item.quantity + 1), status = 201, headers = mapOf("x-kind" to "item"))
                }
                get("/broken") { error("secret detail") }
                post("/checked", { requestSchemaJson(mapOf("type" to "object", "required" to listOf("name"))) }) {
                    respond("ok")
                }
            }
        // Nothing ends serve(), so the server runs until the test JVM exits.
        thread(isDaemon = true, name = "spikard-server") {
            runCatching { runBlocking { app.serve() } }.onFailure(serverFailure::set)
        }
        awaitServer()
    }

    @AfterAll
    fun closeClient() = client.close()

    @Test
    fun `a suspend handler answers after it resumes`() {
        val response = send("GET", "/users/42")
        assertEquals(200, response.statusCode())
        assertEquals("application/json", response.headers().firstValue("content-type").orElse(null))
        val body = Json.mapper.readTree(response.body())
        assertEquals(42, body["id"].asInt())
        assertTrue(body["thread"].asText().startsWith("DefaultDispatcher-worker"), body.toString())
    }

    @Test
    fun `a handler reads the body and sets the status and headers`() {
        val response = send("POST", "/items", """{"name":"pen","quantity":2}""")
        assertEquals(201, response.statusCode())
        assertEquals("item", response.headers().firstValue("x-kind").orElse(null))
        assertEquals("""{"name":"pen","quantity":3}""", response.body())
    }

    @Test
    fun `a value of the wrong type is a problem document with status 422`() {
        val response = send("GET", "/users/ada")
        assertEquals(422, response.statusCode())
        assertEquals("application/problem+json", response.headers().firstValue("content-type").orElse(null))
        val problem = Json.mapper.readTree(response.body())
        assertEquals(422, problem["status"].asInt())
        assertEquals("path parameter \"id\" is missing or has the wrong type", problem["detail"].asText())
    }

    @Test
    fun `an exception in a handler is a 500 response without its message`() {
        val response = send("GET", "/broken")
        assertEquals(500, response.statusCode())
        assertFalse("secret detail" in response.body())
    }

    @Test
    fun `a route with a schema rejects an invalid body`() {
        assertEquals(200, send("POST", "/checked", """{"name":"pen"}""").statusCode())
        assertEquals(422, send("POST", "/checked", "{}").statusCode())
    }

    @Test
    fun `a rejected route is an exception with the reason`() {
        App().use { app ->
            val failure =
                assertFailsWith<IllegalStateException> {
                    app.routes {
                        // A pattern with a lookahead does not compile.
                        post("/bad", { requestSchemaJson("""{"type":"string","pattern":"(?=a)"}""") }) {
                            respond("ok")
                        }
                    }
                }
            assertTrue("Failed to register route" in failure.message.orEmpty(), failure.message)
            assertTrue("Schema compilation failed" in failure.message.orEmpty(), failure.message)
        }
    }

    private fun send(
        method: String,
        path: String,
        body: String? = null,
    ): HttpResponse<String> {
        val publisher = body?.let(BodyPublishers::ofString) ?: BodyPublishers.noBody()
        val request =
            java.net.http.HttpRequest
                .newBuilder(URI("$base$path"))
                .method(method, publisher)
        if (body != null) request.header("content-type", "application/json")
        return client.send(request.build(), BodyHandlers.ofString())
    }

    private fun awaitServer() {
        repeat(START_ATTEMPTS) {
            serverFailure.get()?.let { throw AssertionError("the server failed to start", it) }
            try {
                send("GET", "/")
                return
            } catch (_: ConnectException) {
                Thread.sleep(START_INTERVAL_MILLIS)
            }
        }
        fail("the server did not start on $base")
    }

    private companion object {
        const val SUSPENSION_MILLIS = 20L
        const val START_ATTEMPTS = 100
        const val START_INTERVAL_MILLIS = 100L
    }
}
