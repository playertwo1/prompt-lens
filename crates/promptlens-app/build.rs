fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=../../assets/promptlens.ico");

        let manifest_dir = std::path::PathBuf::from(
            std::env::var_os("CARGO_MANIFEST_DIR")
                .expect("CARGO_MANIFEST_DIR must be set by Cargo"),
        );
        let ico = manifest_dir.join("../../assets/promptlens.ico");
        assert!(
            ico.is_file(),
            "Required Windows icon asset not found at {}",
            ico.display()
        );

        let mut res = winresource::WindowsResource::new();
        res.set_icon(ico.to_str().expect("Windows icon path must be valid UTF-8"));
        res.set("ProductName", "PromptLens");
        res.set(
            "FileDescription",
            "PromptLens — Melhora prompts com contexto real do projeto",
        );
        res.set("CompanyName", "PromptLens");
        res.compile()
            .expect("winresource failed to compile Windows icon and metadata");
    }
}
