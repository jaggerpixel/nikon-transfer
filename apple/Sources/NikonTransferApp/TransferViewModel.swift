import AppKit
import Foundation
import ImageIO
import Observation
import UniformTypeIdentifiers

/// 内置可一键写入 Z7 II 机身 C1–C9 的风格化优化校准配方
struct BuiltinCameraPcPreset: Identifiable, Hashable, Sendable {
    let id: String
    let cameraName: String
    let title: String
    let subtitle: String
    let baseId: UInt16
    let sharpening: Int8
    let clarity: Int8
    let contrast: Int8
    let brightness: Int8
    let saturation: Int8
    let hue: Int8
}

@MainActor
@Observable
final class TransferViewModel {
    // 连接与发现状态
    var discoveredCameras: [DiscoveredCamera] = []
    var manualHost: String = "192.168.1.1"
    var connectedHost: String?
    var isScanning: Bool = false
    var isConnecting: Bool = false
    var connectedCameraName: String?
    var storages: [StorageSlot] = []
    var selectedStorageId: UInt32?

    // 相册与筛选状态
    var allMedia: [CameraMediaItem] = []
    var selectedHandles: Set<UInt32> = []
    var exportedHandles: Set<UInt32> = []
    var filter: MediaKindFilter = .all
    var cardMinWidth: Double = 175

    // 预览与缓存
    var activeItem: CameraMediaItem?
    var activePreviewImage: NSImage?
    var activePreviewPixelSize: CGSize?
    var isLoadingPreview: Bool = false
    var isLightboxOpen: Bool = false
    var thumbnailCache: [UInt32: NSImage] = [:]
    var failedThumbnailHandles: Set<UInt32> = []

    // 云创风格 / 3D LUT 实时调色状态
    var colorPresets: [ColorPresetItem] = ColorGradingEngine.builtinPresets
    var selectedColorPreset: ColorPresetItem = .original
    var lutIntensity: Double = 1.0
    var isShowingOriginal: Bool = false
    var bakePresetOnExport: Bool = true
    var gradedPreviewImage: NSImage?

    // Z7 II 机身 C1–C9 优化校准无线管理状态
    var pcSlots: [PictureControlSlotModel] = TransferViewModel.defaultPlaceholderSlots()
    var selectedPcSlotIndex: UInt8 = 1
    var loadedNp3: ParsedNp3Model?
    var isPcSheetOpen: Bool = false
    var isPcBusy: Bool = false
    var pcStatusMessage: String = "连接相机后可无线读写机身 C1–C9 自定义优化校准"

    // 本地云创配方库 (~/Pictures/NikonRecipes)
    var recipeLibraryDir: URL
    var localRecipes: [LocalRecipeItem] = []
    var recipeSearchText: String = ""
    var selectedRecipeCategory: String = "全部"
    var selectedLocalRecipeId: String?

    // 导出与进度
    var exportDirectory: URL
    var downloadState: DownloadState?
    var statusMessage: String = "准备就绪：打开相机 Wi-Fi 或连接相机热点"
    var errorMessage: String?
    var pairingPinHint: String?

    private let bridge: any NikonClientBridge
    private let browser = BonjourCameraBrowser()
    private var session: (any NikonSessionHandle)?
    private let guidStorageKey = "nikon_initiator_guid_hex"
    private let exportDirStorageKey = "nikon_export_directory_path"
    private let recipeDirStorageKey = "nikon_recipe_library_path"
    private static let adobeLutPath = "/Applications/Adobe Photoshop 2026/Presets/3DLUTs"

    // 缩略图双阶段串行调度队列（阶段 1 用 0x100A 秒出图；阶段 2 空闲时后台锐化；遇大图或下载主动让出）
    private var thumbPendingOrder: [UInt32] = []
    private var hdUpgradePendingOrder: [UInt32] = []
    private var thumbItemMap: [UInt32: CameraMediaItem] = [:]
    private var thumbInFlight: Set<UInt32> = []
    private var hdUpgradedHandles: Set<UInt32> = []
    private var isThumbWorkerRunning = false
    private var priorityHoldCount = 0
    private var lutRenderGeneration = 0

