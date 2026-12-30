// The exported functions of App are in service_configured.rs, which crates/spikard-alef-ext generates.
// lib.rs compiles that file as the `service_configured` module.
//
// alef has its own template for this path. This hand-written file, listed in [workspace.ownership]
// in alef.toml, keeps alef from writing those exports, which nothing compiles. ~keep
