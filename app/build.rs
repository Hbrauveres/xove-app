use std::{collections::HashMap, path::Path};

fn main() {
    // The pieces of `design`, as `@design`.
    let design = Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/ui/design.slint");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("design".to_owned(), design)]))
        // The fonts go inside the program.
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        // The tests find a piece by its name. The version people get has none of it.
        .with_debug_info(
            // Asked for by its name, also where it's measured as people get it.
            ["CARGO_CFG_DEBUG_ASSERTIONS", "SLINT_EMIT_DEBUG_INFO"]
                .iter()
                .any(|one| std::env::var_os(one).is_some()),
        );
    slint_build::compile_with_config("ui/window.slint", config).expect("ui/window.slint");
    // What Windows and the browsers call the program, as in "Open Xovê?". Without it they say "xove.exe".
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let mut about = winresource::WindowsResource::new();
        about.set("FileDescription", "Xovê").set("ProductName", "Xovê");
        about.compile().expect("the name inside the program");
        // Windows without its media parts still opens Xovê: they're looked for when the first video plays.
        println!("cargo::rustc-link-arg=/DELAYLOAD:mfplat.dll");
        println!("cargo::rustc-link-lib=dylib=delayimp");
    }
}
