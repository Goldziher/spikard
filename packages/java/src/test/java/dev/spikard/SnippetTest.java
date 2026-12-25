package dev.spikard;

import static org.assertj.core.api.Assertions.assertThat;

import com.fasterxml.jackson.annotation.JsonProperty;
import com.fasterxml.jackson.core.JsonProcessingException;
import com.fasterxml.jackson.databind.ObjectMapper;
import java.io.File;
import java.io.IOException;
import java.io.StringWriter;
import java.net.URISyntaxException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Stream;
import javax.tools.JavaCompiler;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Compiles the documentation snippets against this package. */
class SnippetTest {
    private static final Path SNIPPETS = Path.of("..", "..", "docs", "snippets", "java");
    private static final Pattern BLOCK = Pattern.compile("```java\\R(.*?)```", Pattern.DOTALL);
    private static final Pattern CLASS = Pattern.compile("public final class (\\w+)");

    @Test
    void everySnippetCompiles(@TempDir final Path directory) throws Exception {
        List<File> sources = new ArrayList<>();
        try (Stream<Path> files = Files.list(SNIPPETS)) {
            for (Path file : files.filter(path -> path.toString().endsWith(".md")).toList()) {
                sources.add(extract(file, directory));
            }
        }
        assertThat(sources).extracting(File::getName).contains("HelloRoute.java");

        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        StringWriter output = new StringWriter();
        try (StandardJavaFileManager manager = compiler.getStandardFileManager(null, null, null)) {
            List<String> options = List.of("-proc:none", "-d", directory.toString(), "-classpath", classpath());
            boolean compiled = compiler.getTask(
                    output, manager, null, options, null, manager.getJavaFileObjectsFromFiles(sources)).call();
            assertThat(compiled).as(output.toString()).isTrue();
        }
    }

    private static File extract(final Path snippet, final Path directory) throws IOException {
        Matcher block = BLOCK.matcher(Files.readString(snippet));
        assertThat(block.find()).as("%s holds a java block", snippet).isTrue();
        String code = block.group(1);
        Matcher name = CLASS.matcher(code);
        assertThat(name.find()).as("%s declares a public final class", snippet).isTrue();
        return Files.writeString(directory.resolve(name.group(1) + ".java"), code).toFile();
    }

    private static String classpath() throws URISyntaxException {
        List<String> entries = new ArrayList<>();
        for (Class<?> type : List.of(
                App.class, ObjectMapper.class, JsonProcessingException.class, JsonProperty.class, Nullable.class)) {
            entries.add(Path.of(type.getProtectionDomain().getCodeSource().getLocation().toURI()).toString());
        }
        return String.join(File.pathSeparator, entries);
    }
}
