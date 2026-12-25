// swift-tools-version: 6.2
import PackageDescription

let package = Package(
    name: "overlingo-engine-apple",
    platforms: [.macOS(.v26)],
    targets: [
        .target(name: "EngineCore"),
        .executableTarget(name: "overlingo-engine-apple", dependencies: ["EngineCore"]),
        .testTarget(name: "EngineCoreTests", dependencies: ["EngineCore"]),
    ],
    swiftLanguageModes: [.v5]
)
