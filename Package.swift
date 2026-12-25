// swift-tools-version: 6.2
// The published manifest: `.package(url: "https://github.com/Goldziher/spikard", from: "...")`.
//
// It links the library of a GitHub release. On `main` the version and the checksum are tokens,
// because a release has a checksum only after its build. The publish workflow replaces both and
// moves the tag to the result, so depend on a tag and not on `main`.
//
// `packages/swift/Package.swift` is the manifest for development in this repository.
// Spikard for Swift is experimental (Tier 3, ADR 0026): any release may break it.
import PackageDescription

let package = Package(
  name: "Spikard",
  platforms: [
    .macOS(.v13),
    .iOS(.v16),
  ],
  products: [
    .library(name: "Spikard", targets: ["Spikard"])
  ],
  targets: [
    // RustBridgeC: C headers target. Swift files in RustBridge import this to
    // access C types (RustStr, etc.) produced by swift-bridge.
    // publicHeadersPath: "." exposes the headers.
    .target(
      name: "RustBridgeC",
      path: "packages/swift/Sources/RustBridgeC",
      publicHeadersPath: "."
    ),
    // RustBridgeBinary: pre-built static library for macOS, the iOS device and
    // the iOS simulator (arm64 only), and Linux (arm64, x86_64). The artifactbundle
    // ships `.a` files only — SwiftPM binary targets cannot supply Swift
    // modules, so the swift-bridge generated Swift sources live in the
    // sibling RustBridge target below and link against this binary.
    .binaryTarget(
      name: "RustBridgeBinary",
      url: "https://github.com/Goldziher/spikard/releases/download/v__SPIKARD_RELEASE_VERSION__/Spikard-rs.artifactbundle.zip",
      checksum: "__ALEF_SWIFT_CHECKSUM__"
    ),
    // RustBridge: Swift wrapper module owning the swift-bridge generated
    // sources. Depends on RustBridgeC for C type declarations and on
    // RustBridgeBinary so the linker picks up the static library symbols.
    .target(
      name: "RustBridge",
      dependencies: ["RustBridgeC", "RustBridgeBinary"],
      path: "packages/swift/Sources/RustBridge",
      // swift-bridge's generated async glue (`withCheckedThrowingContinuation` fed by a
      // non-`@Sendable` callback) does not pass Swift 6 region-isolation checking: every
      // `async fn` bridge function fails with "sending 'rustFnRetVal' risks causing data
      // races". The generated code is not ours to edit, so this target stays in Swift 5
      // language mode; the facade module keeps the manifest's default. ~keep
      swiftSettings: [.swiftLanguageMode(.v5)],
      // The pre-built static library inside RustBridgeBinary references Apple
      // system frameworks (e.g. reqwest's proxy detection pulls in the Rust
      // `system_configuration` crate → `SC*` symbols) and native system
      // libraries (e.g. the archive/`xz2` path pulls in `lzma-sys` →
      // `_lzma_stream_decoder`). The artifactbundle ships only the `.a`, so these
      // must be linked by the consumer. `liblzma` ships in the macOS SDK and on
      // Linux.
      linkerSettings: [
        .linkedLibrary("lzma"),
        // Same reasoning as lzma: the bzip2 crates (archive/zip/unhwp) emit
        // `-lbz2`, surfacing undefined `_BZ2_bzDecompress*`. `libbz2` ships in
        // the macOS SDK and on Linux.
        .linkedLibrary("bz2"),
        // The pre-built static library pulls in C++ dependencies (onnxruntime,
        // tesseract, ClipperLib) that reference the C++ runtime/ABI
        // (`__cxa_throw`, `__gxx_personality_v0`, `__cxa_guard_acquire`, ...). A
        // `.a` archive does not carry the transitive `-lc++`/`-lstdc++`
        // system-lib dependency, so the consumer must link the C++ standard
        // library explicitly or the final link fails with undefined symbols
        // from those crates.
        .linkedLibrary("c++", .when(platforms: [.macOS, .iOS])),
        .linkedLibrary("stdc++", .when(platforms: [.linux])),
        .linkedFramework("Security", .when(platforms: [.macOS, .iOS])),
        .linkedFramework("CoreFoundation", .when(platforms: [.macOS, .iOS])),
        .linkedFramework("OpenDirectory", .when(platforms: [.macOS])),
        .linkedFramework("SystemConfiguration", .when(platforms: [.macOS])),
      ]
    ),
    .target(
      name: "Spikard",
      dependencies: ["RustBridge", "RustBridgeC"],
      path: "packages/swift/Sources/Spikard",
      // ConfiguredApp.swift replaces App.swift; see crates/spikard-alef-ext/src/emit/swift.rs.
      exclude: ["LICENSE", "App.swift"]
    ),
  ]
)
