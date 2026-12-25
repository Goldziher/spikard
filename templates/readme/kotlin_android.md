# {{ name }}

{{ description }}

> [!IMPORTANT]
> **spikard is experimental and pre-1.0.** APIs change between releases and not every binding is at the
> same level of maturity, so it is not yet recommended for production. Feedback is genuinely wanted at
> this stage — [open an issue](https://github.com/Goldziher/spikard/issues) if something is wrong,
> awkward, or missing.
{% include 'partials/tier.md.jinja' %}

## Installation

Add the AAR to your Android module's `build.gradle.kts`:

```kotlin title="build.gradle.kts"
dependencies {
    implementation("{{ package_name }}:{{ version }}")
}
```

## Resources

- **[API reference]({{ docs_url }}/reference/api-kotlin-android/)** — types and functions of this package
- **[Repository]({{ repository }})** — source code, examples, and issues

## License

{{ license }} License — see [LICENSE]({{ repository }}/blob/main/LICENSE) for details.
