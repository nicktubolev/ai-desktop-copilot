fn main() {
    swift_rs::SwiftLinker::new("15.0")
        .with_package("CapturePoC", "../swift-lib/")
        .link();
    tauri_build::build()
}
