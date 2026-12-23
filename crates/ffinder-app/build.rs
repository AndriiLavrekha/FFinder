fn main() -> std::io::Result<()> {
    println!("cargo:rerun-if-changed=../../assets/ffinder.ico");
    println!("cargo:rerun-if-env-changed=FFINDER_VERSION");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let version = std::env::var("FFINDER_VERSION").unwrap_or_else(|_| "0.0.0-dev".into());
        winresource::WindowsResource::new()
            .set_icon("../../assets/ffinder.ico")
            .set("ProductName", "FFinder")
            .set("ProductVersion", &version)
            .set("FileDescription", "FFinder file search")
            .compile()?;
    }
    Ok(())
}
