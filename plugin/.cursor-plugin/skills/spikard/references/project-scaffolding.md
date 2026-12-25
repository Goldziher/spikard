<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:06594b4efe332dea91ded3e2e7a6292b694a31da36b9f0c8739e544f5f850ee9
Source-Hash: blake3:7a5f7851a1e1e076d97eddac7a5e20ec5527e9ca1eb23d4e1bf04dc0acedb51b
Schema-Version: v1
-->

# Project Scaffolding

Use `spikard init` or the `init_project` MCP tool to create a new app skeleton.

Example:

```bash
spikard init my_service --lang python --dir .
```

Supported languages:

- `python`
- `typescript`
- `rust`
- `ruby`
- `php`
- `elixir`

Behavior:

- The project directory is `DIR/NAME`. The command fails if it already exists.
- The response includes the created files and next steps.
- Each language has its own naming rules. If a name is rejected, choose another name.

Use scaffolding first when:

- starting a new service
- creating a language-specific example
