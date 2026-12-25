plugins {
    `java-library`
}

group = "dev.spikard"
version = rootProject.version

repositories {
    mavenCentral()
}

val javaPackage = file("../../java")
val pom = javaPackage.resolve("pom.xml").readText()

fun tag(text: String, name: String): String =
    Regex("<$name>([^<]+)</$name>").find(text)?.groupValues?.get(1) ?: error("$name not found in $text")

dependencies {
    Regex("<dependency>.*?</dependency>", RegexOption.DOT_MATCHES_ALL)
        .findAll(pom.substringAfter("<dependencies>").substringBefore("</dependencies>"))
        .map { it.value }
        .filterNot { "<scope>" in it }
        .forEach { api("${tag(it, "groupId")}:${tag(it, "artifactId")}:${tag(it, "version")}") }
}

sourceSets {
    main {
        java.setSrcDirs(listOf(javaPackage.resolve("src/main/java")))
    }
}

tasks.withType<JavaCompile>().configureEach {
    options.release.set(tag(pom, "maven.compiler.release").toInt())
}
