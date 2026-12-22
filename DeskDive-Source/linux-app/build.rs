fn main() {
    println!("cargo:rerun-if-env-changed=DESKPILOT_BUILD_VERSION");
    println!("cargo:rerun-if-changed=../linux/VERSION");
    let version = std::env::var("DESKPILOT_BUILD_VERSION")
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            std::fs::read_to_string("../linux/VERSION")
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
        })
        .unwrap_or_else(|| "0.8.0.3".to_owned());
    assert!(
        version
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-'),
        "build version may only contain letters, digits, dots and dashes"
    );
    println!("cargo:rustc-env=DESKPILOT_VERSION={version}");
}
