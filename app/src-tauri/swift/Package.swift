// swift-tools-version:5.9
import PackageDescription

let package = Package(
    name: "CopilotNative",
    platforms: [.macOS("15.0")],
    products: [.library(name: "CopilotNative", type: .static, targets: ["CopilotNative"])],
    dependencies: [.package(url: "https://github.com/Brendonovich/swift-rs", from: "1.0.7")],
    targets: [.target(name: "CopilotNative", dependencies: [.product(name: "SwiftRs", package: "swift-rs")])]
)
