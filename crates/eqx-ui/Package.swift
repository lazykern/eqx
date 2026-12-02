// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "eqx-ui",
    platforms: [
        .macOS(.v14),
    ],
    products: [
        .executable(name: "eqx-ui", targets: ["eqx-ui"]),
    ],
    targets: [
        .executableTarget(
            name: "eqx-ui",
            path: ".",
            exclude: ["Resources"],
            swiftSettings: [
                .unsafeFlags(["-parse-as-library"]),
            ],
            linkerSettings: [
                .linkedFramework("SwiftUI"),
                .linkedFramework("AppKit"),
                .linkedFramework("Foundation"),
                .linkedFramework("Carbon"),
            ]
        ),
    ]
)
