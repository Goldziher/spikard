<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:10a6cd10c2d52a70c1bc06f1b84e1de5a7085929c4412fb16a68dd87587fda5c
Source-Hash: blake3:794c727549a5d50094a9288d5f57bee13bc4662978cba98f1d5680930162a4c8
Schema-Version: v1
-->

# Testing And Fixtures

AsyncAPI helpers. The schema path exists in a Spikard repository checkout; elsewhere, use your own.

```bash
spikard validate-asyncapi testing_data/schemas/chat-service.asyncapi.yaml
spikard testing asyncapi fixtures testing_data/schemas/chat-service.asyncapi.yaml --output generated_fixtures
spikard testing asyncapi test-app testing_data/schemas/chat-service.asyncapi.yaml --lang python --output app.py
spikard testing asyncapi all testing_data/schemas/chat-service.asyncapi.yaml --output generated_bundle
```

`all` writes the fixtures to `generated_bundle/testing_data/` and one test app per language to `generated_bundle/apps/`.

The `testing asyncapi` commands do not check the generated code with the target language's tools. Run or compile a generated test app before you rely on it.

- Validate a suspect AsyncAPI document before you generate from it.
- Regenerate the fixtures and the test apps together when the schema changes.
- Write to a new directory: existing files are overwritten.
