import com.vanniktech.maven.publish.JavadocJar
import com.vanniktech.maven.publish.KotlinJvm
import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.net.ServerSocket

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

// The Java package states the JDK baseline and the version of the artifact this one extends.
val javaPom = file("../java/pom.xml").readText()
val jdkBaseline =
    Regex("<maven\\.compiler\\.release>(\\d+)</").find(javaPom)?.groupValues?.get(1)
        ?: error("packages/java/pom.xml states no maven.compiler.release")
val javaVersion = javaPom.substringAfter("<artifactId>spikard</artifactId>").substringAfter("<version>").substringBefore("<")
check(javaVersion == version) {
    "packages/kotlin is at $version but packages/java is at $javaVersion; run `mise run alef:sync`"
}

repositories {
    mavenCentral()
}

dependencies {
    api(project(":spikard"))
    api("org.jetbrains.kotlinx:kotlinx-coroutines-core:1.11.0")
    implementation("com.fasterxml.jackson.module:jackson-module-kotlin:2.23.1")
    testImplementation(kotlin("test"))
    testImplementation("org.junit.jupiter:junit-jupiter:6.1.3")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher:6.1.3")
}

java {
    sourceCompatibility = JavaVersion.toVersion(jdkBaseline)
    targetCompatibility = JavaVersion.toVersion(jdkBaseline)
}

kotlin {
    explicitApi()
    compilerOptions {
        jvmTarget.set(JvmTarget.fromTarget(jdkBaseline))
    }
}

// The Java artifact needs the C library on java.library.path; default to the workspace
// `target/release` cargo output. Override with `-Pnative.lib.path=<dir>`.
tasks.withType<Test>().configureEach {
    val libPath = (project.findProperty("native.lib.path") as String?) ?: "$rootDir/../../target/release"
    systemProperty("java.library.path", libPath)
    jvmArgs("--enable-native-access=ALL-UNNAMED")
    useJUnitPlatform()
    // The server reads its port from the environment, and a JVM cannot change its own.
    doFirst {
        ServerSocket(0).use { environment("SPIKARD_SERVER_PORT", it.localPort) }
    }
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
        description.set("Suspend route handlers, a route DSL and request helpers for the Spikard Java artifact")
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
