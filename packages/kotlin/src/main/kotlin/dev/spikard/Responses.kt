package dev.spikard

private const val OK = 200
private const val UNPROCESSABLE_CONTENT = 422

/**
 * A response with [content] as its body.
 *
 * A string is sent as it is, any other value as JSON. The content type of a JSON body defaults to
 * `application/json`.
 */
public fun respond(
    content: Any? = null,
    status: Int = OK,
    headers: Map<String, String> = emptyMap(),
): Response {
    val typed = content == null || content is String || headers.keys.any { it.equals("content-type", ignoreCase = true) }
    return Response(
        content,
        status.toShort(),
        if (typed) headers else headers + ("content-type" to "application/json"),
    )
}

internal fun unprocessable(error: RequestValueException): Response =
    respond(
        mapOf(
            "type" to "https://goldziher.github.io/spikard/errors/validation-error",
            "title" to "Request Validation Failed",
            "status" to UNPROCESSABLE_CONTENT,
            "detail" to error.message,
            "code" to "validation_error",
        ),
        UNPROCESSABLE_CONTENT,
        mapOf("content-type" to "application/problem+json"),
    )
