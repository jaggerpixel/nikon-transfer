import Foundation

/// 抽象桥接层：连接 SwiftUI ViewModel 与 Rust `nikon_ffi` (UniFFI) 核心引擎
protocol NikonClientBridge: Sendable {
    func probeApGateways() async -> [DiscoveredCamera]
    func parseNp3Preset(bytes: Data) throws -> ParsedNp3Model
    func buildBuiltinPcDataset(
        name: String,
        baseId: UInt16,
        sharpening: Int8,
        clarity: Int8,
        contrast: Int8,
        brightness: Int8,
        saturation: Int8,
        hue: Int8
    ) -> Data
    func connect(
        host: String,
        port: UInt16,
        initiatorGuidHex: String,
        hostName: String
    ) async throws -> any NikonSessionHandle
}

protocol NikonSessionHandle: Sendable {
    var cameraName: String { get }
    var cameraGuidHex: String { get }
    var initiatorGuidHex: String { get }

    func runPairing() async throws -> CameraPairingResult
    func listStorages() async throws -> [StorageSlot]
    func listMedia(storageId: UInt32) async throws -> [CameraMediaItem]
    func getObjectInfo(storageId: UInt32, handle: UInt32) async throws -> CameraMediaItem
    func getThumbnail(handle: UInt32) async throws -> Data
    func getHdThumbnail(handle: UInt32, kind: CameraMediaKind, totalSizeBytes: UInt64) async throws -> Data
    func getLargePreview(handle: UInt32, kind: CameraMediaKind, totalSizeBytes: UInt64) async throws -> Data
    func listPictureControlSlots() async throws -> [PictureControlSlotModel]
    func writePictureControlSlot(slotIndex: UInt8, dataset: Data) async throws -> PictureControlSlotModel
    func deletePictureControlSlot(slotIndex: UInt8) async throws
    func downloadFile(
        handle: UInt32,
        filenameHint: String,
        destPath: String,
        knownSizeBytes: UInt64,
        onProgress: @escaping @Sendable (UInt64, UInt64) -> Void
    ) async throws -> UInt64
    func cancelTransfer()
    func close()
}

enum BridgeError: LocalizedError {
    case ffiNotLinked

    var errorDescription: String? {
        switch self {
        case .ffiNotLinked:
            return "尚未链接 Rust 核心库 libnikon_ffi。请先在项目根目录运行 ./scripts/build_apple.sh。"
        }
    }
}

#if !NIKON_FFI_STUB
private func ffiProbeApGateways(_ timeoutMs: UInt32) -> [FfiCameraEndpoint] {
    probeApGateways(timeoutMs: timeoutMs)
}

private func ffiParseNp3Preset(_ bytes: Data) throws -> FfiParsedNp3 {
    try parseNp3Preset(bytes: bytes)
}

private func ffiMakeBuiltinPcDataset(
    _ name: String,
    _ baseId: UInt16,
    _ sharpening: Int8,
    _ clarity: Int8,
    _ contrast: Int8,
    _ brightness: Int8,
    _ saturation: Int8,
    _ hue: Int8
) -> Data {
    makeBuiltinPcDataset(
        name: name,
        baseId: baseId,
        sharpening: sharpening,
        clarity: clarity,
        contrast: contrast,
        brightness: brightness,
        saturation: saturation,
        hue: hue
    )
}

/// 链接 `nikon_ffi` 后启用的真实 UniFFI 桥接实现
final class UniFfiNikonBridge: NikonClientBridge {
    func parseNp3Preset(bytes: Data) throws -> ParsedNp3Model {
        let p = try ffiParseNp3Preset(bytes)
        return ParsedNp3Model(
            name: p.name,
            version: p.version,
            baseId: p.baseId,
            isFlexibleColor: p.isFlexibleColor,
            dataset: p.dataset,
            contrast: p.contrast,
            brightness: p.brightness,
            saturation: p.saturation,
            hue: p.hue,
            sharpening: p.sharpening,
            clarity: p.clarity,
            lut17Rgb: p.lut17Rgb,
            warnings: p.warnings
        )
    }

