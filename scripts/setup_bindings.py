"""Install binding dependencies from the corresponding package projects."""

import shutil
import subprocess
import tomllib
from pathlib import Path

gradle_projects = {
    "kotlin": "packages/kotlin",
    "kotlin_android": "packages/kotlin-android/src/main/kotlin/dev/spikard/android",
}
with Path("alef.toml").open("rb") as config:
    languages = tomllib.load(config)["workspace"]["languages"]


def _run(tool: str, *args: str) -> None:
    executable = shutil.which(tool)
    if executable is None:
        raise SystemExit(f"{tool} is required to set up the selected bindings")
    subprocess.run([executable, *args], check=True)


# Alef's built-in Kotlin setup assumes different Gradle project directories.
alef_languages = [language for language in languages if language not in gradle_projects]
if alef_languages:
    _run("alef", "setup", "--lang", ",".join(alef_languages))
for language, project in gradle_projects.items():
    if language in languages:
        _run("gradle", "-p", project, "--no-daemon", "tasks", "--all")