    static let builtinCameraPcRecipes: [BuiltinCameraPcPreset] = [
        BuiltinCameraPcPreset(
            id: "cam.airy",
            cameraName: "Cloud Airy",
            title: "Cloud Airy（日系空气感）",
            subtitle: "基于「人像」微降反差与清晰度，柔和肤色与通透直出",
            baseId: 5,
            sharpening: 1,
            clarity: -2,
            contrast: -2,
            brightness: 1,
            saturation: -1,
            hue: 1
        ),
        BuiltinCameraPcPreset(
            id: "cam.film",
            cameraName: "Cloud Film",
            title: "Cloud Film（复古胶片风）",
            subtitle: "基于「标准」增强反差并略降饱和，街拍人文直出氛围",
            baseId: 1,
            sharpening: 2,
            clarity: 1,
            contrast: 2,
            brightness: 0,
            saturation: -2,
            hue: 1
        ),
        BuiltinCameraPcPreset(
            id: "cam.mono",
            cameraName: "Cloud Mono",
            title: "Cloud Mono（银盐高反差黑白）",
            subtitle: "基于「单色」高锐度与高反差，纪实扫街直出",
            baseId: 4,
            sharpening: 2,
            clarity: 2,
            contrast: 3,
            brightness: 0,
            saturation: 0,
            hue: 0
        ),
    ]

    var activeDisplayImage: NSImage? {
        if isShowingOriginal {
            return activePreviewImage
        }
        return gradedPreviewImage ?? activePreviewImage
    }

    private static func defaultPlaceholderSlots() -> [PictureControlSlotModel] {
        (1...9).map { idx in
            PictureControlSlotModel(
                slotIndex: UInt8(idx),
                slotId: 200 + UInt32(idx),
                isEmpty: true,
                name: "C\(idx) 未读取",
                baseId: 0,
                hasCustomCurve: false
            )
        }
    }

    init(bridge: any NikonClientBridge = makeDefaultBridge()) {
        self.bridge = bridge
        let defaultDir = FileManager.default
            .homeDirectoryForCurrentUser
            .appendingPathComponent("Pictures/NikonTransfer", isDirectory: true)
        if let saved = UserDefaults.standard.string(forKey: exportDirStorageKey) {
            self.exportDirectory = URL(fileURLWithPath: saved, isDirectory: true)
        } else {
            self.exportDirectory = defaultDir
        }
        let defaultRecipeDir = FileManager.default
            .homeDirectoryForCurrentUser
            .appendingPathComponent("Pictures/NikonRecipes", isDirectory: true)
        if let savedRecipes = UserDefaults.standard.string(forKey: recipeDirStorageKey) {
            self.recipeLibraryDir = URL(fileURLWithPath: savedRecipes, isDirectory: true)
        } else {
            self.recipeLibraryDir = defaultRecipeDir
        }
        reloadLocalRecipeLibrary()
    }

    var hasAdobeFilmLuts: Bool {
        FileManager.default.fileExists(atPath: Self.adobeLutPath)
    }

    var recipeCategories: [String] {
        let preferred = ["Nikon Creators", "Color Grading", "NikonPC", "Third Party Creators"]
        let existing = Set(localRecipes.map(\.category))
        let ordered = preferred.filter { existing.contains($0) }
        let extra = existing.subtracting(preferred).sorted()
        return ["全部"] + ordered + extra
    }

    var filteredLocalRecipes: [LocalRecipeItem] {
        let query = recipeSearchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return localRecipes.filter { item in
            let matchCat = (selectedRecipeCategory == "全部") || (item.category == selectedRecipeCategory)
            if !matchCat { return false }
            if query.isEmpty { return true }
            return item.displayName.lowercased().contains(query)
                || item.category.lowercased().contains(query)
                || (item.subfolder?.lowercased().contains(query) ?? false)
        }
    }

    var filteredMedia: [CameraMediaItem] {
        switch filter {
        case .all: allMedia
        case .rawNef: allMedia.filter { $0.kind == .rawNef }
        case .jpeg: allMedia.filter { $0.kind == .jpeg }
        case .video: allMedia.filter { $0.kind == .video }
        }
    }

    func count(for targetFilter: MediaKindFilter) -> Int {
        switch targetFilter {
        case .all: allMedia.count
        case .rawNef: allMedia.filter { $0.kind == .rawNef }.count
        case .jpeg: allMedia.filter { $0.kind == .jpeg }.count
        case .video: allMedia.filter { $0.kind == .video }.count
        }
    }

    func startDiscovery() {
        isScanning = true
        statusMessage = "正在通过 Bonjour 与热点网关扫描尼康相机..."
        browser.start { [weak self] mdnsList in
            Task { @MainActor in
                self?.mergeCameras(mdnsList)
            }
        }
        Task {
            let apList = await bridge.probeApGateways()
            mergeCameras(apList)
            isScanning = false
            if connectedCameraName == nil && discoveredCameras.isEmpty {
                statusMessage = "暂未发现相机，请确认相机 Wi-Fi 已开启或直接输入相机 IP"
            } else if connectedCameraName == nil {
                statusMessage = "已发现 \(discoveredCameras.count) 台候选设备"
            }
        }
    }

