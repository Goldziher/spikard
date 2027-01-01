package dev.spikard

import com.fasterxml.jackson.core.type.TypeReference
import com.fasterxml.jackson.databind.JsonNode
import com.fasterxml.jackson.databind.ObjectMapper
import com.fasterxml.jackson.databind.node.TextNode
import com.fasterxml.jackson.module.kotlin.jacksonObjectMapper

internal object Json {
    val mapper: ObjectMapper = jacksonObjectMapper()
}

/**
 * A request value is missing or does not convert to the type the handler asked for.
 *
 * The server answers with 422 unless the handler catches it.
 *
 * @property location the value, for example `path parameter "id"`
 */
public class RequestValueException internal constructor(
    public val location: String,
    cause: Throwable? = null,
) : IllegalArgumentException("$location is missing or has the wrong type", cause)

/** The request a [RouteHandler] receives. */
public class HttpRequest private constructor(
    private val json: JsonNode,
) {
    /** The HTTP method in upper case. */
    public val method: String get() = json.path("method").asText()

    /** The path without the query string. */
    public val path: String get() = json.path("path").asText()

    /** The path parameters by name, as they appear in the URL. */
    public val pathParams: Map<String, String> by lazy { strings("path_params") }

    /** The query parameters by name, with every value in the order of the URL. */
    public val queryParams: Map<String, List<String>> by lazy {
        json.path("raw_query_params").properties().associate { (name, values) -> name to values.map { it.asText() } }
    }

    /**
     * The parameters that the parameter schema of the route declares, by name, as the server validated and
     * converted them. Empty for a route without a parameter schema.
     */
    public val validatedParams: Map<String, Any?> by lazy {
        json.path("validated_params").properties().associate { (name, value) ->
            name to Json.mapper.treeToValue(value, Any::class.java)
        }
    }

    /** The headers by lower-case name. */
    public val headers: Map<String, String> by lazy { strings("headers") }

    /** The cookies by name. */
    public val cookies: Map<String, String> by lazy { strings("cookies") }

    /** The value of the header [name], in any letter case. */
    public fun header(name: String): String? = headers[name.lowercase()]

    /** The path parameter [name] as [T]. */
    public inline fun <reified T : Any> pathParam(name: String): T =
        convertText(pathParams[name], "path parameter \"$name\"", object : TypeReference<T>() {})

    /** The first value of the query parameter [name] as [T], or `null` if the request has none. */
    public inline fun <reified T : Any> queryParam(name: String): T? =
        queryParams[name]?.firstOrNull()?.let {
            convertText(it, "query parameter \"$name\"", object : TypeReference<T>() {})
        }

    /** The JSON body as [T]. */
    public inline fun <reified T : Any> body(): T = convertBody(object : TypeReference<T>() {})

    @PublishedApi
    internal fun <T : Any> convertText(value: String?, location: String, type: TypeReference<T>): T =
        convert(value?.let(TextNode::valueOf), location, type)

    @PublishedApi
    internal fun <T : Any> convertBody(type: TypeReference<T>): T = convert(json.get("body"), "request body", type)

    private fun <T : Any> convert(value: JsonNode?, location: String, type: TypeReference<T>): T {
        val converted: T? =
            try {
                value?.let { Json.mapper.convertValue(it, type) }
            } catch (error: IllegalArgumentException) {
                throw RequestValueException(location, error)
            }
        return converted ?: throw RequestValueException(location)
    }

    private fun strings(field: String): Map<String, String> =
        json.path(field).properties().associate { (name, value) -> name to value.asText() }

    internal companion object {
        fun parse(json: String): HttpRequest = HttpRequest(Json.mapper.readTree(json))
    }
}
