---
type: Decision
title: Java and JVM Conventions
paths:
  - "**/*.java"
  - "**/pom.xml"
  - "**/build.gradle*"
x-ai-rulez:
  kind: rule
  id: java
  metadata:
    priority: high
---

This file replaces the shared Java rule of the `xberg-languages` include, which names an older Java version.

- Java 25, without preview features: `maven.compiler.release` in `packages/java/pom.xml` is the baseline, and ADR 0042 (proposed) gives the reason. The "Java 21+" of the shared rule for JVM bindings does not apply here.
- Records, sealed types, pattern matching, `final` fields, `Optional` only as a return type.
- Checkstyle (`packages/java/checkstyle.xml`), plus Spotless and PMD where the repo's Java lint task runs them; JUnit 5 with AssertJ; Maven as the repo's tasks invoke it.
- Specific exceptions only; try-with-resources for `AutoCloseable`.
