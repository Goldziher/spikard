//! Native library archives for the Go binding: their names and the platforms they cover.
//!
//! `[go_native]` in `spikard-http.toml` is the one list. This module writes it into `cmd/setup`,
//! which downloads the archives, and limits the cgo link flags in `binding.go` to it.
//!
//! It also changes three things in alef's `cmd/setup`; `native_assets.go.jinja` holds the replacements.
//! The files are published in the cache only when the extraction is complete, the C library is read
//! from the running system, and there is no `-link` option: a static link does not work on every
//! published platform. ~keep

#![allow(
    clippy::literal_string_with_formatting_args,
    reason = "the literals hold archive-name placeholders and cgo's ${SRCDIR}, not format arguments"
)]

use crate::config::{GoNativeConfig, HttpExtensionConfig};
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::publish::platform::RustTarget;
use anyhow::{Context as _, Result, ensure};
use minijinja::{Environment, context};
use std::collections::BTreeSet;
use std::path::PathBuf;

const VERSION_PLACEHOLDER: &str = "{version}";
const PLATFORM_PLACEHOLDER: &str = "{platform}";

/// Version used in the generated test of the archive name.
const EXAMPLE_VERSION: &str = "1.2.3";

const MUSL_SUFFIX: &str = "-musl";

/// Marks the platform directory in alef's cgo link flags: `-L${SRCDIR}/.lib/<platform>`.
const LINK_DIR_PREFIX: &str = " LDFLAGS: -L${SRCDIR}/.lib/";

/// alef's archive name, which no spikard release uses.
const ALEF_ASSET_NAME: &str = "\tassetName := fmt.Sprintf(\"%s-go-v%s-%s.tar.gz\", assetPrefix, version, platform)\n";
const RELEASE_ASSET_NAME: &str = "\tassetName := releaseAssetName(version, platform)\n";

const ALEF_ASSET_COMMENT: &str = "`<assetPrefix>-go-v<version>-<os>-<arch>.tar.gz` release assets";
const RELEASE_ASSET_COMMENT: &str = "release archives named by assetNameTemplate";

const PLATFORM_DETECTED: &str = "\t\treturn fmt.Errorf(\"determine platform: %w\", err)\n\t}\n";
const PLATFORM_CHECK: &str = "\tif err := requirePublishedPlatform(platform); err != nil {\n\t\treturn err\n\t}\n";

const ALEF_PLATFORM_HELP: &str = "\"release platform override (for example linux-x86_64-musl)\"";
const RELEASE_PLATFORM_HELP: &str = "\"release platform override: \"+strings.Join(publishedPlatforms, \", \")";

const ALEF_PLATFORM_USAGE: &str = "-platform linux-x86_64-musl # select a release platform";

/// The end of alef's `downloadAndVerify`, which extracts straight into the cache except for a Linux dynamic link.
const ALEF_EXTRACTION: &str = concat!(
    "\tif err := os.MkdirAll(cacheDir, 0o755); err != nil {\n",
    "\t\treturn fmt.Errorf(\"mkdir %s: %w\", cacheDir, err)\n",
    "\t}\n",
    "\tif runtime.GOOS == \"linux\" && link == \"dynamic\" {\n",
    "\t\tif err := installLinuxDynamic(bytes.NewReader(body), cacheDir); err != nil {\n",
    "\t\t\treturn fmt.Errorf(\"install %s: %w\", assetName, err)\n",
    "\t\t}\n",
    "\t} else if err := extractTarGz(bytes.NewReader(body), cacheDir); err != nil {\n",
    "\t\treturn fmt.Errorf(\"extract %s: %w\", assetName, err)\n",
    "\t}\n",
    "\treturn nil\n",
);
const ATOMIC_EXTRACTION: &str = concat!(
    "\tif err := installNativeLibrary(bytes.NewReader(body), cacheDir, link); err != nil {\n",
    "\t\treturn fmt.Errorf(\"install %s: %w\", assetName, err)\n",
    "\t}\n",
    "\treturn nil\n",
);

/// alef's C library detection, which takes any installed musl loader for a musl host.
const ALEF_MUSL_DETECTION: &str = concat!(
    "func hostUsesMusl() bool {\n",
    "\tif fileExists(\"/etc/alpine-release\") {\n",
    "\t\treturn true\n",
    "\t}\n",
    "\tmatches, _ := filepath.Glob(\"/lib/ld-musl-*.so.1\")\n",
    "\tif len(matches) > 0 {\n",
    "\t\treturn true\n",
    "\t}\n",
    "\tout, _ := exec.Command(\"ldd\", \"--version\").CombinedOutput()\n",
    "\treturn strings.Contains(strings.ToLower(string(out)), \"musl\")\n",
    "}\n\n",
);

