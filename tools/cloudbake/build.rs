fn main() {
    // The BC7 encoder is C++ and does not say so.
    #[cfg(target_os = "linux")]
    println!("cargo:rustc-link-lib=stdc++");
}
