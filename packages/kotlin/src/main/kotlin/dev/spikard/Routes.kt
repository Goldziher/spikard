package dev.spikard

import kotlinx.coroutines.runBlocking
import kotlin.coroutines.CoroutineContext

/** Handles one request. An exception it throws becomes a 500 response without details. */
public typealias RouteHandler = suspend (HttpRequest) -> Response

/** Sets the options of one route. Each [RouteBuilder] call consumes its receiver and returns a new builder. */
public typealias RouteOptions = RouteBuilder.() -> RouteBuilder

/** Marks the receivers of the route DSL. */
@DslMarker
@Target(AnnotationTarget.CLASS)
public annotation class RouteDsl

/** The scope of [App.routes]: one function per HTTP method, each registering a `suspend` handler for a path. */
@RouteDsl
public class Routes internal constructor(
    private val app: App,
    private val context: CoroutineContext,
) {
    public fun get(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.GET, path, options, handler)

    public fun post(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.POST, path, options, handler)

    public fun put(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.PUT, path, options, handler)

    public fun patch(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.PATCH, path, options, handler)

    public fun delete(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.DELETE, path, options, handler)

    public fun head(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.HEAD, path, options, handler)

    public fun options(path: String, options: RouteOptions = { this }, handler: RouteHandler): Unit =
        route(Method.OPTIONS, path, options, handler)

    /**
     * Registers [handler] for [method] and [path].
     *
     * @throws IllegalStateException if the server rejects the route
     */
    public fun route(method: Method, path: String, options: RouteOptions = { this }, handler: RouteHandler) {
        val status =
            RouteBuilder.create(method, path).use { initial ->
                initial.options().use { builder -> app.registerAppRoute(blockingHandler(context, handler), builder) }
            }
        check(status == 0) { "the server rejected the route $method $path" }
    }
}

/**
 * Adapts [handler] to the interface of the Java artifact.
 *
 * The server calls it on a thread of its blocking pool and needs the response when the call
 * returns, so that thread waits while the handler runs in [context].
 */
internal fun blockingHandler(context: CoroutineContext, handler: RouteHandler): Callable =
    Callable { request ->
        val response =
            runBlocking(context) {
                try {
                    handler(HttpRequest.parse(request))
                } catch (error: RequestValueException) {
                    unprocessable(error)
                }
            }
        Json.mapper.writeValueAsString(response)
    }
