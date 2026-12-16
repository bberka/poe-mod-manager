use std::path::PathBuf;

fn main() {
    let srcs = [
        "bitknit.cpp",
        "compr_entropy.cpp",
        "compr_kraken.cpp",
        "compr_leviathan.cpp",
        "compr_match_finder.cpp",
        "compr_mermaid.cpp",
        "compr_multiarray.cpp",
        "compr_tans.cpp",
        "compress.cpp",
        "kraken.cpp",
        "lzna.cpp",
        "stdafx.cpp",
    ];
    let mut b = cc::Build::new();
    for s in &srcs {
        b.file(format!("third_party/ooz/{s}"));
    }
    b.file("src/ooz_shim.cpp");
    b.cpp(true)
        .std("c++17")
        .include("third_party/ooz")
        .define("OOZ_BUILD_DLL", None);
    b.flag_if_supported("/W0");
    b.flag_if_supported("/EHsc");
    b.compile("ooz");
    for s in &srcs {
        println!("cargo:rerun-if-changed=third_party/ooz/{s}");
    }
    println!("cargo:rerun-if-changed=src/ooz_shim.cpp");
    let _ = PathBuf::new();
}
