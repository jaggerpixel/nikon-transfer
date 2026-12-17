// swift-tools-version: 6.0
import Foundation
import PackageDescription

let packageDir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
let ffiLibExists = FileManager.default.fileExists(
    atPath: packageDir.appendingPathComponent("Generated/libnikon_ffi.a").path
)
let ffiSwiftExists = FileManager.default.fileExists(
    atPath: packageDir.appendingPathComponent("Generated/nikon_ffi.swift").path
)
let hasNativeFfi = ffiLibExists && ffiSwiftExists

var targets: [Target] = []

if hasNativeFfi {
    targets.append(
        .target(
            name: "CNikonFfi",
            path: "Generated/CNikonFfi",
            publicHeadersPath: "include"
        )
    )
    targets.append(
        .executableTarget(
            name: "NikonTransferApp",
            dependencies: ["CNikonFfi"],
            path: "Sources",
            sources: ["NikonTransferApp", "../Generated/nikon_ffi.swift"],
            linkerSettings: [
                .unsafeFlags(["-LGenerated", "-lnikon_ffi"]),
                .linkedFramework("Network"),
                .linkedFramework("AppKit"),
                .linkedFramework("CoreImage"),
                .linkedFramework("ImageIO"),
                .linkedFramework("UniformTypeIdentifiers"),
            ]
        )
    )
} else {
    targets.append(
        .executableTarget(
            name: "NikonTransferApp",
            path: "Sources/NikonTransferApp",
            swiftSettings: [
                .define("NIKON_FFI_STUB")
            ]
        )
    )
}

let package = Package(
    name: "NikonTransferMac",
    platforms: [
        .macOS(.v14)
    ],
    products: [
        .executable(name: "NikonTransferApp", targets: ["NikonTransferApp"])
    ],
    targets: targets,
    swiftLanguageModes: [.v5]
)