    func connect(to host: String, port: UInt16 = 15740, pairFirst: Bool = false) {
        let trimmed = host.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        isConnecting = true
        errorMessage = nil
        statusMessage = "正在与 \(trimmed):\(port) 建立 PTP/IP 双通道连接..."
        let guidHex = loadOrGenerateGuidHex()
        let hostName = Host.current().localizedName ?? "NikonTransferMac"

        Task {
            do {
                let handle = try await bridge.connect(
                    host: trimmed,
                    port: port,
                    initiatorGuidHex: guidHex,
                    hostName: hostName
                )
                self.session = handle
                self.connectedCameraName = handle.cameraName
                self.connectedHost = "\(trimmed):\(port)"

                if pairFirst {
                    self.statusMessage = "请在相机屏幕上点击确定完成配对..."
                    let pair = try await handle.runPairing()
                    self.pairingPinHint = pair.pinHint
                    UserDefaults.standard.set(pair.initiatorGuidHex, forKey: self.guidStorageKey)
                }

                try await self.reloadStoragesAndMedia()
                self.isConnecting = false
            } catch {
                self.errorMessage = error.localizedDescription
                self.statusMessage = "连接失败，请检查相机是否处于传输/Wi-Fi 连接界面"
                self.isConnecting = false
            }
        }
    }

    func disconnect() {
        thumbPendingOrder.removeAll()
        hdUpgradePendingOrder.removeAll()
        thumbItemMap.removeAll()
        thumbInFlight.removeAll()
        hdUpgradedHandles.removeAll()
        isThumbWorkerRunning = false
        priorityHoldCount = 0

        session?.close()
        session = nil
        connectedCameraName = nil
        connectedHost = nil
        storages = []
        selectedStorageId = nil
        allMedia = []
        selectedHandles.removeAll()
        thumbnailCache.removeAll()
        failedThumbnailHandles.removeAll()
        activeItem = nil
        activePreviewImage = nil
        activePreviewPixelSize = nil
        gradedPreviewImage = nil
        isShowingOriginal = false
        isLightboxOpen = false
        isPcSheetOpen = false
        pcSlots = Self.defaultPlaceholderSlots()
        pcStatusMessage = "连接相机后可无线读写机身 C1–C9 自定义优化校准"
        statusMessage = "已安全断开与相机的连接"
    }

    func refreshMedia() {
        guard let sid = selectedStorageId else { return }
        Task {
            do {
                try await loadMedia(storageId: sid)
            } catch {
                errorMessage = "刷新目录失败: \(error.localizedDescription)"
            }
        }
    }

    func reloadStoragesAndMedia() async throws {
        guard let session else { return }
        let slots = try await session.listStorages()
        self.storages = slots
        if let first = slots.first {
            self.selectedStorageId = first.storageId
            try await loadMedia(storageId: first.storageId)
        }
    }

    func loadMedia(storageId: UInt32) async throws {
        guard let session else { return }
        thumbPendingOrder.removeAll()
        hdUpgradePendingOrder.removeAll()
        thumbItemMap.removeAll()
        hdUpgradedHandles.removeAll()
        thumbnailCache.removeAll()
        failedThumbnailHandles.removeAll()

        statusMessage = "正在极速拉取存储卡目录索引..."
        let items = try await session.listMedia(storageId: storageId)
        self.allMedia = items.sorted { $0.handle > $1.handle }
        self.statusMessage = "已加载 \(items.count) 个媒体文件"
    }

    /// 请求加载网格缩略图（先 0x100A 秒出图，队列空闲后再后台升级 Retina 锐利版）
    func enqueueThumbnailIfNeeded(for item: CameraMediaItem) {
        guard session != nil else { return }
        if failedThumbnailHandles.contains(item.handle) || thumbInFlight.contains(item.handle) {
            return
        }
        let hasCached = thumbnailCache[item.handle] != nil
        let needsHdUpgrade = (item.kind == .rawNef || item.kind == .jpeg) && !hdUpgradedHandles.contains(item.handle)
        if hasCached && !needsHdUpgrade {
            return
        }

        thumbItemMap[item.handle] = item
        if !hasCached {
            thumbPendingOrder.removeAll { $0 == item.handle }
            thumbPendingOrder.append(item.handle)
        } else if needsHdUpgrade {
            hdUpgradePendingOrder.removeAll { $0 == item.handle }
            hdUpgradePendingOrder.append(item.handle)
        }
        startThumbnailWorkerIfNeeded()
    }

