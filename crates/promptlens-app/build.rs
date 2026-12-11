fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        let ico = std::path::Path::new("../../assets/promptlens.ico");
        if ico.exists() {
            res.set_icon(ico.to_str().unwrap());
            println!("cargo:rerun-if-changed=../../assets/promptlens.ico");
        }
        res.set("ProductName", "PromptLens");
        res.set(
            "FileDescription",
            "PromptLens — Melhora prompts com contexto real do projeto",
        );
        res.set("CompanyName", "PromptLens");
        if let Err(err) = res.compile() {
            println!("cargo:warning=winresource falhou: {err}");
        }
    }
}