    func buildBuiltinPcDataset(
        name: String,
        baseId: UInt16,
        sharpening: Int8,
        clarity: Int8,
        contrast: Int8,
        brightness: Int8,
        saturation: Int8,
        hue: Int8
    ) -> Data {
        ffiMakeBuiltinPcDataset(name, baseId, sharpening, clarity, contrast, brightness, saturation, hue)
    }

    func probeApGateways() async -> [DiscoveredCamera] {
        await Task.detached {
            ffiProbeApGateways(800).map { ep in
                let mode: CameraMode = switch ep.mode {
                case .pairing: .pairing
                case .controlOrTransfer: .transfer
                case .unknown: .unknown
                }
                return DiscoveredCamera(
                    name: ep.name,
                    host: ep.host,
                    port: ep.port,
                    guid: ep.guid,
                    mode: mode,
                    isApFallback: ep.isApFallback
                )
            }
        }.value
    }

    func connect(
        host: String,
        port: UInt16,
        initiatorGuidHex: String,
        hostName: String
    ) async throws -> any NikonSessionHandle {
        let client = try await Task.detached {
            try NikonTransferClient.connect(
                host: host,
                port: port,
                initiatorGuidHex: initiatorGuidHex,
                hostName: hostName,
                timeoutMs: 10_000
            )
        }.value
        return UniFfiSessionHandle(client: client)
    }
}

private final class UniFfiSessionHandle: NikonSessionHandle, @unchecked Sendable {
    private let client: NikonTransferClient

    init(client: NikonTransferClient) {
        self.client = client
    }

    var cameraName: String { client.cameraName() }
    var cameraGuidHex: String { client.cameraGuidHex() }
    var initiatorGuidHex: String { client.initiatorGuidHex() }

    func runPairing() async throws -> CameraPairingResult {
        let res = try await Task.detached { try self.client.runPairing() }.value
        return CameraPairingResult(
            pinHint: res.pinHint,
            initiatorGuidHex: res.initiatorGuidHex,
            cameraGuidHex: res.cameraGuidHex
        )
    }

    func listStorages() async throws -> [StorageSlot] {
        let list = try await Task.detached { try self.client.listStorages() }.value
        return list.map {
            StorageSlot(
                storageId: $0.storageId,
                description: $0.description,
                maxCapacityBytes: $0.maxCapacityBytes,
                freeSpaceBytes: $0.freeSpaceBytes
            )
        }
    }

    func listMedia(storageId: UInt32) async throws -> [CameraMediaItem] {
        let items = try await Task.detached { try self.client.listMedia(storageId: storageId) }.value
        return items.map(Self.mapMedia)
    }

    func getObjectInfo(storageId: UInt32, handle: UInt32) async throws -> CameraMediaItem {
        let item = try await Task.detached {
            try self.client.getObjectInfo(storageId: storageId, handle: handle)
        }.value
        return Self.mapMedia(item)
    }

    func getThumbnail(handle: UInt32) async throws -> Data {
        try await Task.detached { try self.client.getThumbnail(handle: handle) }.value
    }

    func getHdThumbnail(handle: UInt32, kind: CameraMediaKind, totalSizeBytes: UInt64) async throws -> Data {
        let ffiKind = Self.toFfiKind(kind)
        return try await Task.detached {
            try self.client.getHdThumbnail(handle: handle, kind: ffiKind, totalSizeBytes: totalSizeBytes)
        }.value
    }

    func getLargePreview(handle: UInt32, kind: CameraMediaKind, totalSizeBytes: UInt64) async throws -> Data {
        let ffiKind = Self.toFfiKind(kind)
        return try await Task.detached {
            try self.client.getLargePreview(handle: handle, kind: ffiKind, totalSizeBytes: totalSizeBytes)
        }.value
    }

