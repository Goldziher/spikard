import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    kotlin("jvm") version "2.4.10"
    java
}

group = "dev.spikard"
version = "0.1.0"

java {
    sourceCompatibility = JavaVersion.VERSION_25
    targetCompatibility = JavaVersion.VERSION_25
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_25)
    }
}

repositories {
    mavenCentral()
}

dependencies {
    // This contract suite talks HTTP to the mock server and calls no binding API, so it depends on no
    // Spikard artifact. packages/kotlin/src/test drives the binding's own server.
    testImplementation("org.junit.jupiter:junit-jupiter-api:6.1.3")
    testImplementation("org.junit.jupiter:junit-jupiter-engine:6.1.3")
    testImplementation("com.fasterxml.jackson.core:jackson-databind:2.19.0")
    testImplementation("com.fasterxml.jackson.datatype:jackson-datatype-jdk8:2.19.0")
    testImplementation("org.junit.platform:junit-platform-launcher:6.1.3")
    testImplementation(kotlin("test"))
}

tasks.test {
    useJUnitPlatform()
    // Resolve fixture paths (e.g. "docx/fake.docx") against test_documents/ when
    // the consumer ships such fixtures. Guard on existence: Gradle test workers
    // fail to fork if workingDir points at a directory that does not exist.
    val testDocuments = file("${rootDir}/../../test_documents")
    if (testDocuments.isDirectory) {
        workingDir = testDocuments
    }
}
