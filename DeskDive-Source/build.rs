fn main() {
    deskpilot_build_version();
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        let file = "src/desktop/macos/screenshot.m";
        println!("cargo:rerun-if-changed={file}");
        // cc otherwise targets the SDK version and Clang can fold away
        // @available(macOS 14, *), bypassing Quartz on older systems.
        const TARGET: &str = "MACOSX_DEPLOYMENT_TARGET";
        println!("cargo:rerun-if-env-changed={TARGET}");
        let mut build = cc::Build::new();
        if std::env::var_os(TARGET).is_none() {
            build.env(TARGET, "11.0");
        }
        build.flag("-fobjc-arc").flag("-fblocks");
        // Cargo runs the same build script for tests and normal builds. Only
        // the Rust unit tests link this second copy of the bridge.
        let fixture = "tests/fixtures/screencapturekit.m";
        println!("cargo:rerun-if-changed={fixture}");
        build
            .clone()
            .file(fixture)
            .cargo_metadata(false)
            .compile("deskdive_capture_fixture");
        let recorder = "src/recording/macos_recorder.m";
        println!("cargo:rerun-if-changed={recorder}");
        build.clone().file(recorder).compile("deskdive_recorder");
        let input = "src/overlay/macos/input.m";
        println!("cargo:rerun-if-changed={input}");
        build.clone().file(input).compile("deskdive_input");
        build.file(file).compile("deskdive_capture");
        for framework in [
            "AVFoundation",
            "VideoToolbox",
            "CoreMedia",
            "CoreVideo",
            "AudioToolbox",
            "CoreGraphics",
        ] {
            println!("cargo:rustc-link-lib=framework={framework}");
        }
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-arg=-fapple-link-rtlib");
        println!("cargo:rustc-link-arg=-Wl,-weak_framework,ScreenCaptureKit");
    }
}

/// Linux builds report the Linux build number from linux/VERSION (or from
/// DESKPILOT_BUILD_VERSION when linux/build.sh sets it). Other builds, such as
/// the Windows engine, keep their own version strings.
fn deskpilot_build_version() {
    println!("cargo:rerun-if-env-changed=DESKPILOT_BUILD_VERSION");
    println!("cargo:rerun-if-changed=linux/VERSION");
    let explicit = std::env::var("DESKPILOT_BUILD_VERSION")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty());
    let linux = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("linux");
    let version = explicit.or_else(|| {
        linux
            .then(|| std::fs::read_to_string("linux/VERSION").ok())
            .flatten()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    });
    if let Some(version) = version {
        assert!(
            version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'),
            "build version may only contain letters, digits, dots and dashes"
        );
        println!("cargo:rustc-env=DESKPILOT_VERSION={version}");
    }
}
