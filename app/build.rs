use std::{collections::HashMap, path::Path};

fn main() {
    // The pieces of `design`, as `@design`.
    let design = Path::new(env!("CARGO_MANIFEST_DIR")).join("../design/ui/design.slint");
    let config = slint_build::CompilerConfiguration::new()
        .with_library_paths(HashMap::from([("design".to_owned(), design)]))
        // The fonts go inside the program.
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("ui/window.slint", config).expect("ui/window.slint");
}