/// alef's `-link` option. `cmd/setup` links dynamically only.
const ALEF_LINK_OPTION: &str =
    "\tflag.StringVar(&opts.link, \"link\", \"dynamic\", \"native link mode: dynamic or static\")\n";
const DYNAMIC_LINK: &str = "\topts.link = \"dynamic\"\n";
const LINK_USAGE: &str = "cmd/setup -link static ";

const LINKER_FLAGS: &str = "func linkerFlags(cacheDir, link string, includeDynamicLibrary bool) (string, error) {\n";

/// go/build reports `malformed #cgo argument` for the backslashes of a Windows cache path.
const SLASHED_CACHE_DIR: &str =
    "\t// Go refuses a backslash in a #cgo line.\n\tcacheDir = filepath.ToSlash(cacheDir)\n";

/// The flags of `-print-env`. Go accepts quotes around a whole flag in `CGO_LDFLAGS`, and keeps quotes inside one.
const ALEF_WINDOWS_ENV_FLAGS: &str = "fmt.Sprintf(\"-L%q -l%s\", cacheDir, ffiLibName)";
const WINDOWS_ENV_FLAGS: &str = "fmt.Sprintf(`\"-L%s\" -l%s`, cacheDir, ffiLibName)";
const ALEF_ENV_FLAGS: &str = "fmt.Sprintf(\"-L%q -Wl,-rpath,%q -l%s\", cacheDir, cacheDir, ffiLibName)";
const ENV_FLAGS: &str = "fmt.Sprintf(`\"-L%s\" \"-Wl,-rpath,%s\" -l%s`, cacheDir, cacheDir, ffiLibName)";

fn go_native(cfg: &HttpExtensionConfig) -> Result<&GoNativeConfig> {
    cfg.go_native
        .as_ref()
        .context("spikard-http.toml has no [go_native] table; Go generation needs its asset_name and targets")
}

/// Resolve the configured Rust targets to alef's Go platform labels, in configuration order.
fn platforms(native: &GoNativeConfig) -> Result<Vec<String>> {
    ensure!(!native.targets.is_empty(), "[go_native].targets is empty");
    let mut seen = BTreeSet::new();
    native
        .targets
        .iter()
        .map(|triple| {
            let target = RustTarget::parse(triple).with_context(|| format!("[go_native].targets: {triple}"))?;
            let platform = target.platform_for(Language::Go);
            ensure!(
                seen.insert(platform.clone()),
                "[go_native].targets lists {platform} twice"
            );
            Ok(platform)
        })
        .collect()
}

fn asset_name(template: &str, version: &str, platform: &str) -> String {
    template
        .replace(VERSION_PLACEHOLDER, version)
        .replace(PLATFORM_PLACEHOLDER, platform)
}

/// Emit `cmd/setup/native_assets.go` and its test.
///
/// # Errors
///
/// Returns an error if `[go_native]` is missing or invalid, or if a template fails to render.
pub fn emit(env: &Environment<'static>, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let native = go_native(cfg)?;
    for placeholder in [VERSION_PLACEHOLDER, PLATFORM_PLACEHOLDER] {
        ensure!(
            native.asset_name.contains(placeholder),
            "[go_native].asset_name must contain {placeholder}"
        );
    }
    let platforms = platforms(native)?;
    let ctx = context! {
        asset_name => native.asset_name.as_str(),
        example_platform => platforms[0].as_str(),
        example_asset => asset_name(&native.asset_name, EXAMPLE_VERSION, &platforms[0]),
        platforms => platforms,
    };
    ["native_assets.go", "native_assets_test.go"]
        .into_iter()
        .map(|name| -> Result<GeneratedFile> {
            let content = env.get_template(&format!("{name}.jinja"))?.render(&ctx)?;
            Ok(GeneratedFile {
                path: PathBuf::from("packages/go/cmd/setup").join(name),
                content,
                generated_header: true,
            })
        })
        .collect()
}

