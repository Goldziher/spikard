// The native methods of App are declared in AppNativeMethods.cs, which crates/spikard-alef-ext generates.
//
// alef has its own template for this path. This hand-written file, listed in [workspace.ownership]
// in alef.toml, keeps alef from writing that wrapper: it would declare App a second time. ~keep
