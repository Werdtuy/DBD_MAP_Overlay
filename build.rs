fn main() {
    println!(
        "cargo:rustc-link-search=native={}/local",
        env!("CARGO_MANIFEST_DIR")
    );
}
