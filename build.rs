fn main() {
    println!("cargo:rerun-if-changed=assets/app_icon.ico");
    println!("cargo:rerun-if-changed=native/icon.rc");
    if std::env::var_os("DBD_WINDRES").is_some() {
        let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.o");
        let status = std::process::Command::new(std::env::var_os("DBD_WINDRES").unwrap())
            .args(["-O", "coff", "-i", "native/icon.rc", "-o"])
            .arg(&out)
            .status()
            .expect("Run windres");
        assert!(status.success(), "Failed to embed application icon");
        println!("cargo:rustc-link-arg-bins={}", out.display());
    }
    println!("cargo:rerun-if-env-changed=DBD_WINDRES");
    println!(
        "cargo:rustc-link-search=native={}/local",
        env!("CARGO_MANIFEST_DIR")
    );
}
