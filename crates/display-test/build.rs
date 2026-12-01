fn main() {
    #[cfg(target_os = "linux")]
    {
        println!("cargo:rerun-if-changed=src/linux/decoder.c");
        let include_paths = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe("rockchip_mpp")
            .expect("Rockchip MPP not found")
            .include_paths;
        cc::Build::new().file("src/linux/decoder.c").includes(&include_paths).warnings(true).compile("display_test_decoder");
        // This must precede MPP on the link line, or --as-needed drops MPP.
        pkg_config::probe_library("rockchip_mpp").expect("Rockchip MPP not found");
    }
}
