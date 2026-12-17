import Foundation

/// 相机服务广播模式
enum CameraMode: String, Sendable {
    case pairing = "配对模式"
    case transfer = "传输/控制模式"
    case unknown = "热点/直连"
}

/// 发现到的尼康相机节点
struct DiscoveredCamera: Identifiable, Hashable, Sendable {
    var id: String { "\(host):\(port)" }
    let name: String
    let host: String
    let port: UInt16
    let guid: String?
    let mode: CameraMode
    let isApFallback: Bool
}

/// 存储卡信息
struct StorageSlot: Identifiable, Hashable, Sendable {
    var id: UInt32 { storageId }
    let storageId: UInt32
    let description: String
    let maxCapacityBytes: UInt64
    let freeSpaceBytes: UInt64

    var usedFraction: Double {
        guard maxCapacityBytes > 0 else { return 0 }
        let used = maxCapacityBytes.saturatingSubtract(freeSpaceBytes)
        return min(max(Double(used) / Double(maxCapacityBytes), 0), 1)
    }
}

private extension UInt64 {
    func saturatingSubtract(_ other: UInt64) -> UInt64 {
        self >= other ? self - other : 0
    }
}

/// 媒体格式过滤
enum MediaKindFilter: String, CaseIterable, Identifiable, Sendable {
    case all = "全部"
    case rawNef = "NEF"
    case jpeg = "JPG"
    case video = "视频"

    var id: String { rawValue }
}

/// 媒体格式类型
enum CameraMediaKind: String, Sendable {
    case rawNef = "NEF"
    case jpeg = "JPG"
    case video = "MOV"
    case heif = "HIF"
    case other = "FILE"
}

/// 相机内单张照片/视频
struct CameraMediaItem: Identifiable, Hashable, Sendable {
    var id: UInt32 { handle }
    let handle: UInt32
    let storageId: UInt32
    let kind: CameraMediaKind
    let filename: String
    let sizeBytes: UInt64
    let capturedAtText: String?
}

/// 配对反馈结果
struct CameraPairingResult: Sendable {
    let pinHint: String?
    let initiatorGuidHex: String
    let cameraGuidHex: String
}

/// 下载进度状态
struct DownloadState: Sendable {
    let filename: String
    let currentIndex: Int
    let totalCount: Int
    let bytesDone: UInt64
    let totalBytes: UInt64
    let bytesPerSecond: Double
}

/// 相机内自定义优化校准槽位 (C1–C9)
struct PictureControlSlotModel: Identifiable, Hashable, Sendable {
    var id: UInt8 { slotIndex }
    let slotIndex: UInt8
    let slotId: UInt32
    let isEmpty: Bool
    let name: String
    let baseId: UInt16
    let hasCustomCurve: Bool
}

/// 解析后的 `.NP3` 文件预设模型
struct ParsedNp3Model: Sendable {
    let name: String
    let version: String
    let baseId: UInt16
    let isFlexibleColor: Bool
    let dataset: Data
    let contrast: Int8
    let brightness: Int8
    let saturation: Int8
    let hue: Int8
    let sharpening: Int8
    let clarity: Int8
    let lut17Rgb: [Float]
    let warnings: [String]
}

/// 本地 `~/Pictures/NikonRecipes` 扫描到的云创 / 优化校准配方条目
struct LocalRecipeItem: Identifiable, Hashable, Sendable {
    var id: String { url.path }
    let filename: String
    let displayName: String
    let category: String
    let subfolder: String?
    let fileExtension: String
    let url: URL
}
