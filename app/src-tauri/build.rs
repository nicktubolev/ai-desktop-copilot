fn main() {
    swift_rs::SwiftLinker::new("15.0").with_package("CopilotNative", "./swift/").link();
    // The Swift runtime ships with macOS; test binaries need the search path that app bundles get by default.
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    tauri_build::build()
}
