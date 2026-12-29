//! Gives probook.exe its icon.
fn main() -> std::io::Result<()> {
    #[cfg(windows)]
    {
        println!("cargo::rerun-if-changed=../../packaging/icon.ico");
        winresource::WindowsResource::new()
            .set_icon("../../packaging/icon.ico")
            .compile()?;
    }
    Ok(())
}