    private func startThumbnailWorkerIfNeeded() {
        guard !isThumbWorkerRunning else { return }
        isThumbWorkerRunning = true

        Task {
            defer { self.isThumbWorkerRunning = false }
            while !self.thumbPendingOrder.isEmpty || !self.hdUpgradePendingOrder.isEmpty {
                guard let session = self.session else { break }

                // 高优先级任务（大图检视或文件传输）进行期间主动让出单条 Wi-Fi 通道，不抢带宽
                if self.priorityHoldCount > 0 || self.downloadState != nil {
                    try? await Task.sleep(for: .milliseconds(80))
                    continue
                }

                if !self.thumbPendingOrder.isEmpty {
                    let handle = self.thumbPendingOrder.removeLast()
                    guard let item = self.thumbItemMap[handle], self.thumbnailCache[handle] == nil else {
                        continue
                    }
                    self.thumbInFlight.insert(handle)

                    let fastData = try? await session.getThumbnail(handle: item.handle)
                    if let fastData,
                       let (img, _) = await Self.decodeImage(data: fastData, maxPixelSize: 720)
                    {
                        self.thumbnailCache[handle] = img
                        if item.kind == .rawNef || item.kind == .jpeg,
                           !self.hdUpgradedHandles.contains(handle)
                        {
                            self.hdUpgradePendingOrder.removeAll { $0 == handle }
                            self.hdUpgradePendingOrder.append(handle)
                        }
                    } else if let fallbackData = try? await session.getHdThumbnail(
                        handle: item.handle,
                        kind: item.kind,
                        totalSizeBytes: item.sizeBytes
                    ),
                              let (img, _) = await Self.decodeImage(data: fallbackData, maxPixelSize: 720)
                    {
                        self.hdUpgradedHandles.insert(handle)
                        self.thumbnailCache[handle] = img
                    } else {
                        self.failedThumbnailHandles.insert(handle)
                    }
                    self.thumbInFlight.remove(handle)
                } else if !self.hdUpgradePendingOrder.isEmpty {
                    let handle = self.hdUpgradePendingOrder.removeLast()
                    guard let item = self.thumbItemMap[handle],
                          !self.hdUpgradedHandles.contains(handle)
                    else {
                        continue
                    }
                    self.thumbInFlight.insert(handle)
                    if let hdData = try? await session.getHdThumbnail(
                        handle: item.handle,
                        kind: item.kind,
                        totalSizeBytes: item.sizeBytes
                    ),
                       let (img, pxSize) = await Self.decodeImage(data: hdData, maxPixelSize: 720),
                       pxSize.width > 160 || pxSize.height > 160
                    {
                        self.thumbnailCache[handle] = img
                    }
                    self.hdUpgradedHandles.insert(handle)
                    self.thumbInFlight.remove(handle)
                }
            }
        }
    }

    /// 点击照片打开高清大图检视（最高保留 12000px 原始预览分辨率以支持 1:1 查对焦）
    func inspectPhoto(_ item: CameraMediaItem, openLightbox: Bool = false) {
        guard let session else { return }
        activeItem = item
        if let thumb = thumbnailCache[item.handle] {
            activePreviewImage = thumb
            activePreviewPixelSize = thumb.size
            refreshGradedPreview()
        } else {
            activePreviewImage = nil
            activePreviewPixelSize = nil
            gradedPreviewImage = nil
        }
        if openLightbox {
            isLightboxOpen = true
        }
        isLoadingPreview = true
        priorityHoldCount += 1
        let targetHandle = item.handle

        Task {
            defer { self.priorityHoldCount = max(0, self.priorityHoldCount - 1) }
            do {
                var enriched = item
                if item.sizeBytes == 0 {
                    if let detail = try? await session.getObjectInfo(
                        storageId: item.storageId,
                        handle: item.handle
                    ) {
                        enriched = detail
                        if let idx = self.allMedia.firstIndex(where: { $0.handle == detail.handle }) {
                            self.allMedia[idx] = detail
                        }
                        if self.activeItem?.handle == targetHandle {
                            self.activeItem = detail
                        }
                    }
                }

                let data = try await session.getLargePreview(
                    handle: enriched.handle,
                    kind: enriched.kind,
                    totalSizeBytes: enriched.sizeBytes
                )
                // 解码完整分辨率预览图（不再压到 4096 以下，确保 45MP 相机 JPG/NEF 预览 1:1 锐利）
                if let (img, pxSize) = await Self.decodeImage(data: data, maxPixelSize: 12000),
                   self.activeItem?.handle == targetHandle
                {
                    self.activePreviewImage = img
                    self.activePreviewPixelSize = pxSize
                    self.refreshGradedPreview()
                }
            } catch {
                self.errorMessage = "高清预览加载失败: \(error.localizedDescription)"
            }
            if self.activeItem?.handle == targetHandle {
                self.isLoadingPreview = false
            }
        }
    }

    /// 在当前筛选列表内切换上一张 / 下一张照片
    func stepActivePhoto(delta: Int) {
        let list = filteredMedia
        guard !list.isEmpty else { return }
        guard let current = activeItem,
              let idx = list.firstIndex(where: { $0.handle == current.handle })
        else {
            if let first = list.first {
                inspectPhoto(first)
            }
            return
        }
        let nextIdx = (idx + delta + list.count) % list.count
        inspectPhoto(list[nextIdx])
    }

