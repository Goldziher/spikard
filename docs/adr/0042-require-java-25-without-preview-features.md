---
status: proposed
date: 2026-12-25
decision-makers: ["Project maintainers"]
---

# Require Java 25 without preview features

## Context and Problem Statement

The Java package calls the C ABI through the Foreign Function & Memory (FFM) API in `java.lang.foreign`. Its `pom.xml` compiles for release 25 and passes `--enable-preview`. The flag does not mark every class: `javac` marks a class file as a preview one only when its source uses a preview language feature or a preview API. A marked class runs only on the exact Java release it was compiled for, and only when the application also starts with `--enable-preview`. The FFM API is final in Java 25, so the current classes may carry no marker. Nobody has inspected a published JAR to find out. No decision says which release the package needs, and the project's texts name different ones. Which Java release is the baseline, and may the package use preview features?

## Decision Drivers

- An application must be able to add the package without a JVM flag that affects all its code.
- The package must keep working on a newer Java release than the one that built it.
- The FFM API must be final in the baseline release.
- The baseline should be a release with long-term support, because a server stays on it for years.
- One manifest must hold the number, so that texts and the Kotlin package can follow it.

## Considered Options

- Java 25 without preview features
- Java 22 without preview features
- Java 21 with preview features
- Java 25 with preview features, as today

## Decision Outcome

Chosen option: "Java 25 without preview features", because it is the oldest release with long-term support in which the FFM API is final, and its class files also run on later releases.

- `maven.compiler.release` in `packages/java/pom.xml` is the baseline. Docs read it from there.
- No build, test or documentation step of the Java package passes `--enable-preview`, and neither does an example.
- `packages/kotlin` depends on the Java package, so it has the same baseline.
- The Kotlin-Android package uses JNI and has its own Android baseline. This decision does not cover it.
- A higher baseline needs a decision that amends this one.

`packages/java/pom.xml` is generated and still passes `--enable-preview` in three places, and `packages/kotlin/build.gradle.kts` still targets Java 21. The generator has to change first.

### Consequences

- Good, because the compiler rejects a preview feature. With the flag, one could slip in unnoticed, and the package would then need the flag in every application and run on one Java release only.
- Good, because the build, the tests and the Javadoc step stop asking for a flag that the FFM API does not need.
- Good, because the native bindings use only an API that later releases must keep.
- Bad, because an application on Java 17 or 21 cannot use the package.
- Neutral, because Java still prints a warning for native access unless the application starts with `--enable-native-access`.

### Confirmation

`javap -v` on a class of the published JAR shows `major version: 69` and `minor version: 0`; a class file that uses a preview feature has the minor version 65535. Check every class, because the marker is set per class. The Java tests in CI run on Java 25 without `--enable-preview`.

## Pros and Cons of the Options

### Java 25 without preview features

- Good, because it has long-term support.
- Bad, because it is the newest of the releases with long-term support, so some applications are not on it yet.

### Java 22 without preview features

- Good, because it is the first release in which the FFM API is final, so it admits the most applications without a flag.
- Bad, because Java 22 to 24 have no long-term support. Supporting them means testing releases that get no fixes.

### Java 21 with preview features

- Good, because it has long-term support and is in wide use.
- Bad, because the FFM API is a preview there. The application needs the flag, and a package compiled for Java 21 does not run on any other release.

### Java 25 with preview features, as today

- Good, because nothing changes.
- Bad, because the FFM API does not need the flag, although the build, the tests and the Javadoc step pass it.
- Bad, because a preview feature could enter the source without a build failure and tie the JAR to Java 25 and to the flag. Whether a class of the published JAR carries the marker today is not known.

## More Information

- [JEP 454](https://openjdk.org/jeps/454) makes the FFM API final in Java 22. [JEP 442](https://openjdk.org/jeps/442) is its preview in Java 21.
- [JEP 12](https://openjdk.org/jeps/12) defines preview features and their class files.
- ADR 0026 sets the tiers: Java and Kotlin are preview bindings.
