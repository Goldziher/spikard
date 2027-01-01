package dev.spikard

import org.junit.jupiter.api.Test
import org.junit.jupiter.api.assertThrows
import kotlin.test.assertEquals
import kotlin.test.assertNull

class HttpRequestTest {
    private data class User(
        val name: String,
        val age: Int,
    )

    private val request =
        HttpRequest.parse(
            """
            {
              "path_params": {"id": "42", "slug": "a b"},
              "query_params": {"tag": ["x", "y"], "limit": 10},
              "raw_query_params": {"tag": ["x", "y"], "limit": ["10"]},
              "validated_params": null,
              "body": {"name": "Ada", "age": 36},
              "raw_body": null,
              "headers": {"x-trace": "abc"},
              "cookies": {"session": "s1"},
              "method": "POST",
              "path": "/users/42",
              "has_dependencies": false
            }
            """.trimIndent(),
        )

    @Test
    fun `exposes the parts of the request`() {
        assertEquals("POST", request.method)
        assertEquals("/users/42", request.path)
        assertEquals(mapOf("id" to "42", "slug" to "a b"), request.pathParams)
        assertEquals(mapOf("tag" to listOf("x", "y"), "limit" to listOf("10")), request.queryParams)
        assertEquals(mapOf("session" to "s1"), request.cookies)
        assertEquals("abc", request.header("X-Trace"))
        assertNull(request.header("absent"))
    }

    @Test
    fun `converts values to the requested type`() {
        assertEquals(42L, request.pathParam<Long>("id"))
        assertEquals("a b", request.pathParam<String>("slug"))
        assertEquals(10, request.queryParam<Int>("limit"))
        assertNull(request.queryParam<Int>("absent"))
        assertEquals(User("Ada", 36), request.body<User>())
    }

    @Test
    fun `names the value that does not convert`() {
        assertEquals(
            "path parameter \"slug\"",
            assertThrows<RequestValueException> { request.pathParam<Long>("slug") }.location,
        )
        assertEquals(
            "path parameter \"absent\"",
            assertThrows<RequestValueException> { request.pathParam<String>("absent") }.location,
        )
        assertEquals(
            "request body",
            assertThrows<RequestValueException> { request.body<List<User>>() }.location,
        )
    }

    @Test
    fun `exposes the validated parameters with their types`() {
        val validated =
            HttpRequest.parse("""{"validated_params": {"limit": 10, "active": true, "tags": ["x"], "note": null}}""")
        assertEquals(
            mapOf("limit" to 10, "active" to true, "tags" to listOf("x"), "note" to null),
            validated.validatedParams,
        )
        assertEquals(emptyMap(), request.validatedParams)
    }

    @Test
    fun `reports a missing body`() {
        val empty = HttpRequest.parse("""{"body": null}""")
        assertEquals("request body", assertThrows<RequestValueException> { empty.body<User>() }.location)
    }
}
