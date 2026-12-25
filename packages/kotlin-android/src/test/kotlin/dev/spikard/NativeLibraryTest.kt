package dev.spikard

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.lang.reflect.Modifier

/** Calls the native library that the `copyHostJni` task builds for the host. */
class NativeLibraryTest {
    @Test
    fun aDtoRoundTripsThroughTheNativeLibrary() {
        val problem = ProblemDetails(title = "Not Found", status = 404, instance = "/users/42")
        assertEquals(problem.copy(detail = "no such user"), problem.withDetail("no such user"))
    }

    @Test
    fun theNativeLibraryValidatesAConfiguration() {
        val cors = CorsConfig(allowedOrigins = listOf("https://example.com"), allowedMethods = listOf("GET"))
        assertTrue(cors.isOriginAllowed("https://example.com"))
        assertFalse(cors.isOriginAllowed("https://example.org"))
        assertFalse(cors.isMethodAllowed("DELETE"))
    }

    @Test
    fun aValueOfTheWrongTypeIsAnException() {
        for (json in listOf("not json", "1", """{"allowed_origins": 1}""")) {
            assertThrows(json, SpikardBridgeException::class.java) {
                SpikardBridge.nativeCorsConfigIsMethodAllowed(json, """{"method": "GET"}""")
            }
        }
        assertThrows(SpikardBridgeException::class.java) {
            SpikardBridge.nativeProblemDetailsWithDetail("""{"type": "about:blank", "title": "", "status": 404}""", "{}")
        }
    }

    /**
     * A native handle crosses JNI as a `Long`. No native function takes or returns one, so a caller
     * has no stale or wrong handle to pass.
     */
    @Test
    fun noNativeFunctionTakesOrReturnsAHandle() {
        val native = SpikardBridge::class.java.declaredMethods.filter { Modifier.isNative(it.modifiers) }
        assertTrue("the bridge declares native functions", native.isNotEmpty())
        for (method in native) {
            val types = method.parameterTypes.toList() + method.returnType
            assertFalse(method.toString(), Long::class.javaPrimitiveType in types)
        }
    }
}
