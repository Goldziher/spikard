package dev.spikard;

import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.DeserializationFeature;
import com.fasterxml.jackson.databind.JsonNode;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;

/**
 * Turns the argument of a {@link RouteBuilder} method that takes a JSON document into a C string.
 *
 * <p>A {@link String} is the JSON text itself. Jackson serializes every other value, without the naming
 * strategy of the configuration classes, so the keys of a schema stay as they are.
 */
final class JsonArgument {
    private static final ObjectMapper MAPPER = new ObjectMapper().findAndRegisterModules();

    private JsonArgument() {}

    /**
     * Copies the JSON text of {@code value} into {@code arena}.
     *
     * @throws SpikardRsException if the text is not valid JSON or Jackson cannot serialize the value
     */
    static MemorySegment allocate(
            final Arena arena, final Object value, final String method, final String parameter)
            throws SpikardRsException {
        return arena.allocateFrom(text(value, method, parameter));
    }

    private static String text(final Object value, final String method, final String parameter)
            throws SpikardRsException {
        final String invalid = method + ": parameter '" + parameter + "' is not valid JSON";
        try {
            if (value instanceof String json) {
                JsonNode parsed = MAPPER.reader()
                        .with(DeserializationFeature.FAIL_ON_TRAILING_TOKENS)
                        .readTree(json);
                if (parsed.isMissingNode()) {
                    throw new SpikardRsException(invalid + ": the text is empty");
                }
                return json;
            }
            return MAPPER.writeValueAsString(value);
        } catch (JsonProcessingException failure) {
            throw new SpikardRsException(invalid + ": " + failure.getOriginalMessage(), failure);
        }
    }
}
