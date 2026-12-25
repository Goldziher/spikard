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
