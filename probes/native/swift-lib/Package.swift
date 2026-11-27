// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "CapturePoC",
    platforms: [.macOS("15.0")],
    products: [.library(name: "CapturePoC", type: .static, targets: ["CapturePoC"])],
    dependencies: [.package(url: "https://github.com/Brendonovich/swift-rs", from: "1.0.7")],
    targets: [.target(name: "CapturePoC", dependencies: [.product(name: "SwiftRs", package: "swift-rs")])]
)
