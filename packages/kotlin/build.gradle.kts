import com.vanniktech.maven.publish.JavadocJar
import com.vanniktech.maven.publish.KotlinJvm
import org.jetbrains.kotlin.gradle.dsl.JvmTarget

buildscript {
    dependencies {
        classpath("com.vanniktech:gradle-maven-publish-plugin:0.37.0")
    }
}

plugins {
    `java-library`
    kotlin("jvm") version "2.4.10"
    id("com.vanniktech.maven.publish") version "0.37.0"
}

group = "dev.spikard"
version = "0.18.0"

repositories {
    mavenCentral()
}

dependencies {
    api("net.java.dev.jna:jna:5.19.1")
    // Jackson is on the public surface because the alef-emitted Java records
    // include `@JsonProperty` annotations for serialization round-tripping.
    api("com.fasterxml.jackson.core:jackson-annotations:2.22")
    api("com.fasterxml.jackson.core:jackson-databind:2.22.1")
    api("com.fasterxml.jackson.datatype:jackson-datatype-jdk8:2.22.1")
    // jspecify ships the `@Nullable` / `@NonNull` annotations referenced by the
    // alef-emitted Java facade; it must be on the api configuration so Kotlin
    // consumers see the annotations on cross-language types.
    api("org.jspecify:jspecify:1.0.1")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    testImplementation("org.jetbrains.kotlin:kotlin-test:2.4.10")
    testImplementation("junit:junit:4.13.2")
}

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

// Include the alef-emitted Java facade (sibling package) so the Kotlin object
// can call into the JNA-loaded native bridge. The Kotlin backend places its
// generated files in a sub-package (`<group>.kt`) to avoid colliding with the
// Java facade that uses the canonical `<group>` package.
sourceSets {
    main {
        java {
            // Pull in the Java facade emitted by the alef Java backend so the
            // Kotlin module compiles against the same on-disk sources. The alef
            // Java backend writes to `packages/java/` (package-root layout), not
            // the Maven `src/main/java/` convention.
            srcDir("../java")
            exclude("src/test/**")
        }
    }
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

// JNA needs the native lib on java.library.path; default to the workspace
// `target/release` cargo output. Override with `-Pnative.lib.path=<dir>`.
tasks.withType<Test>().configureEach {
    val libPath = (project.findProperty("native.lib.path") as String?) ?: "$rootDir/../../target/release"
    systemProperty("jna.library.path", libPath)
    systemProperty("java.library.path", libPath)
    useJUnit()
}

// Publish to Maven Central via the vanniktech plugin: signs all publications
// and uploads with publishingType=AUTOMATIC, so `publishAndReleaseToMavenCentral`
// auto-releases the Central Portal deployment (the bare `maven-publish` plugin
// can only stage, leaving the artifact unreleased). The Kotlin-specific
// artifactId disambiguates this module from the sibling Java facade in the same
// Maven group; the version is inherited from the top-level `version` above
// (kept current by `alef sync-versions`), so it is omitted from `coordinates`.
mavenPublishing {
    configure(
        KotlinJvm(
            javadocJar = JavadocJar.Empty(),
            sourcesJar = true,
        ),
    )

    publishToMavenCentral()
    signAllPublications()

    coordinates(
        groupId = "dev.spikard",
        artifactId = "spikard-kotlin",
    )

    pom {
        name.set("spikard-kotlin")
        description.set("Codegen-first polyglot web toolkit with a Rust core and bindings for 14 languages")
        url.set("https://github.com/Goldziher/spikard")
        licenses {
            license {
                name.set("MIT")
                url.set("https://opensource.org/licenses/MIT")
            }
        }
        developers {
            developer {
                name.set("Na'aman Hirschfeld")
                email.set("nhirschfeld@gmail.com")
            }
        }
        scm {
            url.set("https://github.com/Goldziher/spikard")
            connection.set("scm:git:git://github.com/Goldziher/spikard.git")
            developerConnection.set("scm:git:ssh://git@github.com/Goldziher/spikard.git")
        }
    }
}
