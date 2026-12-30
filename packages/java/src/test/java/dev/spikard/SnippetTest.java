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
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;
import javax.tools.JavaCompiler;
import javax.tools.StandardJavaFileManager;
import javax.tools.ToolProvider;
import org.assertj.core.api.Assertions;
import org.jspecify.annotations.Nullable;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/** Compiles the documentation snippets against this package. */
class SnippetTest {
    private static final Path SNIPPETS = Path.of("..", "..", "docs", "snippets", "java");
    private static final Pattern BLOCK = Pattern.compile("```java\\R(.*?)```", Pattern.DOTALL);
    private static final Pattern CLASS = Pattern.compile("(?m)^(?:public )?(?:final )?class (\\w+)");

    @Test
    void everySnippetCompiles(@TempDir final Path directory) throws Exception {
        // The snippets of a topic form one program. Each program has its own class Main.
        Map<Path, List<Path>> topics;
        try (Stream<Path> files = Files.walk(SNIPPETS)) {
            topics = files.filter(path -> path.toString().endsWith(".md"))
                    .collect(Collectors.groupingBy(path -> SNIPPETS.relativize(path.getParent())));
        }
        assertThat(topics.keySet())
                .extracting(Path::toString)
                .contains("error-handling", "hello-world", "testing");

        for (Map.Entry<Path, List<Path>> topic : topics.entrySet()) {
            compile(topic.getValue(), Files.createDirectories(directory.resolve(topic.getKey())));
        }
    }

    private static void compile(final List<Path> snippets, final Path directory) throws Exception {
        List<File> sources = new ArrayList<>();
        for (Path snippet : snippets) {
            sources.addAll(extract(snippet, directory));
        }

        JavaCompiler compiler = ToolProvider.getSystemJavaCompiler();
        StringWriter output = new StringWriter();
        try (StandardJavaFileManager manager = compiler.getStandardFileManager(null, null, null)) {
            List<String> options = List.of("-proc:none", "-d", directory.toString(), "-classpath", classpath());
            boolean compiled = compiler.getTask(
                    output, manager, null, options, null, manager.getJavaFileObjectsFromFiles(sources)).call();
            assertThat(compiled).as("%s: %s", snippets, output).isTrue();
        }
    }

    private static List<File> extract(final Path snippet, final Path directory) throws IOException {
        List<File> sources = new ArrayList<>();
        Matcher block = BLOCK.matcher(Files.readString(snippet));
        while (block.find()) {
            String code = block.group(1);
            Matcher name = CLASS.matcher(code);
            assertThat(name.find()).as("%s declares a class", snippet).isTrue();
            Path source = directory.resolve(name.group(1) + ".java");
            assertThat(source).as("%s declares a class of its topic again", snippet).doesNotExist();
            sources.add(Files.writeString(source, code).toFile());
        }
        assertThat(sources).as("%s holds a java block", snippet).isNotEmpty();
        return sources;
    }

    private static String classpath() throws URISyntaxException {
        List<String> entries = new ArrayList<>();
        for (Class<?> type : List.of(
                App.class,
                ObjectMapper.class,
                JsonProcessingException.class,
                JsonProperty.class,
                Nullable.class,
                Test.class,
                Assertions.class)) {
            entries.add(Path.of(type.getProtectionDomain().getCodeSource().getLocation().toURI()).toString());
        }
        return String.join(File.pathSeparator, entries);
    }
}