/// Point alef's `cmd/setup/main.go` and `binding.go` at the configured archives.
///
/// # Errors
///
/// Returns an error if `[go_native]` is missing or invalid, or if alef emits either file in a form
/// this does not recognize, so that an alef upgrade cannot restore the wrong names silently.
pub fn use_release_archives(files: &mut [GeneratedFile], cfg: &HttpExtensionConfig) -> Result<()> {
    let platforms = platforms(go_native(cfg)?)?;
    let setup = find_file(files, "cmd/setup/main.go")?;
    setup.content = rewrite_setup(&setup.content, &platforms[0])?;
    let binding = find_file(files, "binding.go")?;
    binding.content = keep_published_link_flags(&binding.content, &platforms)?;
    Ok(())
}

fn find_file<'a>(files: &'a mut [GeneratedFile], suffix: &str) -> Result<&'a mut GeneratedFile> {
    files
        .iter_mut()
        .find(|file| file.path.ends_with(suffix))
        .with_context(|| format!("alef did not emit {suffix} for the Go binding"))
}

fn rewrite_setup(source: &str, example_platform: &str) -> Result<String> {
    let checked = format!("{PLATFORM_DETECTED}{PLATFORM_CHECK}");
    let usage = format!("-platform {example_platform}      # select a release platform");
    let slashed = format!("{LINKER_FLAGS}{SLASHED_CACHE_DIR}");
    let mut content = without_link_usage(&without_asset_prefix(source)?)?;
    for (from, to) in [
        (ALEF_ASSET_NAME, RELEASE_ASSET_NAME),
        (ALEF_ASSET_COMMENT, RELEASE_ASSET_COMMENT),
        (PLATFORM_DETECTED, checked.as_str()),
        (ALEF_PLATFORM_HELP, RELEASE_PLATFORM_HELP),
        (ALEF_PLATFORM_USAGE, usage.as_str()),
        (LINKER_FLAGS, slashed.as_str()),
        (ALEF_WINDOWS_ENV_FLAGS, WINDOWS_ENV_FLAGS),
        (ALEF_ENV_FLAGS, ENV_FLAGS),
        (ALEF_EXTRACTION, ATOMIC_EXTRACTION),
        (ALEF_MUSL_DETECTION, ""),
        (ALEF_LINK_OPTION, DYNAMIC_LINK),
    ] {
        ensure!(
            content.matches(from).count() == 1,
            "cmd/setup/main.go: expected {from:?} exactly once; alef changed its template, so update go_native.rs"
        );
        content = content.replacen(from, to, 1);
    }
    ensure!(
        !content.contains("assetPrefix"),
        "cmd/setup/main.go: alef uses assetPrefix in a new place; update go_native.rs"
    );
    Ok(content)
}

/// Drop the `assetPrefix` constant, which only alef's archive name used.
fn without_asset_prefix(source: &str) -> Result<String> {
    let is_declaration = |line: &&str| line.trim_start().starts_with("assetPrefix ");
    ensure!(
        source.lines().filter(is_declaration).count() == 1,
        "cmd/setup/main.go: expected one assetPrefix constant; alef changed its template, so update go_native.rs"
    );
    Ok(source
        .split_inclusive('\n')
        .filter(|line| !is_declaration(line))
        .collect())
}

/// Drop the usage line of the `-link` option.
fn without_link_usage(source: &str) -> Result<String> {
    let is_usage = |line: &&str| line.contains(LINK_USAGE);
    ensure!(
        source.lines().filter(is_usage).count() == 1,
        "cmd/setup/main.go: expected one {LINK_USAGE:?} usage line; alef changed its template, so update go_native.rs"
    );
    Ok(source.split_inclusive('\n').filter(|line| !is_usage(line)).collect())
}

/// Keep the `#cgo` link flags of the published platforms and drop the rest.
///
/// cgo build constraints cannot tell musl from glibc, so a musl platform uses the flags of its
/// glibc counterpart.
fn keep_published_link_flags(source: &str, platforms: &[String]) -> Result<String> {
    let published: BTreeSet<&str> = platforms
        .iter()
        .map(|platform| platform.strip_suffix(MUSL_SUFFIX).unwrap_or(platform))
        .collect();
    let mut linked = BTreeSet::new();
    let content = source
        .split_inclusive('\n')
        .filter(|&line| {
            link_platform(line).is_none_or(|platform| {
                let keep = published.contains(platform);
                if keep {
                    linked.insert(platform);
                }
                keep
            })
        })
        .collect();
    ensure!(
        linked == published,
        "binding.go has link flags for {linked:?}, but [go_native] publishes {published:?}"
    );
    Ok(content)
}

