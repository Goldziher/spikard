package dev.spikard

import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.coroutines.CoroutineContext

/**
 * Registers routes with `suspend` handlers.
 *
 * ```kotlin
 * App().use { app ->
 *     app.routes {
 *         get("/users/{id}") { request -> respond(repository.find(request.pathParam<Long>("id"))) }
 *     }
 *     app.serve()
 * }
 * ```
 *
 * @param context where the handlers run
 * @return this app
 */
public fun App.routes(
    context: CoroutineContext = Dispatchers.Default,
    block: Routes.() -> Unit,
): App = apply { Routes(this, context).block() }

/**
 * Runs the server without blocking the calling coroutine's thread.
 *
 * Returns when the server stops. Cancelling the coroutine does not stop the server: the native
 * call cannot be interrupted. Use [App.start] for a server that you can stop.
 */
public suspend fun App.serve(): Unit = withContext(Dispatchers.IO) { this@serve.run() }
