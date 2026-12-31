import org.jetbrains.kotlin.gradle.dsl.JvmTarget
import java.io.IOException
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket
import java.util.concurrent.TimeUnit

plugins {
    kotlin("jvm") version "2.5.0"
    java
}

group = "dev.spikard"
version = "0.1.0"

java {
    sourceCompatibility = JavaVersion.VERSION_21
    targetCompatibility = JavaVersion.VERSION_21
}

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

repositories {
    mavenCentral()
}

dependencies {
    testImplementation("dev.spikard:spikard-kotlin:0.17.0-rc.11")
    testImplementation("org.junit.jupiter:junit-jupiter-api:6.1.3")
    testImplementation("org.junit.jupiter:junit-jupiter-engine:6.1.3")
    testImplementation("com.fasterxml.jackson.core:jackson-databind:2.23.1")
    testImplementation("com.fasterxml.jackson.datatype:jackson-datatype-jdk8:2.23.1")
    testImplementation("org.junit.platform:junit-platform-launcher:6.1.3")
    testImplementation(kotlin("test"))
}

// The tests send their requests to HarnessMain, a server of the Kotlin package in its own process. SUT_URL names
// it. MOCK_SERVER_URL keeps alef's MockServerListener from starting the mock server.
var harness: Process? = null

fun awaitHarness(
    process: Process,
    port: Int,
    log: File,
) {
    val deadline = System.nanoTime() + TimeUnit.SECONDS.toNanos(60)
    while (process.isAlive && System.nanoTime() < deadline) {
        try {
            Socket().use { it.connect(InetSocketAddress("127.0.0.1", port), 100) }
            return
        } catch (_: IOException) {
            Thread.sleep(50)
        }
    }
    process.destroyForcibly()
    throw GradleException("HarnessMain does not serve port $port:\n${log.readText()}")
}

val stopHarness =
    tasks.register("stopHarness") {
        doLast {
            harness?.let {
                it.destroy()
                if (!it.waitFor(10, TimeUnit.SECONDS)) it.destroyForcibly()
            }
        }
    }

tasks.test {
    useJUnitPlatform()
    finalizedBy(stopHarness)
    // A result of an earlier run says nothing about the package as it is now.
    outputs.upToDateWhen { false }
    doFirst {
        val port = ServerSocket(0).use { it.localPort }
        val log = layout.buildDirectory.file("harness.log").get().asFile
        log.parentFile.mkdirs()
        val builder =
            ProcessBuilder(
                javaLauncher.get().executablePath.asFile.path,
                "--enable-native-access=ALL-UNNAMED",
                "-Djava.library.path=${System.getProperty("native.lib.path") ?: "${rootDir}/../../target/release"}",
                "-cp",
                classpath.asPath,
                "dev.spikard.e2e.HarnessMain",
            ).redirectErrorStream(true).redirectOutput(log)
        builder.environment()["SPIKARD_SERVER_PORT"] = port.toString()
        val process = builder.start()
        harness = process
        awaitHarness(process, port, log)
        environment("SUT_URL", "http://127.0.0.1:$port")
        environment("MOCK_SERVER_URL", "http://127.0.0.1:$port")
    }
    val libPath = System.getProperty("native.lib.path") ?: "${rootDir}/../../target/release"
    systemProperty("java.library.path", libPath)
    systemProperty("jna.library.path", libPath)
    // Panama FFI bindings are compiled with --enable-preview against the
    // java.lang.foreign API, so the forked test worker must enable preview +
    // native access — otherwise the worker JVM aborts before JUnit starts and
    // Gradle reports a misleading "Gradle Test Executor N ... not in started or
    // detached state". Mirrors the Maven surefire argLine.
    jvmArgs("--enable-preview", "--enable-native-access=ALL-UNNAMED")
    // Resolve fixture paths (e.g. "docx/fake.docx") against test_documents/ when
    // the consumer ships such fixtures. Guard on existence: Gradle test workers
    // fail to fork if workingDir points at a directory that does not exist.
    val testDocuments = file("${rootDir}/../../test_documents")
    if (testDocuments.isDirectory) {
        workingDir = testDocuments
    }
}
