/** The package that holds the binary of each platform, by `process.platform` and `process.arch`. */
const PACKAGES = {
  "darwin-arm64": "@spikard/cli-darwin-arm64",
  "linux-arm64": "@spikard/cli-linux-arm64-gnu",
  "linux-x64": "@spikard/cli-linux-x64-gnu",
  "win32-x64": "@spikard/cli-win32-x64-msvc",
};

/**
 * Find the binary of this platform.
 *
 * @param {string} platform `process.platform`
 * @param {string} arch `process.arch`
 * @param {(specifier: string) => string} resolve Resolver of the main package
 * @returns {string} Path of the binary
 */
export function binaryPath(platform, arch, resolve) {
  const name = PACKAGES[`${platform}-${arch}`];
  if (name === undefined) {
    throw new Error(
      `There is no prebuilt spikard for ${platform}-${arch}. Build it from source: cargo install spikard-cli`,
    );
  }
  const file = platform === "win32" ? "spikard.exe" : "spikard";
  try {
    return resolve(`${name}/bin/${file}`);
  } catch (error) {
    throw new Error(
      `The package ${name} is not installed. npm skips it with --omit=optional and on Linux without glibc, ` +
        "for example on Alpine. Install @spikard/cli again without that option, " +
        "or build from source: cargo install spikard-cli",
      { cause: error },
    );
  }
}
