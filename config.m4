dnl Configuration for Rust-based PHP extension via ext-php-rs.
dnl Allows phpize to recognize this extension during source compilation (PIE fallback).

PHP_ARG_ENABLE([spikard_php],
  [whether to enable the spikard_php extension],
  [AS_HELP_STRING([--enable-spikard_php],
    [Enable spikard_php extension support])],
  [yes])

if test "$PHP_SPIKARD_PHP" != "no"; then
  dnl PHP_NEW_EXTENSION is left out on purpose: without C sources its link rule makes an empty
  dnl spikard_php.so and copies it over the cargo library in modules/.
  PHP_ADD_BUILD_DIR([.])

  dnl Invoke cargo build to compile the Rust FFI library and copy it to modules/.
  AC_CONFIG_COMMANDS([cargo-build], [
    if test -f "crates/spikard-php/Cargo.toml"; then
      (cd crates/spikard-php && cargo build --release --features extension-module) || exit 1

      dnl Detect output filename based on platform
      if test -f "crates/spikard-php/target/release/libspikard_php.dylib"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.dylib"
      elif test -f "crates/spikard-php/target/release/libspikard_php.so"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.so"
      else
        echo "ERROR: cargo build succeeded but .so/.dylib not found in crates/spikard-php/target/release" >&2
        exit 1
      fi

      mkdir -p modules
      cp "$cargo_lib" "modules/spikard_php.so" || exit 1
    else
      echo "ERROR: crates/spikard-php/Cargo.toml not found" >&2
      exit 1
    fi
  ], [])
fi
