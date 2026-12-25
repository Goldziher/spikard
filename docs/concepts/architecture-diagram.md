# Architecture Diagram

A request passes through the Rust core, which routes, checks and validates it, and then reaches the handler through the
bridge of the language binding. The arrows show the request; the response takes the same way back.

```mermaid
graph TD
  A["HTTP client"]

  subgraph Core["Rust core (Axum)"]
    M["Middleware<br/>(timeout, request ID, auth,<br/>rate limit, CORS, compression)"]
    V["Validation<br/>(parameters and body)"]
    H["Handler dispatch"]
  end

  subgraph Handlers["Your handler"]
    R["Rust"]
    subgraph Bridges["Through a generated bridge"]
      P["Python<br/>PyO3"]
      N["TypeScript/Node<br/>napi-rs"]
      RB["Ruby<br/>Magnus"]
      PH["PHP<br/>ext-php-rs"]
      E["Elixir<br/>Rustler"]
      F["Go, Java, Kotlin, C#, Zig<br/>C ABI"]
      O["Dart, Swift<br/>their own bridge crates"]
    end
  end

  A --> M --> V --> H
  H --> R
  H --> P & N & RB & PH & E & F & O
  M -. "401, 403, 408, 413, 429" .-> A
  V -. "400, 422" .-> A
```

Kotlin runs on the Java package. A C program calls the same C ABI directly, through the `spikard-ffi` library.

WebAssembly and Kotlin for Android are not in the diagram, because their packages have no server.
