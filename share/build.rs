//! AMD's encoder is reached through a few functions of C++, because its interface only exists there.
fn main() {
    println!("cargo:rerun-if-changed=src/encode/amf.cpp");
    println!("cargo:rerun-if-changed=amf");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .include("amf")
        .file("src/encode/amf.cpp")
        .compile("xove_amf");
    println!("cargo:rustc-link-lib=oleaut32");
}
