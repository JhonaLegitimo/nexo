// swift-tools-version: 6.0
// La app de macOS de Nexo. Se compila con `scripts/build.sh`, que antes
// genera el núcleo Rust (`.rust-lib/libnexo_core.a`) y sus enlaces Swift.
import PackageDescription

let rustLib = Context.packageDirectory + "/.rust-lib"

let package = Package(
    name: "Nexo",
    platforms: [.macOS(.v14)],
    targets: [
        .systemLibrary(name: "nexo_coreFFI", path: "Sources/nexo_coreFFI"),
        .executableTarget(
            name: "Nexo",
            dependencies: ["nexo_coreFFI"],
            path: "Sources/Nexo",
            linkerSettings: [
                .unsafeFlags(["-L", rustLib]),
                .linkedLibrary("nexo_core"),
                .linkedFramework("Security"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("SystemConfiguration"),
            ]
        ),
        .testTarget(name: "NexoTests", dependencies: ["Nexo"]),
    ],
    swiftLanguageModes: [.v5]
)