/// Return the platform directory a `#cgo` link-flag line points at.
fn link_platform(line: &str) -> Option<&str> {
    line.strip_prefix("#cgo ")?
        .split_once(LINK_DIR_PREFIX)?
        .1
        .split_whitespace()
        .next()
}

#[cfg(test)]
mod tests {
    use super::{GeneratedFile, GoNativeConfig, HttpExtensionConfig, emit, use_release_archives};
    use crate::emit::go::make_env;
    use std::path::PathBuf;

    const LINUX: &str = "#cgo linux,amd64 LDFLAGS: -L${SRCDIR}/.lib/linux-x86_64 -lspikard_ffi\n";
    const WINDOWS_ARM: &str = "#cgo windows,arm64 LDFLAGS: -L${SRCDIR}/.lib/windows-aarch64 -lspikard_ffi\n";

    const SETUP: &str = r#"//	go run example.com/cmd/setup -link static      # link the explicit static archive
//	setup -platform linux-x86_64-musl # select a release platform
const (
	repoURL           = "https://example.com/repo"
	assetPrefix       = "spikard"
	ffiLibName        = "spikard_ffi"
)

func run() error {
	platform, err := platformDir(opts.platformOverride)
	if err != nil {
		return fmt.Errorf("determine platform: %w", err)
	}
	flag.StringVar(&opts.link, "link", "dynamic", "native link mode: dynamic or static")
	flag.StringVar(&opts.platformOverride, "platform", "",
		"release platform override (for example linux-x86_64-musl)")
}

func hostUsesMusl() bool {
	if fileExists("/etc/alpine-release") {
		return true
	}
	matches, _ := filepath.Glob("/lib/ld-musl-*.so.1")
	if len(matches) > 0 {
		return true
	}
	out, _ := exec.Command("ldd", "--version").CombinedOutput()
	return strings.Contains(strings.ToLower(string(out)), "musl")
}

// `<assetPrefix>-go-v<version>-<os>-<arch>.tar.gz` release assets
func downloadAndVerify() {
	assetName := fmt.Sprintf("%s-go-v%s-%s.tar.gz", assetPrefix, version, platform)
	if err := os.MkdirAll(cacheDir, 0o755); err != nil {
		return fmt.Errorf("mkdir %s: %w", cacheDir, err)
	}
	if runtime.GOOS == "linux" && link == "dynamic" {
		if err := installLinuxDynamic(bytes.NewReader(body), cacheDir); err != nil {
			return fmt.Errorf("install %s: %w", assetName, err)
		}
	} else if err := extractTarGz(bytes.NewReader(body), cacheDir); err != nil {
		return fmt.Errorf("extract %s: %w", assetName, err)
	}
	return nil
}

func linkerFlags(cacheDir, link string, includeDynamicLibrary bool) (string, error) {
	if runtime.GOOS == "windows" {
		return fmt.Sprintf("-L%q -l%s", cacheDir, ffiLibName), nil
	}
	return fmt.Sprintf("-L%q -Wl,-rpath,%q -l%s", cacheDir, cacheDir, ffiLibName), nil
}
"#;

    const REWRITTEN_SETUP: &str = r#"//	setup -platform linux-x86_64      # select a release platform
const (
	repoURL           = "https://example.com/repo"
	ffiLibName        = "spikard_ffi"
)

func run() error {
	platform, err := platformDir(opts.platformOverride)
	if err != nil {
		return fmt.Errorf("determine platform: %w", err)
	}
	if err := requirePublishedPlatform(platform); err != nil {
		return err
	}
	opts.link = "dynamic"
	flag.StringVar(&opts.platformOverride, "platform", "",
		"release platform override: "+strings.Join(publishedPlatforms, ", "))
}

// release archives named by assetNameTemplate
func downloadAndVerify() {
	assetName := releaseAssetName(version, platform)
	if err := installNativeLibrary(bytes.NewReader(body), cacheDir, link); err != nil {
		return fmt.Errorf("install %s: %w", assetName, err)
	}
	return nil
}

func linkerFlags(cacheDir, link string, includeDynamicLibrary bool) (string, error) {
	// Go refuses a backslash in a #cgo line.
	cacheDir = filepath.ToSlash(cacheDir)
	if runtime.GOOS == "windows" {
		return fmt.Sprintf(`"-L%s" -l%s`, cacheDir, ffiLibName), nil
	}
	return fmt.Sprintf(`"-L%s" "-Wl,-rpath,%s" -l%s`, cacheDir, cacheDir, ffiLibName), nil
}
"#;

