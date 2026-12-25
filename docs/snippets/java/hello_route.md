```java
import dev.spikard.App;
import dev.spikard.ServerConfig;

public final class HelloRoute {
    public static void main(String[] args) {
        ServerConfig config = ServerConfig.builder().withHost("127.0.0.1").withPort(8000).build();
        try (App app = new App()) {
            app.config(config);
            app.get("/hello", request -> """
                {"status_code": 200, "headers": {}, "content": {"message": "Hello, World!"}}""");
            app.run();
        }
    }
}
```
