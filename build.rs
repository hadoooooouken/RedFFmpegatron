fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=rff.ico");
    println!("cargo:rerun-if-changed=assets/RedFFmpegatron.manifest");

    #[cfg(windows)]
    {
        // FileVersion / ProductVersion come from `package.version`.
        let mut res = winresource::WindowsResource::new();
        res.set_icon("rff.ico")
            .set_manifest_file("assets/RedFFmpegatron.manifest")
            .set("ProductName", "RedFFmpegatron")
            .set("FileDescription", "RedFFmpegatron")
            .set("LegalCopyright", "Copyright (C) 2026 hadouken")
            .set("OriginalFilename", "RedFFmpegatron.exe")
            .set("InternalName", "RedFFmpegatron");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to compile Windows resource: {e}");
        }
    }
}
