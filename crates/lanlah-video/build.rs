//! Compiles the few functions through which LANlah talks to encoders of cards.

use std::env;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=native");
    println!("cargo::rerun-if-changed=../../vendor/nvenc");
    println!("cargo::rerun-if-changed=../../vendor/amf");
    // Elsewhere, Vulkan and the system do that.
    if env::var_os("CARGO_CFG_WINDOWS").is_some() {
        cc::Build::new()
            .files(["native/chip.c", "native/nvidia.c", "native/amd.c"])
            .includes(["../../vendor/nvenc/include", "../../vendor/amf/include"])
            .warnings(true)
            .compile("lanlah_chip");
    }
}
