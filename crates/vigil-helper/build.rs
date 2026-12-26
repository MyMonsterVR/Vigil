fn main() -> std::io::Result<()> {
    winresource::WindowsResource::new()
        .set("ProductName", "Vigil")
        .set("FileDescription", "Vigil admin helper")
        .set("LegalCopyright", "Copyright (C) 2026 MyMonsterVR")
        .set_icon("../../apps/vigil-app/src-tauri/icons/icon.ico")
        .compile()
}