    func listPictureControlSlots() async throws -> [PictureControlSlotModel] {
        let list = try await Task.detached { try self.client.listPictureControlSlots() }.value
        return list.map {
            PictureControlSlotModel(
                slotIndex: $0.slotIndex,
                slotId: $0.slotId,
                isEmpty: $0.isEmpty,
                name: $0.name,
                baseId: $0.baseId,
                hasCustomCurve: $0.hasCustomCurve
            )
        }
    }

    func writePictureControlSlot(slotIndex: UInt8, dataset: Data) async throws -> PictureControlSlotModel {
        let s = try await Task.detached {
            try self.client.writePictureControlSlot(slotIndex: slotIndex, dataset: dataset)
        }.value
        return PictureControlSlotModel(
            slotIndex: s.slotIndex,
            slotId: s.slotId,
            isEmpty: s.isEmpty,
            name: s.name,
            baseId: s.baseId,
            hasCustomCurve: s.hasCustomCurve
        )
    }

    func deletePictureControlSlot(slotIndex: UInt8) async throws {
        try await Task.detached {
            try self.client.deletePictureControlSlot(slotIndex: slotIndex)
        }.value
    }

    func downloadFile(
        handle: UInt32,
        filenameHint: String,
        destPath: String,
        knownSizeBytes: UInt64,
        onProgress: @escaping @Sendable (UInt64, UInt64) -> Void
    ) async throws -> UInt64 {
        final class Listener: FfiTransferListener, @unchecked Sendable {
            let cb: @Sendable (UInt64, UInt64) -> Void
            init(_ cb: @escaping @Sendable (UInt64, UInt64) -> Void) { self.cb = cb }
            func onProgress(handle: UInt32, bytesDone: UInt64, totalBytes: UInt64) {
                cb(bytesDone, totalBytes)
            }
        }
        return try await Task.detached {
            try self.client.downloadFile(
                handle: handle,
                filenameHint: filenameHint,
                destPath: destPath,
                knownSizeBytes: knownSizeBytes,
                listener: Listener(onProgress)
            )
        }.value
    }

    func cancelTransfer() { client.cancelTransfer() }
    func close() { client.disconnect() }

    private static func toFfiKind(_ kind: CameraMediaKind) -> FfiMediaKind {
        switch kind {
        case .rawNef: .rawNef
        case .jpeg: .jpeg
        case .video: .video
        case .heif: .heif
        case .other: .other
        }
    }

    private static func mapMedia(_ m: FfiMediaItem) -> CameraMediaItem {
        let kind: CameraMediaKind = switch m.kind {
        case .rawNef: .rawNef
        case .jpeg: .jpeg
        case .video: .video
        case .heif: .heif
        case .other: .other
        }
        return CameraMediaItem(
            handle: m.handle,
            storageId: m.storageId,
            kind: kind,
            filename: m.filename,
            sizeBytes: m.sizeBytes,
            capturedAtText: m.capturedAtText
        )
    }
}
#else
/// 未链接 libnikon_ffi 前的构建占位实现（保证 SwiftUI 工程可直接独立编译检查）
final class StubNikonBridge: NikonClientBridge {
    func probeApGateways() async -> [DiscoveredCamera] { [] }
    func parseNp3Preset(bytes: Data) throws -> ParsedNp3Model { throw BridgeError.ffiNotLinked }
    func buildBuiltinPcDataset(
        name: String,
        baseId: UInt16,
        sharpening: Int8,
        clarity: Int8,
        contrast: Int8,
        brightness: Int8,
        saturation: Int8,
        hue: Int8
    ) -> Data { Data() }

    func connect(
        host: String,
        port: UInt16,
        initiatorGuidHex: String,
        hostName: String
    ) async throws -> any NikonSessionHandle {
        throw BridgeError.ffiNotLinked
    }
}
#endif

func makeDefaultBridge() -> any NikonClientBridge {
#if !NIKON_FFI_STUB
    UniFfiNikonBridge()
#else
    StubNikonBridge()
#endif
}