    func toggleSelection(for handle: UInt32) {
        if selectedHandles.contains(handle) {
            selectedHandles.remove(handle)
        } else {
            selectedHandles.insert(handle)
        }
    }

    func selectAllFiltered() {
        selectedHandles.formUnion(filteredMedia.map(\.handle))
    }

    func invertSelection() {
        let current = Set(filteredMedia.map(\.handle))
        for h in current {
            if selectedHandles.contains(h) {
                selectedHandles.remove(h)
            } else {
                selectedHandles.insert(h)
            }
        }
    }

    func chooseExportDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        panel.prompt = "选择导出目录"
        panel.directoryURL = exportDirectory
        if panel.runModal() == .OK, let url = panel.url {
            exportDirectory = url
            UserDefaults.standard.set(url.path, forKey: exportDirStorageKey)
        }
    }

    func openExportFolderInFinder() {
        try? FileManager.default.createDirectory(at: exportDirectory, withIntermediateDirectories: true)
        NSWorkspace.shared.open(exportDirectory)
    }

    func downloadSingle(_ item: CameraMediaItem) {
        downloadItems([item])
    }

    func downloadSelected() {
        let targets = allMedia.filter { selectedHandles.contains($0.handle) }
        downloadItems(targets)
    }

    private func downloadItems(_ targets: [CameraMediaItem]) {
        guard let session, !targets.isEmpty else { return }
        try? FileManager.default.createDirectory(at: exportDirectory, withIntermediateDirectories: true)
        let destDir = exportDirectory
        let activePreset = selectedColorPreset
        let activeIntensity = lutIntensity
        let shouldBakeLut = bakePresetOnExport && activePreset.cubeDimension >= 2 && activeIntensity > 0.01
        errorMessage = nil
        priorityHoldCount += 1

        Task {
            defer { self.priorityHoldCount = max(0, self.priorityHoldCount - 1) }
            var importedCount = 0
            var bakedCount = 0
            for (idx, item) in targets.enumerated() {
                do {
                    let detailed: CameraMediaItem = if item.sizeBytes == 0 {
                        try await session.getObjectInfo(storageId: item.storageId, handle: item.handle)
                    } else {
                        item
                    }
                    if let pos = self.allMedia.firstIndex(where: { $0.handle == detailed.handle }) {
                        self.allMedia[pos] = detailed
                    }

                    let dest = destDir.appendingPathComponent(detailed.filename)
                    let startedAt = Date()
                    _ = try await session.downloadFile(
                        handle: detailed.handle,
                        filenameHint: detailed.filename,
                        destPath: dest.path,
                        knownSizeBytes: detailed.sizeBytes
                    ) { [weak self] done, total in
                        let elapsed = max(Date().timeIntervalSince(startedAt), 0.05)
                        let speed = Double(done) / elapsed
                        Task { @MainActor in
                            self?.downloadState = DownloadState(
                                filename: detailed.filename,
                                currentIndex: idx + 1,
                                totalCount: targets.count,
                                bytesDone: done,
                                totalBytes: total,
                                bytesPerSecond: speed
                            )
                        }
                    }

                    // 选中了云创风 / 3D LUT 且开启套色导出时，额外渲染并保存一份成品套色 JPG
                    if shouldBakeLut,
                       detailed.kind == .jpeg || detailed.kind == .rawNef || detailed.kind == .heif
                    {
                        var renderedJpg: Data?
                        if let rawBytes = try? Data(contentsOf: dest) {
                            renderedJpg = await Task.detached(priority: .userInitiated) {
                                ColorGradingEngine.renderJpegBytes(
                                    sourceImageBytes: rawBytes,
                                    preset: activePreset,
                                    intensity: activeIntensity
                                )
                            }.value
                        }
                        if renderedJpg == nil,
                           let previewBytes = try? await session.getLargePreview(
                               handle: detailed.handle,
                               kind: detailed.kind,
                               totalSizeBytes: detailed.sizeBytes
                           )
                        {
                            renderedJpg = await Task.detached(priority: .userInitiated) {
                                ColorGradingEngine.renderJpegBytes(
                                    sourceImageBytes: previewBytes,
                                    preset: activePreset,
                                    intensity: activeIntensity
                                )
                            }.value
                        }
                        if let jpgData = renderedJpg {
                            let stem = dest.deletingPathExtension().lastPathComponent
                            let tag = Self.sanitizeFilenameComponent(activePreset.name)
                            let lutDest = destDir.appendingPathComponent("\(stem)_\(tag).jpg")
                            try? jpgData.write(to: lutDest, options: .atomic)
                            bakedCount += 1
                        }
                    }

                    self.exportedHandles.insert(detailed.handle)
                    importedCount += 1
                } catch {
                    self.errorMessage = "下载 \(item.filename) 失败: \(error.localizedDescription)"
                    if case FfiError.Cancelled = error {
                        break
                    }
                }
            }
            self.downloadState = nil
            if bakedCount > 0 {
                self.statusMessage = "已成功导出 \(importedCount)/\(targets.count) 个原文件（另生成 \(bakedCount) 张「\(activePreset.name)」套色 JPG）"
            } else {
                self.statusMessage = "已成功导出 \(importedCount)/\(targets.count) 个文件至 \(destDir.lastPathComponent)"
            }
        }
    }

    // MARK: - 云创风 3D LUT 实时调色控制

    func selectColorPreset(_ preset: ColorPresetItem) {
        selectedColorPreset = preset
        isShowingOriginal = false
        refreshGradedPreview()
        if preset.cubeDimension >= 2 {
            statusMessage = "已应用色彩预设「\(preset.name)」(\(Int((lutIntensity * 100).rounded()))%)"
        } else {
            statusMessage = "已恢复相机原始色彩预览"
        }
    }

    func updateLutIntensity(_ value: Double) {
        lutIntensity = min(max(value, 0), 1)
        isShowingOriginal = false
        refreshGradedPreview()
    }

    func refreshGradedPreview() {
        lutRenderGeneration += 1
        let gen = lutRenderGeneration
        let preset = selectedColorPreset
        let intensity = lutIntensity

        guard let baseImage = activePreviewImage,
              preset.cubeDimension >= 2,
              !preset.cubeData.isEmpty,
              intensity > 0.01,
              let cg = baseImage.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else {
            gradedPreviewImage = nil
            return
        }

        let targetSize = baseImage.size
        Task {
            let outCg = await Task.detached(priority: .userInitiated) {
                ColorGradingEngine.renderPreviewCG(cgImage: cg, preset: preset, intensity: intensity)
            }.value
            guard self.lutRenderGeneration == gen, let outCg else { return }
            self.gradedPreviewImage = NSImage(cgImage: outCg, size: targetSize)
        }
    }

    func importCubeLut(openAdobeFolder: Bool = false) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = []
        if openAdobeFolder, hasAdobeFilmLuts {
            panel.directoryURL = URL(fileURLWithPath: Self.adobeLutPath, isDirectory: true)
        }
        panel.prompt = "导入 3D LUT (.cube)"
        guard panel.runModal() == .OK, let url = panel.url else { return }

        do {
            let raw = try Data(contentsOf: url)
            if raw.starts(with: Data([0x4E, 0x43, 0x50, 0x00])) {
                let parsed = try bridge.parseNp3Preset(bytes: raw)
                let title = url.deletingPathExtension().lastPathComponent
                if let preset = ColorGradingEngine.fromNp3Model(parsed, displayTitle: title.isEmpty ? parsed.name : title) {
                    colorPresets.removeAll { $0.id == preset.id }
                    colorPresets.append(preset)
                    selectColorPreset(preset)
                    statusMessage = "已将尼康配方「\(preset.name)」转为软件套色滤镜"
                    return
                }
            }
            let preset = try ColorGradingEngine.parseCubeFile(at: url)
            colorPresets.removeAll { $0.id == preset.id }
            colorPresets.append(preset)
            selectColorPreset(preset)
        } catch {
            errorMessage = "导入滤镜失败: \(error.localizedDescription)"
            statusMessage = "导入滤镜失败: \(error.localizedDescription)"
        }
    }

    // MARK: - Z7 II 机身 C1–C9 优化校准无线管理

    func openPictureControlManager() {
        isPcSheetOpen = true
        reloadLocalRecipeLibrary()
        if session != nil && !isPcBusy {
            refreshPictureControlSlots()
        }
    }

    func reloadLocalRecipeLibrary() {
        let root = recipeLibraryDir
        guard FileManager.default.fileExists(atPath: root.path) else {
            localRecipes = []
            return
        }
        let fm = FileManager.default
        guard let enumerator = fm.enumerator(
            at: root,
            includingPropertiesForKeys: [.isRegularFileKey],
            options: [.skipsHiddenFiles]
        ) else {
            localRecipes = []
            return
        }
        var items: [LocalRecipeItem] = []
        let baseComponentsCount = root.standardizedFileURL.pathComponents.count
        for case let fileUrl as URL in enumerator {
            let ext = fileUrl.pathExtension.lowercased()
            guard ext == "np3" || ext == "ncp" else { continue }
            let comps = fileUrl.standardizedFileURL.pathComponents
            let rel = comps.count > baseComponentsCount ? Array(comps.dropFirst(baseComponentsCount)) : [fileUrl.lastPathComponent]
            let category = rel.count >= 2 ? rel[0] : "本地配方"
            let subfolder = rel.count >= 3 ? rel[1..<rel.count - 1].joined(separator: " / ") : nil
            let displayName = fileUrl.deletingPathExtension().lastPathComponent
            items.append(
                LocalRecipeItem(
                    filename: fileUrl.lastPathComponent,
                    displayName: displayName,
                    category: category,
                    subfolder: subfolder,
                    fileExtension: ext.uppercased(),
                    url: fileUrl
                )
            )
        }
        items.sort { lhs, rhs in
            if lhs.category != rhs.category { return lhs.category < rhs.category }
            return lhs.displayName.localizedStandardCompare(rhs.displayName) == .orderedAscending
        }
        localRecipes = items
    }

    func selectLocalRecipe(_ item: LocalRecipeItem) {
        do {
            let raw = try Data(contentsOf: item.url)
            let parsed = try bridge.parseNp3Preset(bytes: raw)
            loadedNp3 = parsed
            selectedLocalRecipeId = item.id
            if let preset = ColorGradingEngine.fromNp3Model(parsed, displayTitle: item.displayName) {
                colorPresets.removeAll { $0.id == preset.id }
                colorPresets.append(preset)
                selectColorPreset(preset)
            }
            pcStatusMessage = "已加载「\(item.displayName)」→ 已同步生成软件套色滤镜，可直接预览/导出或写入 C\(selectedPcSlotIndex)"
        } catch {
            pcStatusMessage = "读取「\(item.filename)」失败: \(error.localizedDescription)"
        }
    }

    func applyLoadedNp3ToPreview() {
        guard let np3 = loadedNp3 else { return }
        let title = localRecipes.first(where: { $0.id == selectedLocalRecipeId })?.displayName ?? np3.name
        if let preset = ColorGradingEngine.fromNp3Model(np3, displayTitle: title) {
            colorPresets.removeAll { $0.id == preset.id }
            colorPresets.append(preset)
            selectColorPreset(preset)
        }
        isPcSheetOpen = false
    }

    func chooseRecipeLibraryDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.directoryURL = recipeLibraryDir
        panel.prompt = "选择云创配方库目录"
        if panel.runModal() == .OK, let url = panel.url {
            recipeLibraryDir = url
            UserDefaults.standard.set(url.path, forKey: recipeDirStorageKey)
            reloadLocalRecipeLibrary()
            pcStatusMessage = "已加载配方目录（共找到 \(localRecipes.count) 个 .NP3/.NCP 配方）"
        }
    }

    func refreshPictureControlSlots() {
        guard let session else {
            pcStatusMessage = "请先连接尼康相机后再读取机身 C1–C9 槽位"
            return
        }
        isPcBusy = true
        pcStatusMessage = "正在通过 PTP/IP 读取相机 C1–C9 优化校准列表..."
        priorityHoldCount += 1

        Task {
            defer {
                self.isPcBusy = false
                self.priorityHoldCount = max(0, self.priorityHoldCount - 1)
            }
            do {
                let slots = try await session.listPictureControlSlots()
                self.pcSlots = slots
                let usedCount = slots.filter { !$0.isEmpty }.count
                self.pcStatusMessage = "读取完成：相机当前已占用 \(usedCount)/9 个自定义优化校准槽位"
            } catch {
                self.pcStatusMessage = "读取机身槽位失败: \(error.localizedDescription)"
            }
        }
    }

    func importNp3File() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = []
        panel.prompt = "导入尼康云创 .NP3 配方"
        guard panel.runModal() == .OK, let url = panel.url else { return }

        do {
            let raw = try Data(contentsOf: url)
            if !raw.starts(with: Data([0x4E, 0x43, 0x50, 0x00])),
               let head = String(data: raw.prefix(512), encoding: .utf8),
               head.contains("LUT_3D_SIZE")
            {
                pcStatusMessage = "这是一个 .cube 3D LUT 调色文件，请点击主界面调色栏或侧栏「导入 .cube」使用"
                return
            }
            let parsed = try bridge.parseNp3Preset(bytes: raw)
            loadedNp3 = parsed
            let title = url.deletingPathExtension().lastPathComponent
            if let preset = ColorGradingEngine.fromNp3Model(parsed, displayTitle: title.isEmpty ? parsed.name : title) {
                colorPresets.removeAll { $0.id == preset.id }
                colorPresets.append(preset)
                selectColorPreset(preset)
            }
            pcStatusMessage = "已解析 .NP3「\(parsed.name)」(v\(parsed.version))并生成套色滤镜，可预览或写入 C\(selectedPcSlotIndex)"
        } catch {
            pcStatusMessage = "解析 .NP3 文件失败: \(error.localizedDescription)"
        }
    }

    func writeBuiltinPcToSlot(_ recipe: BuiltinCameraPcPreset, slotIndex: UInt8) {
        let dataset = bridge.buildBuiltinPcDataset(
            name: recipe.cameraName,
            baseId: recipe.baseId,
            sharpening: recipe.sharpening,
            clarity: recipe.clarity,
            contrast: recipe.contrast,
            brightness: recipe.brightness,
            saturation: recipe.saturation,
            hue: recipe.hue
        )
        writeDatasetToSlot(dataset, displayName: recipe.cameraName, slotIndex: slotIndex)
    }

    func writeLoadedNp3ToSlot(slotIndex: UInt8) {
        guard let np3 = loadedNp3 else { return }
        writeDatasetToSlot(np3.dataset, displayName: np3.name, slotIndex: slotIndex)
    }

    private func writeDatasetToSlot(_ dataset: Data, displayName: String, slotIndex: UInt8) {
        guard let session else {
            pcStatusMessage = "请先连接尼康相机后再写入机身"
            return
        }
        isPcBusy = true
        pcStatusMessage = "正在将「\(displayName)」无线写入相机 C\(slotIndex)..."
        priorityHoldCount += 1

        Task {
            defer {
                self.isPcBusy = false
                self.priorityHoldCount = max(0, self.priorityHoldCount - 1)
            }
            do {
                let updated = try await session.writePictureControlSlot(slotIndex: slotIndex, dataset: dataset)
                if let idx = self.pcSlots.firstIndex(where: { $0.slotIndex == slotIndex }) {
                    self.pcSlots[idx] = updated
                }
                self.pcStatusMessage = "成功写入相机 C\(slotIndex)：「\(updated.name)」已生效"
            } catch {
                self.pcStatusMessage = "写入 C\(slotIndex) 失败: \(error.localizedDescription)"
            }
        }
    }

    func clearPcSlot(_ slotIndex: UInt8) {
        guard let session else {
            pcStatusMessage = "请先连接尼康相机后再清空槽位"
            return
        }
        isPcBusy = true
        pcStatusMessage = "正在清空相机 C\(slotIndex)..."
        priorityHoldCount += 1

        Task {
            defer {
                self.isPcBusy = false
                self.priorityHoldCount = max(0, self.priorityHoldCount - 1)
            }
            do {
                try await session.deletePictureControlSlot(slotIndex: slotIndex)
                if let idx = self.pcSlots.firstIndex(where: { $0.slotIndex == slotIndex }) {
                    self.pcSlots[idx] = PictureControlSlotModel(
                        slotIndex: slotIndex,
                        slotId: 200 + UInt32(slotIndex),
                        isEmpty: true,
                        name: "C\(slotIndex) 空槽位",
                        baseId: 0,
                        hasCustomCurve: false
                    )
                }
                self.pcStatusMessage = "已清空相机 C\(slotIndex) 优化校准槽位"
            } catch {
                self.pcStatusMessage = "清空 C\(slotIndex) 失败: \(error.localizedDescription)"
            }
        }
    }

    private static func sanitizeFilenameComponent(_ raw: String) -> String {
        let invalid = CharacterSet(charactersIn: "/:\\?%*|\"<> ")
        let cleaned = raw.components(separatedBy: invalid).filter { !$0.isEmpty }.joined(separator: "_")
        return cleaned.isEmpty ? "LUT" : String(cleaned.prefix(24))
    }

    func cancelDownload() {
        session?.cancelTransfer()
    }

    private func mergeCameras(_ incoming: [DiscoveredCamera]) {
        var map = Dictionary(uniqueKeysWithValues: discoveredCameras.map { ($0.id, $0) })
        for cam in incoming {
            map[cam.id] = cam
        }
        discoveredCameras = map.values.sorted { $0.name < $1.name }
    }

    private func loadOrGenerateGuidHex() -> String {
        if let saved = UserDefaults.standard.string(forKey: guidStorageKey), saved.count == 32 {
            return saved
        }
        let hex = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
        UserDefaults.standard.set(hex, forKey: guidStorageKey)
        return hex
    }

    /// 使用 ImageIO 高精度解码并自动应用 EXIF 旋转，返回 `(NSImage, 真实像素宽高)`
    private static func decodeImage(data: Data, maxPixelSize: Int) async -> (NSImage, CGSize)? {
        let cgImage: CGImage? = await Task.detached(priority: .userInitiated) {
            guard let source = CGImageSourceCreateWithData(data as CFData, nil) else {
                return nil
            }
            let opts: [CFString: Any] = [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceShouldCacheImmediately: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
            ]
            return CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary)
        }.value

        if let cgImage {
            let px = CGSize(width: cgImage.width, height: cgImage.height)
            return (NSImage(cgImage: cgImage, size: px), px)
        }
        if let img = NSImage(data: data) {
            return (img, img.size)
        }
        return nil
    }
}