    fn config(targets: &[&str]) -> HttpExtensionConfig {
        HttpExtensionConfig {
            go_native: Some(GoNativeConfig {
                asset_name: "spikard-go-ffi-{version}-{platform}.tar.gz".to_owned(),
                targets: targets.iter().map(|&target| target.to_owned()).collect(),
            }),
            ..HttpExtensionConfig::default()
        }
    }

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    fn alef_files(binding: &str) -> [GeneratedFile; 2] {
        [
            file("packages/go/binding.go", binding),
            file("packages/go/cmd/setup/main.go", SETUP),
        ]
    }

    #[test]
    fn emits_the_configured_name_and_platforms() {
        let files = emit(
            &make_env(),
            &config(&["x86_64-unknown-linux-gnu", "aarch64-apple-darwin"]),
        )
        .expect("valid config");
        let [assets, test] = files.as_slice() else {
            panic!("expected two files, got {}", files.len());
        };

        assert_eq!(assets.path, PathBuf::from("packages/go/cmd/setup/native_assets.go"));
        assert!(
            assets
                .content
                .contains("const assetNameTemplate = \"spikard-go-ffi-{version}-{platform}.tar.gz\"\n")
        );
        assert!(
            assets
                .content
                .contains("var publishedPlatforms = []string{\n\t\"linux-x86_64\",\n\t\"macos-arm64\",\n}\n")
        );
        assert_eq!(test.path, PathBuf::from("packages/go/cmd/setup/native_assets_test.go"));
        assert!(
            test.content
                .contains("const want = \"spikard-go-ffi-1.2.3-linux-x86_64.tar.gz\"\n")
        );
    }

    #[test]
    fn rejects_a_missing_or_invalid_config() {
        let env = make_env();
        let mut nameless = config(&["x86_64-unknown-linux-gnu"]);
        if let Some(native) = nameless.go_native.as_mut() {
            native.asset_name = "spikard-{version}.tar.gz".to_owned();
        }

        for (cfg, message) in [
            (HttpExtensionConfig::default(), "no [go_native] table"),
            (config(&[]), "targets is empty"),
            (
                config(&["x86_64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"]),
                "twice",
            ),
            (nameless, "must contain {platform}"),
        ] {
            let error = emit(&env, &cfg).expect_err(message).to_string();
            assert!(error.contains(message), "{error:?} does not contain {message:?}");
        }
    }

    #[test]
    fn rewrites_setup_and_drops_unpublished_link_flags() {
        let mut files = alef_files(&format!("{LINUX}{WINDOWS_ARM}#include \"spikard.h\"\n"));

        use_release_archives(&mut files, &config(&["x86_64-unknown-linux-gnu"])).expect("known alef output");

        assert_eq!(files[0].content, format!("{LINUX}#include \"spikard.h\"\n"));
        assert_eq!(files[1].content, REWRITTEN_SETUP);
    }

    #[test]
    fn links_a_musl_platform_through_its_glibc_flags() {
        let mut files = alef_files(LINUX);

        use_release_archives(&mut files, &config(&["x86_64-unknown-linux-musl"])).expect("known alef output");

        assert_eq!(files[0].content, LINUX);
    }

    #[test]
    fn rejects_a_published_platform_without_link_flags() {
        let error = use_release_archives(&mut alef_files(LINUX), &config(&["aarch64-apple-darwin"]))
            .expect_err("macOS has no link flags")
            .to_string();

        assert!(error.contains("macos-arm64"), "{error}");
    }

    #[test]
    fn rejects_changed_alef_output() {
        let mut files = [
            file("packages/go/binding.go", LINUX),
            file(
                "packages/go/cmd/setup/main.go",
                &SETUP.replace("-go-v%s-", "-golang-%s-"),
            ),
        ];

        let error = use_release_archives(&mut files, &config(&["x86_64-unknown-linux-gnu"]))
            .expect_err("the archive name is not recognized")
            .to_string();

        assert!(error.contains("alef changed its template"), "{error}");
    }

    #[test]
    fn reads_the_repository_config() {
        let doc = toml::from_str(include_str!("../../../../spikard-http.toml")).expect("spikard-http.toml parses");
        let cfg = HttpExtensionConfig::from_toml(&doc).expect("spikard-http.toml matches the config types");

        let files = emit(&make_env(), &cfg).expect("[go_native] is valid");

        assert_eq!(files.len(), 2);
    }
}
