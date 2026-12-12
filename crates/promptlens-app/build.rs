fn main() {
    #[cfg(windows)]
    {
        let ico = std::path::Path::new("../../assets/promptlens.ico");
        println!("cargo:rerun-if-changed={}", ico.display());
        if !ico.exists() {
            panic!("Windows icon not found at {}", ico.display());
        }
        let mut res = winresource::WindowsResource::new();
        res.set_icon(
            ico.to_str()
                .expect("Windows icon path is not valid UTF-8"),
        );
        res.set("ProductName", "PromptLens");
        res.set(
            "FileDescription",
            "PromptLens — Melhora prompts com contexto real do projeto",
        );
        res.set("CompanyName", "PromptLens");
        if let Err(err) = res.compile() {
            panic!("winresource failed to compile Windows resources: {err}");
        }
    }
}
