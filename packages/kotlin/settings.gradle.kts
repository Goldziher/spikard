rootProject.name = "spikard-kotlin"

// The Java package, compiled from its sources. Its group, name and version are those of the Maven
// artifact, so the published POM depends on `dev.spikard:spikard`.
include(":spikard")
project(":spikard").projectDir = file("java-artifact")
