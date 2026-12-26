fn main() {
    let config = slint_build::CompilerConfiguration::new()
        // The fonts go inside the program.
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles)
        // The tests find a piece by its name.
        .with_debug_info(true);
    slint_build::compile_with_config("ui/page.slint", config).expect("ui/page.slint");
}
