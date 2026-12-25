# Errors

A failed MCP call and a CLI run with `--format json` return the same report:

```json
{
  "error": {
    "code": "write_conflict",
    "message": "...",
    "causes": [],
    "location": { "path": "generated/models.py", "line": null, "column": null },
    "hint": "..."
  }
}
```

Branch on `code`, not on `message`. Follow `hint` if it is not null. Otherwise look the code up:

```bash
spikard explain write_conflict
```

The MCP tool `explain_error` takes the same `code`. Both return its meaning, when it occurs, and the fixes.

| Exit code | Codes |
| --- | --- |
| 1 | `internal_error` |
| 2 | `usage_error`, `path_outside_root`, `path_unresolvable`, `no_project_root` |
| 3 | `input_not_found`, `invalid_input` |
| 4 | `stale_output` |
| 5 | `write_conflict` |

`spikard doctor` exits with 6 when a check failed. An invalid schema is a result of `validate` with `valid: false`, not an error of the tool; the CLI exits with 3.

## Existing files

- A file that Spikard generated is replaced. A file that it created for the user to edit stays.
- Any other file in the way is a `write_conflict`, and the run stops before the first write.
- Call with `dry_run` first to see the action for every file. Pass `force` only if the user agrees to lose the content.
