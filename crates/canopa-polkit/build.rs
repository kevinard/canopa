fn main() {
    println!("cargo:rerun-if-changed=native/agent.c");
    // Only for the include paths. The link flags are printed after the bridge:
    // with --as-needed the linker drops libraries named before the static
    // archive that calls them.
    let library = pkg_config::Config::new()
        .atleast_version("0.105")
        .cargo_metadata(false)
        .probe("polkit-agent-1")
        .expect("install polkit-agent-1 development headers");
    let mut build = cc::Build::new();
    build
        .file("native/agent.c")
        .warnings(true)
        .flag("-Wall")
        .flag("-Wextra")
        .flag("-Werror");
    for path in library.include_paths {
        build.include(path);
    }
    build.compile("canopa_polkit_bridge");
    pkg_config::Config::new()
        .atleast_version("0.105")
        .probe("polkit-agent-1")
        .expect("install polkit-agent-1 development headers");
}
