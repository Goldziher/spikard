<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:47c87bd78835a65e9bcd72834c9a2d45214377769f0a23a912b5d4dc0502234a
Source-Hash: blake3:7a5f7851a1e1e076d97eddac7a5e20ec5527e9ca1eb23d4e1bf04dc0acedb51b
Schema-Version: v1
-->

# Testing And Fixtures

AsyncAPI helpers. The schema path exists in a Spikard repository checkout; elsewhere, use your own.

```bash
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
```

For Rust, Python, TypeScript and Ruby, `generate openapi` and `generate asyncapi` write tests beside the handlers: one for each operation or channel. A test fails until you write the handler that answers it.

- Validate a suspect AsyncAPI document before you generate from it.
- Regenerate the fixtures when the schema changes.
