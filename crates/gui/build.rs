fn main() {
    let config = slint_build::CompilerConfiguration::new()
        .embed_resources(slint_build::EmbedResourcesKind::EmbedFiles);
    slint_build::compile_with_config("app.slint", config).unwrap();
    winresource::WindowsResource::new()
        .set_icon("../../assets/nova.ico")
        .compile()
        .unwrap();
}
