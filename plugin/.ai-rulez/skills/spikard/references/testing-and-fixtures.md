# Testing And Fixtures

AsyncAPI helpers. The schema path exists in a Spikard repository checkout; elsewhere, use your own.

```bash
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
```

For Rust, Python, TypeScript and Ruby, `generate openapi` and `generate asyncapi` write tests beside the handlers: one for each operation or channel. A test fails until you write the handler that answers it.

- Validate a suspect AsyncAPI document before you generate from it.
- Regenerate the fixtures when the schema changes.
