fn main() {
    println!("cargo:rustc-link-arg=-Wl,-z,pack-relative-relocs");
    println!("cargo:rerun-if-changed=src/preview.c");
    let obj = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("preview.o");
    assert!(std::process::Command::new("cc")
        .args(["-O2", "-Wall", "-fPIC", "-c", "src/preview.c", "-o"])
        .arg(&obj)
        .status()
        .unwrap()
        .success());
    println!("cargo:rustc-link-arg={}", obj.display());
    println!("cargo:rustc-link-arg=-ljpeg");
    println!("cargo:rustc-link-arg=-lpng16");
    println!("cargo:rustc-link-arg=-l:liblz4.so.1");
    println!("cargo:rerun-if-changed=src/coefficients.h");
}
