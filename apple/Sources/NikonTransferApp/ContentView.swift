import SwiftUI

struct ContentView: View {
    @State private var vm = TransferViewModel()
    @State private var showManualConnect = false

    private var gridColumns: [GridItem] {
        [GridItem(.adaptive(minimum: vm.cardMinWidth, maximum: vm.cardMinWidth + 60), spacing: 14)]
    }

    var body: some View {
        ZStack {
            VStack(spacing: 0) {
                studioTopBar
                Divider().overlay(StudioTheme.borderSubtle)

                HStack(spacing: 0) {
                    studioSidebar
                        .frame(width: 268)
                    Divider().overlay(StudioTheme.borderSubtle)

                    contactSheetStage
                        .frame(maxWidth: .infinity, maxHeight: .infinity)

                    Divider().overlay(StudioTheme.borderSubtle)
                    loupeInspector
                        .frame(minWidth: 340, idealWidth: 420, maxWidth: 520)
                }
            }
            .background(StudioTheme.bgCanvas)

            if vm.isLightboxOpen {
                lightboxOverlay
                    .transition(.opacity)
            }
        }
        .sheet(isPresented: $vm.isPcSheetOpen) {
            pictureControlSheet
        }
        .foregroundStyle(StudioTheme.textPrimary)
        .preferredColorScheme(.dark)
        .onAppear {
            vm.startDiscovery()
        }
    }

    // MARK: - 顶部专业暗房工具栏（为 macOS 隐藏标题栏红绿灯预留安全呼吸区）
    private var studioTopBar: some View {
        let canImport = !vm.selectedHandles.isEmpty && vm.downloadState == nil
        let willBake = vm.bakePresetOnExport && vm.selectedColorPreset.cubeDimension >= 2 && vm.lutIntensity > 0.01

        return HStack(spacing: 14) {
            HStack(spacing: 10) {
                ZStack {
                    RoundedRectangle(cornerRadius: 9)
                        .fill(StudioTheme.goldGradient)
                        .frame(width: 30, height: 30)
                        .shadow(color: StudioTheme.nikonGold.opacity(0.28), radius: 8, y: 2)
                    Image(systemName: "camera.aperture")
                        .font(.system(size: 15, weight: .bold))
                        .foregroundStyle(.black)
                }

                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 5) {
                        Text("NIKON TRANSFER")
                            .font(.system(size: 11.5, weight: .heavy, design: .rounded))
                            .tracking(1.2)
                        Text("STUDIO")
                            .font(.system(size: 9, weight: .bold, design: .rounded))
                            .tracking(0.8)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(StudioTheme.nikonGold.opacity(0.16))
                            .foregroundStyle(StudioTheme.nikonGold)
                            .clipShape(Capsule())
                    }
                    HStack(spacing: 5) {
                        ZStack {
                            if vm.connectedCameraName != nil {
                                Circle()
                                    .fill(StudioTheme.accentEmerald.opacity(0.35))
                                    .frame(width: 11, height: 11)
                            }
                            Circle()
                                .fill(vm.connectedCameraName != nil ? StudioTheme.accentEmerald : StudioTheme.textMuted)
                                .frame(width: 6.5, height: 6.5)
                        }
                        Text(vm.connectedCameraName ?? "等待连接相机")
                            .font(.system(size: 10.5))
                            .foregroundStyle(vm.connectedCameraName != nil ? StudioTheme.textPrimary.opacity(0.85) : StudioTheme.textSecondary)
                            .lineLimit(1)
                    }
                }
            }

            Spacer(minLength: 8)

            HStack(spacing: 3) {
                ForEach(MediaKindFilter.allCases) { f in
                    let isSelected = vm.filter == f
                    let cnt = vm.count(for: f)
                    Button {
                        withAnimation(.easeInOut(duration: 0.16)) {
                            vm.filter = f
                        }
                    } label: {
                        HStack(spacing: 5) {
                            Text(f.rawValue)
                                .font(.system(size: 11.5, weight: isSelected ? .bold : .medium))
                            if vm.connectedCameraName != nil {
                                Text("\(cnt)")
                                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                                    .monospacedDigit()
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(isSelected ? Color.black.opacity(0.22) : Color.white.opacity(0.07))
                                    .clipShape(Capsule())
                            }
                        }
                        .padding(.horizontal, 11)
                        .padding(.vertical, 5.5)
                        .background {
                            if isSelected {
                                RoundedRectangle(cornerRadius: 7)
                                    .fill(StudioTheme.goldGradient)
                                    .shadow(color: StudioTheme.nikonGold.opacity(0.22), radius: 5, y: 1)
                            }
                        }
                        .foregroundStyle(isSelected ? .black : StudioTheme.textSecondary)
                        .contentShape(RoundedRectangle(cornerRadius: 7))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(3)
            .background(StudioTheme.bgCard)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(StudioTheme.borderSubtle, lineWidth: 1))

            Spacer(minLength: 8)

            HStack(spacing: 10) {
                HStack(spacing: 5) {
                    Image(systemName: "square.grid.3x3")
                        .font(.system(size: 10.5))
                        .foregroundStyle(StudioTheme.textMuted)
                    Slider(value: $vm.cardMinWidth, in: 130...260)
                        .frame(width: 78)
                        .tint(StudioTheme.nikonGold)
                    Image(systemName: "square.grid.2x2")
                        .font(.system(size: 11.5))
                        .foregroundStyle(StudioTheme.textMuted)
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(StudioTheme.bgCard.opacity(0.75))
                .clipShape(Capsule())
                .overlay(Capsule().stroke(StudioTheme.borderSubtle, lineWidth: 1))

                Menu {
                    Button("全选当前筛选 (\(vm.filteredMedia.count))") { vm.selectAllFiltered() }
                    Button("反选") { vm.invertSelection() }
                    Button("清空勾选") { vm.selectedHandles.removeAll() }
                } label: {
                    Label("选择", systemImage: "checklist")
                        .font(.system(size: 11.5, weight: .medium))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .background(StudioTheme.bgCard)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.borderSubtle, lineWidth: 1))
                }
                .menuStyle(.borderlessButton)
                .disabled(vm.filteredMedia.isEmpty)

                Button {
                    vm.downloadSelected()
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "square.and.arrow.down.fill")
                            .font(.system(size: 11))
                        Text(vm.selectedHandles.isEmpty ? "导入照片" : "导入 (\(vm.selectedHandles.count))")
                            .fontWeight(.bold)
                            .monospacedDigit()
                        if willBake && canImport {
                            Text("+套色")
                                .font(.system(size: 9.5, weight: .heavy))
                                .padding(.horizontal, 4)
                                .padding(.vertical, 1)
                                .background(Color.black.opacity(0.18))
                                .clipShape(Capsule())
                        }
                    }
                    .font(.system(size: 11.5))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 7)
                    .background {
                        if canImport {
                            RoundedRectangle(cornerRadius: 8)
                                .fill(StudioTheme.goldGradient)
                                .shadow(color: StudioTheme.nikonGold.opacity(0.26), radius: 8, y: 2)
                        } else {
                            RoundedRectangle(cornerRadius: 8)
                                .fill(StudioTheme.bgCardElevated)
                        }
                    }
                    .foregroundStyle(canImport ? .black : StudioTheme.textMuted)
                }
                .buttonStyle(.plain)
                .disabled(!canImport)
            }
        }
        .padding(.leading, 78)
        .padding(.trailing, 16)
        .frame(height: 52)
        .background(
            LinearGradient(
                colors: [
                    Color(red: 0.088, green: 0.096, blue: 0.120),
                    StudioTheme.bgPanel,
                ],
                startPoint: .top,
                endPoint: .bottom
            )
        )
    }

    // MARK: - 左侧连接与存储卡控制台
    private var studioSidebar: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                if let cameraName = vm.connectedCameraName {
                    connectedDeviceCard(name: cameraName)
                } else {
                    discoveryCard
                }

                if !vm.storages.isEmpty {
                    storageCardsSection
                }

                cloudColorCard
                exportSettingsCard
                statusCard
            }
            .padding(14)
        }
        .background(StudioTheme.bgPanel)
    }

    private func connectedDeviceCard(name: String) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("已连接相机", systemImage: "wifi")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(StudioTheme.accentEmerald)
                Spacer()
                Button("刷新") { vm.refreshMedia() }
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(StudioTheme.nikonGold)
                    .buttonStyle(.plain)
            }

            HStack(spacing: 10) {
                Image(systemName: "camera.fill")
                    .font(.system(size: 22))
                    .foregroundStyle(StudioTheme.nikonGold)
                    .frame(width: 38, height: 38)
                    .background(StudioTheme.nikonGold.opacity(0.14))
                    .clipShape(RoundedRectangle(cornerRadius: 9))

                VStack(alignment: .leading, spacing: 2) {
                    Text(name)
                        .font(.system(size: 14, weight: .bold))
                    if let host = vm.connectedHost {
                        Text(host)
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(StudioTheme.textSecondary)
                    }
                }
                Spacer()
            }

            Button {
                vm.disconnect()
            } label: {
                Text("断开连接")
                    .font(.system(size: 12, weight: .semibold))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                    .background(StudioTheme.accentDanger.opacity(0.16))
                    .foregroundStyle(StudioTheme.accentDanger)
                    .clipShape(RoundedRectangle(cornerRadius: 7))
            }
            .buttonStyle(.plain)
        }
        .studioCard()
    }

    private var discoveryCard: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("发现与连接")
                    .font(.system(size: 12, weight: .bold))
                Spacer()
                Button {
                    vm.startDiscovery()
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "arrow.clockwise")
                        Text(vm.isScanning ? "扫描中" : "扫描")
                    }
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(StudioTheme.nikonGold)
                }
                .buttonStyle(.plain)
                .disabled(vm.isScanning)
            }

            if vm.discoveredCameras.isEmpty {
                Text("未检测到 mDNS 相机服务，请确保已连接相机热点或同一 Wi-Fi。")
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textSecondary)
                    .padding(.vertical, 4)
            } else {
                VStack(spacing: 8) {
                    ForEach(vm.discoveredCameras) { cam in
                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Image(systemName: cam.isApFallback ? "wifi.router" : "camera.viewfinder")
                                    .foregroundStyle(StudioTheme.nikonGold)
                                Text(cam.name)
                                    .font(.system(size: 12, weight: .semibold))
                                    .lineLimit(1)
                                Spacer()
                                Text(cam.mode.rawValue)
                                    .font(.system(size: 10, weight: .medium))
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(Color.white.opacity(0.08))
                                    .clipShape(Capsule())
                            }

                            Text("\(cam.host):\(cam.port)")
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(StudioTheme.textSecondary)

                            HStack(spacing: 6) {
                                Button {
                                    vm.manualHost = cam.host
                                    vm.connect(to: cam.host, port: cam.port, pairFirst: false)
                                } label: {
                                    Text("直连传图")
                                        .font(.system(size: 11, weight: .bold))
                                        .frame(maxWidth: .infinity)
                                        .padding(.vertical, 5)
                                        .background(StudioTheme.nikonGold)
                                        .foregroundStyle(.black)
                                        .clipShape(RoundedRectangle(cornerRadius: 6))
                                }
                                .buttonStyle(.plain)

                                Button {
                                    vm.manualHost = cam.host
                                    vm.connect(to: cam.host, port: cam.port, pairFirst: true)
                                } label: {
                                    Text("首次配对")
                                        .font(.system(size: 11, weight: .medium))
                                        .padding(.horizontal, 10)
                                        .padding(.vertical, 5)
                                        .background(StudioTheme.bgCardElevated)
                                        .clipShape(RoundedRectangle(cornerRadius: 6))
                                }
                                .buttonStyle(.plain)
                            }
                        }
                        .padding(10)
                        .background(StudioTheme.bgPanel)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.borderSubtle, lineWidth: 1))
                    }
                }
            }

            Divider().overlay(StudioTheme.borderSubtle)

            DisclosureGroup("手动指定 IP 地址", isExpanded: $showManualConnect) {
                VStack(spacing: 8) {
                    TextField("192.168.1.1", text: $vm.manualHost)
                        .textFieldStyle(.plain)
                        .font(.system(size: 12, design: .monospaced))
                        .padding(8)
                        .background(StudioTheme.bgPanel)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                        .overlay(RoundedRectangle(cornerRadius: 6).stroke(StudioTheme.borderSubtle, lineWidth: 1))

                    HStack(spacing: 8) {
                        Button {
                            vm.connect(to: vm.manualHost, pairFirst: false)
                        } label: {
                            Text(vm.isConnecting ? "连接中..." : "直连")
                                .font(.system(size: 11, weight: .bold))
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 6)
                                .background(StudioTheme.nikonGold)
                                .foregroundStyle(.black)
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                        .buttonStyle(.plain)
                        .disabled(vm.isConnecting)

                        Button {
                            vm.connect(to: vm.manualHost, pairFirst: true)
                        } label: {
                            Text("首次配对")
                                .font(.system(size: 11, weight: .medium))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(StudioTheme.bgCardElevated)
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                        .buttonStyle(.plain)
                        .disabled(vm.isConnecting)
                    }
                }
                .padding(.top, 6)
            }
            .font(.system(size: 11, weight: .medium))
            .foregroundStyle(StudioTheme.textSecondary)
        }
        .studioCard()
    }

    private var storageCardsSection: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text("相机存储卡")
                .font(.system(size: 12, weight: .bold))

            ForEach(vm.storages) { slot in
                let active = slot.storageId == vm.selectedStorageId
                Button {
                    vm.selectedStorageId = slot.storageId
                    Task { try? await vm.loadMedia(storageId: slot.storageId) }
                } label: {
                    VStack(alignment: .leading, spacing: 6) {
                        HStack {
                            Image(systemName: "sdcard.fill")
                                .foregroundStyle(active ? StudioTheme.nikonGold : StudioTheme.textSecondary)
                            Text(slot.description)
                                .font(.system(size: 12, weight: .semibold))
                                .lineLimit(1)
                            Spacer()
                            if active {
                                Text("当前")
                                    .font(.system(size: 10, weight: .bold))
                                    .foregroundStyle(StudioTheme.nikonGold)
                            }
                        }

                        GeometryReader { geo in
                            ZStack(alignment: .leading) {
                                Capsule().fill(Color.white.opacity(0.08))
                                Capsule()
                                    .fill(active ? StudioTheme.nikonGold : StudioTheme.textSecondary)
                                    .frame(width: geo.size.width * slot.usedFraction)
                            }
                        }
                        .frame(height: 5)

                        HStack {
                            Text("可用 \(ByteCountFormatter.string(fromByteCount: Int64(slot.freeSpaceBytes), countStyle: .file))")
                            Spacer()
                            Text("共 \(ByteCountFormatter.string(fromByteCount: Int64(slot.maxCapacityBytes), countStyle: .file))")
                        }
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(StudioTheme.textSecondary)
                    }
                    .padding(10)
                    .background(active ? StudioTheme.bgCardElevated : StudioTheme.bgPanel)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .overlay(
                        RoundedRectangle(cornerRadius: 8)
                            .stroke(active ? StudioTheme.nikonGold.opacity(0.6) : StudioTheme.borderSubtle, lineWidth: 1)
                    )
                }
                .buttonStyle(.plain)
            }
        }
        .studioCard()
    }

    private var exportSettingsCard: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("本地导出目录")
                    .font(.system(size: 12, weight: .bold))
                Spacer()
                Button("打开") { vm.openExportFolderInFinder() }
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.nikonGold)
                    .buttonStyle(.plain)
            }

            Text(vm.exportDirectory.path)
                .font(.system(size: 10, design: .monospaced))
                .foregroundStyle(StudioTheme.textSecondary)
                .lineLimit(2)

            Button {
                vm.chooseExportDirectory()
            } label: {
                Text("更改存储位置...")
                    .font(.system(size: 11, weight: .medium))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 6)
                    .background(StudioTheme.bgCardElevated)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            }
            .buttonStyle(.plain)
        }
        .studioCard()
    }

    private var cloudColorCard: some View {
        let swatch = vm.selectedColorPreset.swatchColors

        return VStack(alignment: .leading, spacing: 9) {
            HStack {
                Label("云创色彩 / 机身校准", systemImage: "paintpalette.fill")
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(StudioTheme.nikonGold)
                Spacer()
                if vm.selectedColorPreset.cubeDimension >= 2 {
                    Text("\(Int((vm.lutIntensity * 100).rounded()))%")
                        .font(.system(size: 10, weight: .bold, design: .monospaced))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(StudioTheme.nikonGold.opacity(0.18))
                        .foregroundStyle(StudioTheme.nikonGold)
                        .clipShape(Capsule())
                }
            }

            HStack(spacing: 7) {
                Circle()
                    .fill(
                        LinearGradient(
                            colors: [swatch.0, swatch.1],
                            startPoint: .bottomLeading,
                            endPoint: .topTrailing
                        )
                    )
                    .frame(width: 12, height: 12)
                    .overlay(Circle().stroke(Color.white.opacity(0.28), lineWidth: 0.7))
                Text(vm.selectedColorPreset.name)
                    .font(.system(size: 11.5, weight: .semibold))
                    .lineLimit(1)
                Spacer()
                if vm.localRecipes.count > 0 {
                    Text("\(vm.localRecipes.count) 配方")
                        .font(.system(size: 9.5, weight: .semibold, design: .monospaced))
                        .foregroundStyle(StudioTheme.textMuted)
                }
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .background(StudioTheme.bgPanel)
            .clipShape(RoundedRectangle(cornerRadius: 7))
            .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.borderSubtle, lineWidth: 1))

            HStack(spacing: 6) {
                Button {
                    vm.openPictureControlManager()
                } label: {
                    Label("机身 C1–C9", systemImage: "camera.filters")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6.5)
                        .background(StudioTheme.bgCardElevated)
                        .clipShape(RoundedRectangle(cornerRadius: 7))
                        .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.borderHighlight, lineWidth: 0.7))
                }
                .buttonStyle(.plain)

                Button {
                    vm.importCubeLut(openAdobeFolder: vm.hasAdobeFilmLuts)
                } label: {
                    Label(vm.hasAdobeFilmLuts ? "电影 .cube" : "导入 .cube", systemImage: "cube.transparent")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 6.5)
                        .background(StudioTheme.bgCardElevated)
                        .clipShape(RoundedRectangle(cornerRadius: 7))
                        .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.borderHighlight, lineWidth: 0.7))
                }
                .buttonStyle(.plain)
                .help(vm.hasAdobeFilmLuts ? "直接打开本机 Adobe Photoshop 3DLUTs 电影胶片目录" : "导入自定义 .cube 3D LUT 文件")
            }

            Text("内置云创库支持 Wi-Fi 写机；软件 3D LUT 实时预览并可导出套色 JPG。")
                .font(.system(size: 10))
                .foregroundStyle(StudioTheme.textMuted)
                .fixedSize(horizontal: false, vertical: true)
        }
        .studioCard()
    }

    private var statusCard: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text("运行日志")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(StudioTheme.textSecondary)

            Text(vm.statusMessage)
                .font(.system(size: 11))
                .foregroundStyle(StudioTheme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)

            if let pin = vm.pairingPinHint {
                Text("配对校验码: \(pin)")
                    .font(.system(size: 11, weight: .bold, design: .monospaced))
                    .foregroundStyle(StudioTheme.accentAmber)
            }

            if let err = vm.errorMessage {
                Text(err)
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.accentDanger)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .studioCard()
    }

    // MARK: - 中央照片图床 (Contact Sheet)
    private var contactSheetStage: some View {
        ZStack(alignment: .bottom) {
            if vm.connectedCameraName == nil && vm.allMedia.isEmpty {
                onboardingView
            } else if vm.filteredMedia.isEmpty {
                VStack(spacing: 12) {
                    ZStack {
                        Circle()
                            .fill(StudioTheme.bgCard)
                            .frame(width: 68, height: 68)
                        Image(systemName: "photo.on.rectangle.angled")
                            .font(.system(size: 28))
                            .foregroundStyle(StudioTheme.textMuted)
                    }
                    Text("当前筛选条件下没有照片")
                        .font(.system(size: 14, weight: .semibold))
                    Text("尝试切换顶部的「全部 / NEF / JPG / 视频」筛选")
                        .font(.system(size: 12))
                        .foregroundStyle(StudioTheme.textSecondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                VStack(spacing: 0) {
                    contactSheetSubBar
                    Divider().overlay(StudioTheme.borderSubtle)

                    ScrollView {
                        LazyVGrid(columns: gridColumns, spacing: 14) {
                            ForEach(vm.filteredMedia) { item in
                                ContactSheetCard(
                                    item: item,
                                    image: vm.thumbnailCache[item.handle],
                                    isThumbFailed: vm.failedThumbnailHandles.contains(item.handle),
                                    isFocused: vm.activeItem?.handle == item.handle,
                                    isSelected: vm.selectedHandles.contains(item.handle),
                                    isExported: vm.exportedHandles.contains(item.handle),
                                    onToggleSelect: { vm.toggleSelection(for: item.handle) },
                                    onInspect: { vm.inspectPhoto(item) },
                                    onOpenLightbox: { vm.inspectPhoto(item, openLightbox: true) }
                                )
                                .onAppear {
                                    vm.enqueueThumbnailIfNeeded(for: item)
                                }
                            }
                        }
                        .padding(16)
                        .padding(.bottom, vm.downloadState == nil ? 16 : 86)
                    }
                }
            }

            if let dl = vm.downloadState {
                transferProgressHud(dl)
                    .padding(16)
                    .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .background(StudioTheme.bgCanvas)
    }

    private var contactSheetSubBar: some View {
        let swatch = vm.selectedColorPreset.swatchColors

        return HStack(spacing: 10) {
            HStack(spacing: 6) {
                Text("\(vm.filteredMedia.count) 张照片")
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .monospacedDigit()
                if !vm.selectedHandles.isEmpty {
                    Text("· 已选 \(vm.selectedHandles.count)")
                        .font(.system(size: 11, weight: .bold, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(StudioTheme.nikonGold)
                    Button("取消勾选") {
                        vm.selectedHandles.removeAll()
                    }
                    .font(.system(size: 10.5, weight: .medium))
                    .foregroundStyle(StudioTheme.textSecondary)
                    .buttonStyle(.plain)
                }
            }

            Spacer()

            if vm.selectedColorPreset.cubeDimension >= 2 {
                HStack(spacing: 5) {
                    Circle()
                        .fill(LinearGradient(colors: [swatch.0, swatch.1], startPoint: .bottomLeading, endPoint: .topTrailing))
                        .frame(width: 9, height: 9)
                    Text("当前调色：\(vm.selectedColorPreset.name) \(Int((vm.lutIntensity * 100).rounded()))%")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(StudioTheme.textPrimary.opacity(0.88))
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(StudioTheme.bgCard)
                .clipShape(Capsule())
                .overlay(Capsule().stroke(StudioTheme.nikonGold.opacity(0.35), lineWidth: 1))
            }

            Text("单击看图 · 双击全屏 · ← → 切图")
                .font(.system(size: 10.5))
                .foregroundStyle(StudioTheme.textMuted)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 7)
        .background(StudioTheme.bgPanel.opacity(0.65))
    }

    private var onboardingView: some View {
        ZStack {
            // 暗房微弱聚光环境光晕
            RadialGradient(
                colors: [
                    StudioTheme.nikonGold.opacity(0.08),
                    Color.clear,
                ],
                center: .center,
                startRadius: 10,
                endRadius: 340
            )
            .ignoresSafeArea()

            VStack(spacing: 24) {
                ZStack {
                    Circle()
                        .stroke(StudioTheme.nikonGold.opacity(0.12), lineWidth: 1)
                        .frame(width: 118, height: 118)
                    Circle()
                        .stroke(StudioTheme.nikonGold.opacity(0.24), style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
                        .frame(width: 96, height: 96)
                    Circle()
                        .fill(StudioTheme.nikonGold.opacity(0.12))
                        .frame(width: 76, height: 76)
                    Image(systemName: "camera.aperture")
                        .font(.system(size: 34, weight: .semibold))
                        .foregroundStyle(StudioTheme.goldGradient)
                        .shadow(color: StudioTheme.nikonGold.opacity(0.35), radius: 12)
                }

                VStack(spacing: 7) {
                    Text("Nikon Transfer Studio")
                        .font(.system(size: 22, weight: .heavy, design: .rounded))
                        .tracking(0.5)
                    Text("Retina 1:1 对焦快览 · 极速流式传图 · 实时 3D LUT 与 Z7 II 云创校准")
                        .font(.system(size: 12.5))
                        .foregroundStyle(StudioTheme.textSecondary)
                }

                HStack(spacing: 12) {
                    stepBadge(num: "01", icon: "wifi", title: "开启相机 Wi-Fi", desc: "网络菜单 → 连接至智能设备")
                    stepBadge(num: "02", icon: "network", title: "接入同一网络", desc: "Mac 连相机热点或同路由器")
                    stepBadge(num: "03", icon: "bolt.horizontal.fill", title: "一键秒连传图", desc: "首次配对一次，后续自动直连")
                }
                .frame(maxWidth: 640)

                HStack(spacing: 10) {
                    Button {
                        vm.connect(to: vm.manualHost, pairFirst: false)
                    } label: {
                        HStack(spacing: 6) {
                            Image(systemName: "bolt.fill")
                            Text("直连相机 (\(vm.manualHost))")
                        }
                        .font(.system(size: 12.5, weight: .bold))
                        .padding(.horizontal, 18)
                        .padding(.vertical, 10)
                        .background(StudioTheme.goldGradient)
                        .foregroundStyle(.black)
                        .clipShape(RoundedRectangle(cornerRadius: 9))
                        .shadow(color: StudioTheme.nikonGold.opacity(0.25), radius: 10, y: 3)
                    }
                    .buttonStyle(.plain)
                    .disabled(vm.isConnecting)

                    Button {
                        vm.startDiscovery()
                    } label: {
                        Label(vm.isScanning ? "正在搜索..." : "重新扫描", systemImage: "arrow.clockwise")
                            .font(.system(size: 12.5, weight: .medium))
                            .padding(.horizontal, 15)
                            .padding(.vertical, 10)
                            .background(StudioTheme.bgCard)
                            .clipShape(RoundedRectangle(cornerRadius: 9))
                            .overlay(RoundedRectangle(cornerRadius: 9).stroke(StudioTheme.borderHighlight, lineWidth: 1))
                    }
                    .buttonStyle(.plain)

                    Button {
                        vm.openPictureControlManager()
                    } label: {
                        Label("云创配方库 (\(vm.localRecipes.count))", systemImage: "camera.filters")
                            .font(.system(size: 12.5, weight: .medium))
                            .padding(.horizontal, 15)
                            .padding(.vertical, 10)
                            .background(StudioTheme.bgCard)
                            .clipShape(RoundedRectangle(cornerRadius: 9))
                            .overlay(RoundedRectangle(cornerRadius: 9).stroke(StudioTheme.borderSubtle, lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(32)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func stepBadge(num: String, icon: String, title: String, desc: String) -> some View {
        VStack(alignment: .leading, spacing: 7) {
            HStack {
                Text(num)
                    .font(.system(size: 10.5, weight: .black, design: .monospaced))
                    .foregroundStyle(StudioTheme.nikonGold)
                Spacer()
                Image(systemName: icon)
                    .font(.system(size: 11))
                    .foregroundStyle(StudioTheme.textMuted)
            }
            Text(title)
                .font(.system(size: 13, weight: .bold))
            Text(desc)
                .font(.system(size: 11))
                .foregroundStyle(StudioTheme.textSecondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(StudioTheme.bgPanel.opacity(0.92))
        .clipShape(RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .stroke(
                    LinearGradient(
                        colors: [StudioTheme.borderHighlight, StudioTheme.borderSubtle],
                        startPoint: .top,
                        endPoint: .bottom
                    ),
                    lineWidth: 1
                )
        )
    }

    private func transferProgressHud(_ dl: DownloadState) -> some View {
        let ratio = dl.totalBytes > 0 ? Double(dl.bytesDone) / Double(dl.totalBytes) : 0
        let speedMB = dl.bytesPerSecond / (1024 * 1024)

        return HStack(spacing: 16) {
            VStack(alignment: .leading, spacing: 6) {
                HStack {
                    Text("[\(dl.currentIndex)/\(dl.totalCount)] \(dl.filename)")
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    Spacer()
                    Text(String(format: "%.1f MB/s · %.0f%%", speedMB, ratio * 100))
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(StudioTheme.nikonGold)
                }

                GeometryReader { geo in
                    ZStack(alignment: .leading) {
                        Capsule().fill(Color.white.opacity(0.1))
                        Capsule()
                            .fill(StudioTheme.nikonGold)
                            .frame(width: geo.size.width * min(max(ratio, 0), 1))
                    }
                }
                .frame(height: 6)
            }

            Button {
                vm.cancelDownload()
            } label: {
                Text("取消")
                    .font(.system(size: 11, weight: .semibold))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(StudioTheme.accentDanger.opacity(0.2))
                    .foregroundStyle(StudioTheme.accentDanger)
                    .clipShape(RoundedRectangle(cornerRadius: 7))
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .background(.ultraThinMaterial)
        .background(StudioTheme.bgCard.opacity(0.92))
        .clipShape(RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(StudioTheme.borderStrong, lineWidth: 1))
        .shadow(color: .black.opacity(0.45), radius: 18, y: 8)
        .frame(maxWidth: 560)
    }

    // MARK: - 右侧自由缩放对焦检视面板
    private var loupeInspector: some View {
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Text("大图检视")
                    .font(.system(size: 12, weight: .bold))
                if let px = vm.activePreviewPixelSize {
                    Text("\(Int(px.width))×\(Int(px.height))")
                        .font(.system(size: 10, design: .monospaced))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.white.opacity(0.08))
                        .foregroundStyle(StudioTheme.textSecondary)
                        .clipShape(Capsule())
                }
                Spacer()
                if vm.activePreviewImage != nil {
                    Button {
                        vm.isLightboxOpen = true
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: "arrow.up.left.and.arrow.down.right")
                            Text("全屏看图")
                        }
                        .font(.system(size: 11, weight: .semibold))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(StudioTheme.nikonGold)
                        .foregroundStyle(.black)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(StudioTheme.bgPanel)

            Divider().overlay(StudioTheme.borderSubtle)

            ZoomableLoupeCanvas(
                image: vm.activeDisplayImage,
                pixelSize: vm.activePreviewPixelSize,
                isLoading: vm.isLoadingPreview,
                emptyTitle: "单击照片预览 · 双击全屏放大",
                emptySubtitle: "支持触控板捏合、滑块、1:1 对焦检查与拖动平移"
            )

            Divider().overlay(StudioTheme.borderSubtle)
            colorPresetBar(compact: false)
            Divider().overlay(StudioTheme.borderSubtle)

            if let item = vm.activeItem {
                let willBake = vm.bakePresetOnExport && vm.selectedColorPreset.cubeDimension >= 2 && vm.lutIntensity > 0.01
                VStack(alignment: .leading, spacing: 9) {
                    HStack(spacing: 6) {
                        Text(item.filename)
                            .font(.system(size: 12.5, weight: .bold, design: .monospaced))
                            .lineLimit(1)
                        Text(item.kind.rawValue)
                            .font(.system(size: 9.5, weight: .heavy))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(item.kind.badgeColor.opacity(0.18))
                            .foregroundStyle(item.kind.badgeColor)
                            .clipShape(Capsule())
                        Spacer()
                        Text(
                            item.sizeBytes > 0
                                ? ByteCountFormatter.string(fromByteCount: Int64(item.sizeBytes), countStyle: .file)
                                : "..."
                        )
                        .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                        .foregroundStyle(StudioTheme.textSecondary)
                    }

                    if let captured = item.capturedAtText {
                        HStack(spacing: 5) {
                            Image(systemName: "clock")
                                .font(.system(size: 9.5))
                                .foregroundStyle(StudioTheme.textMuted)
                            Text(captured)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(StudioTheme.textSecondary)
                        }
                    }

                    HStack(spacing: 8) {
                        let selected = vm.selectedHandles.contains(item.handle)
                        Button {
                            vm.toggleSelection(for: item.handle)
                        } label: {
                            Label(selected ? "已勾选" : "勾选待导", systemImage: selected ? "checkmark.circle.fill" : "plus.circle")
                                .font(.system(size: 11.5, weight: .semibold))
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 7.5)
                                .background(selected ? StudioTheme.nikonGold.opacity(0.16) : StudioTheme.bgCardElevated)
                                .foregroundStyle(selected ? StudioTheme.nikonGold : StudioTheme.textPrimary)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 8)
                                        .stroke(selected ? StudioTheme.nikonGold.opacity(0.45) : StudioTheme.borderSubtle, lineWidth: 1)
                                )
                        }
                        .buttonStyle(.plain)

                        Button {
                            vm.downloadSingle(item)
                        } label: {
                            Label(willBake ? "导出 + 套色" : "直接导出", systemImage: "arrow.down.circle.fill")
                                .font(.system(size: 11.5, weight: .bold))
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 7.5)
                                .background(StudioTheme.goldGradient)
                                .foregroundStyle(.black)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                        }
                        .buttonStyle(.plain)
                        .disabled(vm.downloadState != nil)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 11)
                .background(StudioTheme.bgPanel)
            }
        }
        .background(StudioTheme.bgPanel)
    }

    // MARK: - 全屏自由缩放看图浮层 (Lightbox)
    private var lightboxOverlay: some View {
        VStack(spacing: 0) {
            HStack(spacing: 14) {
                Button {
                    vm.isLightboxOpen = false
                } label: {
                    HStack(spacing: 5) {
                        Image(systemName: "xmark")
                        Text("返回图床 (Esc)")
                    }
                    .font(.system(size: 12, weight: .semibold))
                    .padding(.horizontal, 12)
                    .padding(.vertical, 6)
                    .background(StudioTheme.bgCardElevated)
                    .clipShape(RoundedRectangle(cornerRadius: 7))
                }
                .buttonStyle(.plain)
                .keyboardShortcut(.cancelAction)

                if let item = vm.activeItem {
                    Text(item.filename)
                        .font(.system(size: 13, weight: .bold, design: .monospaced))
                    if let px = vm.activePreviewPixelSize {
                        Text("\(Int(px.width)) × \(Int(px.height)) px")
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(StudioTheme.textSecondary)
                    }
                }

                Spacer()

                HStack(spacing: 8) {
                    Button {
                        vm.stepActivePhoto(delta: -1)
                    } label: {
                        Image(systemName: "chevron.left")
                            .padding(7)
                            .background(StudioTheme.bgCard)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .keyboardShortcut(.leftArrow, modifiers: [])

                    Button {
                        vm.stepActivePhoto(delta: 1)
                    } label: {
                        Image(systemName: "chevron.right")
                            .padding(7)
                            .background(StudioTheme.bgCard)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .keyboardShortcut(.rightArrow, modifiers: [])
                }

                if let item = vm.activeItem {
                    let selected = vm.selectedHandles.contains(item.handle)
                    Button {
                        vm.toggleSelection(for: item.handle)
                    } label: {
                        Label(selected ? "已勾选" : "勾选", systemImage: selected ? "checkmark.circle.fill" : "circle")
                            .font(.system(size: 12, weight: .medium))
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(StudioTheme.bgCardElevated)
                            .clipShape(RoundedRectangle(cornerRadius: 7))
                    }
                    .buttonStyle(.plain)

                    Button {
                        vm.downloadSingle(item)
                    } label: {
                        Label("导出原图", systemImage: "square.and.arrow.down.fill")
                            .font(.system(size: 12, weight: .bold))
                            .padding(.horizontal, 14)
                            .padding(.vertical, 6)
                            .background(StudioTheme.nikonGold)
                            .foregroundStyle(.black)
                            .clipShape(RoundedRectangle(cornerRadius: 7))
                    }
                    .buttonStyle(.plain)
                    .disabled(vm.downloadState != nil)
                }
            }
            .padding(.leading, 78)
            .padding(.trailing, 16)
            .frame(height: 52)
            .background(StudioTheme.bgPanel)

            Divider().overlay(StudioTheme.borderSubtle)
            colorPresetBar(compact: true)
            Divider().overlay(StudioTheme.borderSubtle)

            ZoomableLoupeCanvas(
                image: vm.activeDisplayImage,
                pixelSize: vm.activePreviewPixelSize,
                isLoading: vm.isLoadingPreview,
                emptyTitle: "正在读取照片...",
                emptySubtitle: "支持双指捏合 / 滑块缩放 / 1:1 像素核对对焦 / 拖拽平移"
            )
        }
        .background(StudioTheme.bgMatteBlack)
    }

    // MARK: - 云创风 3D LUT 调色栏（右侧检视与全屏共用）
    private func colorPresetBar(compact: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Label("云创风滤镜", systemImage: "wand.and.stars")
                    .font(.system(size: 11, weight: .bold))
                    .foregroundStyle(StudioTheme.nikonGold)

                if vm.selectedColorPreset.cubeDimension >= 2 {
                    Button {
                        vm.isShowingOriginal.toggle()
                    } label: {
                        Text(vm.isShowingOriginal ? "正在看原图" : "原图对比")
                            .font(.system(size: 10, weight: .semibold))
                            .padding(.horizontal, 8)
                            .padding(.vertical, 3)
                            .background(vm.isShowingOriginal ? StudioTheme.accentAmber.opacity(0.25) : StudioTheme.bgCardElevated)
                            .foregroundStyle(vm.isShowingOriginal ? StudioTheme.accentAmber : StudioTheme.textSecondary)
                            .clipShape(Capsule())
                    }
                    .buttonStyle(.plain)
                }

                Spacer()

                Button {
                    vm.openPictureControlManager()
                } label: {
                    Label("写入机身", systemImage: "arrow.up.to.line.compact")
                        .font(.system(size: 10, weight: .semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(StudioTheme.bgCardElevated)
                        .clipShape(Capsule())
                }
                .buttonStyle(.plain)

                Menu {
                    Button("从文件选择 .cube...") { vm.importCubeLut() }
                    if vm.hasAdobeFilmLuts {
                        Button("打开本机电影胶片库 (Kodak 2383 / Fuji Eterna)...") {
                            vm.importCubeLut(openAdobeFolder: true)
                        }
                    }
                } label: {
                    Label(".cube", systemImage: "plus")
                        .font(.system(size: 10, weight: .semibold))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 3)
                        .background(StudioTheme.bgCardElevated)
                        .clipShape(Capsule())
                }
                .menuStyle(.borderlessButton)
                .fixedSize()
            }

            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    ForEach(vm.colorPresets) { preset in
                        let selected = vm.selectedColorPreset.id == preset.id
                        let swatch = preset.swatchColors
                        Button {
                            withAnimation(.easeInOut(duration: 0.14)) {
                                vm.selectColorPreset(preset)
                            }
                        } label: {
                            HStack(spacing: 6) {
                                Circle()
                                    .fill(
                                        LinearGradient(
                                            colors: [swatch.0, swatch.1],
                                            startPoint: .bottomLeading,
                                            endPoint: .topTrailing
                                        )
                                    )
                                    .frame(width: 10, height: 10)
                                    .overlay(
                                        Circle().stroke(selected ? Color.black.opacity(0.35) : Color.white.opacity(0.3), lineWidth: 0.7)
                                    )
                                Text(preset.name)
                                    .font(.system(size: 11, weight: selected ? .bold : .medium))
                            }
                            .padding(.horizontal, 9)
                            .padding(.vertical, 5)
                            .background {
                                if selected {
                                    RoundedRectangle(cornerRadius: 7)
                                        .fill(StudioTheme.goldGradient)
                                } else {
                                    RoundedRectangle(cornerRadius: 7)
                                        .fill(StudioTheme.bgCard)
                                }
                            }
                            .foregroundStyle(selected ? .black : StudioTheme.textPrimary)
                            .overlay(
                                RoundedRectangle(cornerRadius: 7)
                                    .stroke(selected ? Color.clear : StudioTheme.borderSubtle, lineWidth: 1)
                            )
                        }
                        .buttonStyle(.plain)
                        .help(preset.subtitle)
                    }
                }
            }

            if vm.selectedColorPreset.cubeDimension >= 2 {
                HStack(spacing: 10) {
                    Text("强度")
                        .font(.system(size: 10))
                        .foregroundStyle(StudioTheme.textSecondary)

                    Slider(
                        value: Binding(
                            get: { vm.lutIntensity },
                            set: { vm.updateLutIntensity($0) }
                        ),
                        in: 0.0...1.0
                    )
                    .tint(StudioTheme.nikonGold)
                    .frame(maxWidth: compact ? 180 : .infinity)

                    Text("\(Int((vm.lutIntensity * 100).rounded()))%")
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(StudioTheme.textSecondary)
                        .frame(width: 34, alignment: .trailing)

                    if compact {
                        Toggle("导出时同步生成套色 JPG", isOn: $vm.bakePresetOnExport)
                            .toggleStyle(.checkbox)
                            .font(.system(size: 10))
                            .foregroundStyle(StudioTheme.textSecondary)
                    }
                }

                if !compact {
                    Toggle("导出时同步生成套色 JPG", isOn: $vm.bakePresetOnExport)
                        .toggleStyle(.checkbox)
                        .font(.system(size: 11))
                        .foregroundStyle(StudioTheme.textSecondary)
                }
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 9)
        .background(StudioTheme.bgPanel)
    }

    // MARK: - Z7 II 机身 C1–C9 优化校准与云创配方库管理弹窗
    private var pictureControlSheet: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 3) {
                    Text("尼康 Z7 II 云创配方库与机身优化校准 (C1–C9)")
                        .font(.system(size: 15, weight: .bold))
                    Text("已内置浏览 ~/Pictures/NikonRecipes（\(vm.localRecipes.count) 款创作者/胶片配方）并通过 Wi-Fi 写入 C1–C9")
                        .font(.system(size: 11))
                        .foregroundStyle(StudioTheme.textSecondary)
                }
                Spacer()
                Button {
                    vm.isPcSheetOpen = false
                } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 18))
                        .foregroundStyle(StudioTheme.textSecondary)
                }
                .buttonStyle(.plain)
            }

            Divider().overlay(StudioTheme.borderSubtle)

            HStack(alignment: .top, spacing: 14) {
                // 左侧：云创 / 胶片配方库浏览器
                VStack(alignment: .leading, spacing: 8) {
                    HStack {
                        Label("云创配方库 (\(vm.localRecipes.count))", systemImage: "tray.full.fill")
                            .font(.system(size: 12, weight: .bold))
                            .foregroundStyle(StudioTheme.nikonGold)
                        Spacer()
                        Button("换目录") { vm.chooseRecipeLibraryDirectory() }
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(StudioTheme.textSecondary)
                            .buttonStyle(.plain)
                        Button("刷新") { vm.reloadLocalRecipeLibrary() }
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(StudioTheme.nikonGold)
                            .buttonStyle(.plain)
                    }

                    HStack(spacing: 6) {
                        Image(systemName: "magnifyingglass")
                            .font(.system(size: 11))
                            .foregroundStyle(StudioTheme.textMuted)
                        TextField("搜索 Cine / Kodak / Fuji / BW...", text: $vm.recipeSearchText)
                            .textFieldStyle(.plain)
                            .font(.system(size: 11))
                        if !vm.recipeSearchText.isEmpty {
                            Button {
                                vm.recipeSearchText = ""
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(StudioTheme.textMuted)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 6)
                    .background(StudioTheme.bgCard)
                    .clipShape(RoundedRectangle(cornerRadius: 7))
                    .overlay(RoundedRectangle(cornerRadius: 7).stroke(StudioTheme.borderSubtle, lineWidth: 1))

                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 5) {
                            ForEach(vm.recipeCategories, id: \.self) { cat in
                                let active = vm.selectedRecipeCategory == cat
                                Button {
                                    vm.selectedRecipeCategory = cat
                                } label: {
                                    Text(cat)
                                        .font(.system(size: 10, weight: active ? .bold : .medium))
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 4)
                                        .background(active ? StudioTheme.nikonGold : StudioTheme.bgCard)
                                        .foregroundStyle(active ? .black : StudioTheme.textSecondary)
                                        .clipShape(Capsule())
                                }
                                .buttonStyle(.plain)
                            }
                        }
                    }

                    if vm.filteredLocalRecipes.isEmpty {
                        VStack(spacing: 6) {
                            Text("未找到匹配的 .NP3 / .NCP 配方")
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(StudioTheme.textSecondary)
                            Text("当前目录：\(vm.recipeLibraryDir.path)")
                                .font(.system(size: 10, design: .monospaced))
                                .foregroundStyle(StudioTheme.textMuted)
                                .multilineTextAlignment(.center)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .background(StudioTheme.bgCard)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    } else {
                        ScrollView {
                            LazyVStack(spacing: 5) {
                                ForEach(vm.filteredLocalRecipes) { item in
                                    let selected = vm.selectedLocalRecipeId == item.id
                                    Button {
                                        vm.selectLocalRecipe(item)
                                    } label: {
                                        HStack(spacing: 8) {
                                            VStack(alignment: .leading, spacing: 2) {
                                                Text(item.displayName)
                                                    .font(.system(size: 11, weight: .semibold))
                                                    .foregroundStyle(StudioTheme.textPrimary)
                                                    .lineLimit(1)
                                                HStack(spacing: 5) {
                                                    Text(item.category)
                                                        .font(.system(size: 9))
                                                        .foregroundStyle(StudioTheme.nikonGold)
                                                    if let sub = item.subfolder {
                                                        Text("· \(sub)")
                                                            .font(.system(size: 9))
                                                            .foregroundStyle(StudioTheme.textMuted)
                                                            .lineLimit(1)
                                                    }
                                                }
                                            }
                                            Spacer()
                                            Text(item.fileExtension)
                                                .font(.system(size: 9, weight: .bold, design: .monospaced))
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 2)
                                                .background(Color.white.opacity(0.06))
                                                .foregroundStyle(StudioTheme.textSecondary)
                                                .clipShape(RoundedRectangle(cornerRadius: 4))
                                        }
                                        .padding(.horizontal, 9)
                                        .padding(.vertical, 7)
                                        .background(selected ? StudioTheme.bgCardElevated : StudioTheme.bgCard)
                                        .clipShape(RoundedRectangle(cornerRadius: 7))
                                        .overlay(
                                            RoundedRectangle(cornerRadius: 7)
                                                .stroke(selected ? StudioTheme.nikonGold : StudioTheme.borderSubtle, lineWidth: selected ? 1.5 : 1)
                                        )
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(.vertical, 2)
                        }
                    }
                }
                .frame(width: 310)
                .frame(maxHeight: .infinity)

                Divider().overlay(StudioTheme.borderSubtle)

                // 右侧：相机 C1–C9 槽位管理与写入控制
                ScrollView {
                    VStack(alignment: .leading, spacing: 11) {
                        HStack(spacing: 8) {
                            Button {
                                vm.refreshPictureControlSlots()
                            } label: {
                                Label("读取机身 C1–C9", systemImage: "arrow.clockwise")
                                    .font(.system(size: 11, weight: .bold))
                                    .padding(.horizontal, 11)
                                    .padding(.vertical, 6)
                                    .background(StudioTheme.nikonGold)
                                    .foregroundStyle(.black)
                                    .clipShape(RoundedRectangle(cornerRadius: 7))
                            }
                            .buttonStyle(.plain)
                            .disabled(vm.isPcBusy || vm.connectedCameraName == nil)

                            Button {
                                vm.importNp3File()
                            } label: {
                                Label("手动选 .NP3/.NCP", systemImage: "doc.badge.plus")
                                    .font(.system(size: 11, weight: .medium))
                                    .padding(.horizontal, 11)
                                    .padding(.vertical, 6)
                                    .background(StudioTheme.bgCardElevated)
                                    .clipShape(RoundedRectangle(cornerRadius: 7))
                            }
                            .buttonStyle(.plain)

                            Spacer()

                            if vm.isPcBusy {
                                ProgressView().controlSize(.small)
                            }
                        }

                        Text(vm.pcStatusMessage)
                            .font(.system(size: 11))
                            .foregroundStyle(StudioTheme.textSecondary)
                            .fixedSize(horizontal: false, vertical: true)

                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 150), spacing: 7)], spacing: 7) {
                            ForEach(vm.pcSlots) { slot in
                                let isSelected = vm.selectedPcSlotIndex == slot.slotIndex
                                Button {
                                    vm.selectedPcSlotIndex = slot.slotIndex
                                } label: {
                                    VStack(alignment: .leading, spacing: 5) {
                                        HStack(spacing: 5) {
                                            Circle()
                                                .fill(slot.isEmpty ? StudioTheme.textMuted.opacity(0.35) : StudioTheme.accentEmerald)
                                                .frame(width: 6, height: 6)
                                                .shadow(color: slot.isEmpty ? .clear : StudioTheme.accentEmerald.opacity(0.6), radius: 4)
                                            Text("C\(slot.slotIndex)")
                                                .font(.system(size: 12, weight: .black, design: .monospaced))
                                                .foregroundStyle(isSelected ? StudioTheme.nikonGold : StudioTheme.textPrimary)
                                            Spacer()
                                            if slot.hasCustomCurve {
                                                Image(systemName: "waveform.path.ecg")
                                                    .font(.system(size: 9.5, weight: .bold))
                                                    .foregroundStyle(StudioTheme.nikonGold)
                                            }
                                            Text(slot.isEmpty ? "空" : "已占")
                                                .font(.system(size: 9, weight: .bold))
                                                .padding(.horizontal, 5)
                                                .padding(.vertical, 1.5)
                                                .background(slot.isEmpty ? Color.white.opacity(0.05) : StudioTheme.accentEmerald.opacity(0.16))
                                                .foregroundStyle(slot.isEmpty ? StudioTheme.textMuted : StudioTheme.accentEmerald)
                                                .clipShape(Capsule())
                                        }

                                        Text(slot.name)
                                            .font(.system(size: 11, weight: .semibold))
                                            .lineLimit(1)
                                            .foregroundStyle(slot.isEmpty ? StudioTheme.textMuted : StudioTheme.textPrimary)
                                    }
                                    .padding(9)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(isSelected ? StudioTheme.bgCardElevated : StudioTheme.bgCard)
                                    .clipShape(RoundedRectangle(cornerRadius: 9))
                                    .overlay(
                                        RoundedRectangle(cornerRadius: 9)
                                            .stroke(isSelected ? StudioTheme.nikonGold : StudioTheme.borderSubtle, lineWidth: isSelected ? 1.5 : 1)
                                    )
                                    .shadow(color: isSelected ? StudioTheme.nikonGold.opacity(0.16) : .clear, radius: 8)
                                }
                                .buttonStyle(.plain)
                            }
                        }

                        if let np3 = vm.loadedNp3 {
                            VStack(alignment: .leading, spacing: 7) {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text("已选中配方：\(np3.name) (v\(np3.version))")
                                            .font(.system(size: 12, weight: .bold))
                                        Text("DataSet \(np3.dataset.count)B · Base=\(np3.baseId)")
                                            .font(.system(size: 10, design: .monospaced))
                                            .foregroundStyle(StudioTheme.textMuted)
                                    }
                                    Spacer()
                                    Button {
                                        vm.applyLoadedNp3ToPreview()
                                    } label: {
                                        Text("套色预览")
                                            .font(.system(size: 11, weight: .semibold))
                                            .padding(.horizontal, 10)
                                            .padding(.vertical, 6)
                                            .background(StudioTheme.bgCardElevated)
                                            .foregroundStyle(StudioTheme.nikonGold)
                                            .clipShape(RoundedRectangle(cornerRadius: 6))
                                            .overlay(RoundedRectangle(cornerRadius: 6).stroke(StudioTheme.nikonGold.opacity(0.6), lineWidth: 1))
                                    }
                                    .buttonStyle(.plain)
                                    Button {
                                        vm.writeLoadedNp3ToSlot(slotIndex: vm.selectedPcSlotIndex)
                                    } label: {
                                        Text("写入机身 C\(vm.selectedPcSlotIndex)")
                                            .font(.system(size: 11, weight: .bold))
                                            .padding(.horizontal, 12)
                                            .padding(.vertical, 6)
                                            .background(StudioTheme.nikonGold)
                                            .foregroundStyle(.black)
                                            .clipShape(RoundedRectangle(cornerRadius: 6))
                                    }
                                    .buttonStyle(.plain)
                                    .disabled(vm.isPcBusy || vm.connectedCameraName == nil)
                                }

                                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 6), count: 6), spacing: 6) {
                                    pcParamMeter("对比", value: Int(np3.contrast), maxAbs: 12)
                                    pcParamMeter("亮度", value: Int(np3.brightness), maxAbs: 6)
                                    pcParamMeter("饱和", value: Int(np3.saturation), maxAbs: 12)
                                    pcParamMeter("色相", value: Int(np3.hue), maxAbs: 12)
                                    pcParamMeter("锐度", value: Int(np3.sharpening), maxAbs: 2)
                                    pcParamMeter("清晰", value: Int(np3.clarity), maxAbs: 20)
                                }

                                if !np3.warnings.isEmpty {
                                    Text(np3.warnings.joined(separator: "；"))
                                        .font(.system(size: 10))
                                        .foregroundStyle(StudioTheme.accentAmber)
                                        .fixedSize(horizontal: false, vertical: true)
                                }
                            }
                            .padding(10)
                            .background(StudioTheme.bgCard)
                            .clipShape(RoundedRectangle(cornerRadius: 8))
                            .overlay(RoundedRectangle(cornerRadius: 8).stroke(StudioTheme.nikonGold.opacity(0.45), lineWidth: 1))
                        }

                        VStack(alignment: .leading, spacing: 6) {
                            HStack {
                                Text("内置快捷直出预设（目标：C\(vm.selectedPcSlotIndex)）")
                                    .font(.system(size: 11, weight: .bold))
                                    .foregroundStyle(StudioTheme.textSecondary)
                                Spacer()
                                if let current = vm.pcSlots.first(where: { $0.slotIndex == vm.selectedPcSlotIndex }), !current.isEmpty {
                                    Button("清空 C\(vm.selectedPcSlotIndex)") {
                                        vm.clearPcSlot(vm.selectedPcSlotIndex)
                                    }
                                    .font(.system(size: 11, weight: .medium))
                                    .foregroundStyle(StudioTheme.accentDanger)
                                    .buttonStyle(.plain)
                                    .disabled(vm.isPcBusy || vm.connectedCameraName == nil)
                                }
                            }

                            ForEach(TransferViewModel.builtinCameraPcRecipes) { recipe in
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(recipe.title)
                                            .font(.system(size: 11, weight: .semibold))
                                        Text(recipe.subtitle)
                                            .font(.system(size: 10))
                                            .foregroundStyle(StudioTheme.textSecondary)
                                    }
                                    Spacer()
                                    Button {
                                        vm.writeBuiltinPcToSlot(recipe, slotIndex: vm.selectedPcSlotIndex)
                                    } label: {
                                        Text("写入 C\(vm.selectedPcSlotIndex)")
                                            .font(.system(size: 11, weight: .semibold))
                                            .padding(.horizontal, 10)
                                            .padding(.vertical, 5)
                                            .background(StudioTheme.bgCardElevated)
                                            .clipShape(RoundedRectangle(cornerRadius: 6))
                                    }
                                    .buttonStyle(.plain)
                                    .disabled(vm.isPcBusy || vm.connectedCameraName == nil)
                                }
                                .padding(8)
                                .background(StudioTheme.bgCard)
                                .clipShape(RoundedRectangle(cornerRadius: 7))
                            }
                        }
                    }
                    .padding(.trailing, 4)
                }
            }
        }
        .padding(18)
        .frame(width: 880, height: 640)
        .background(StudioTheme.bgPanel)
        .foregroundStyle(StudioTheme.textPrimary)
        .preferredColorScheme(.dark)
    }

    /// 单个优化校准参数的双极微仪表卡片
    private func pcParamMeter(_ label: String, value: Int, maxAbs: Int) -> some View {
        let ratio = min(max(Double(value) / Double(max(maxAbs, 1)), -1.0), 1.0)
        let tint: Color = value > 0 ? StudioTheme.nikonGold : (value < 0 ? StudioTheme.accentSky : StudioTheme.textMuted)
        let formatted = value > 0 ? "+\(value)" : "\(value)"

        return VStack(spacing: 4) {
            Text(label)
                .font(.system(size: 9.5))
                .foregroundStyle(StudioTheme.textMuted)
            Text(formatted)
                .font(.system(size: 11, weight: .bold, design: .monospaced))
                .monospacedDigit()
                .foregroundStyle(value == 0 ? StudioTheme.textSecondary : tint)
            GeometryReader { geo in
                let half = geo.size.width / 2
                ZStack(alignment: .leading) {
                    Capsule().fill(Color.white.opacity(0.08))
                    if value > 0 {
                        Capsule()
                            .fill(tint)
                            .frame(width: max(2, half * ratio))
                            .offset(x: half)
                    } else if value < 0 {
                        let w = max(2, half * abs(ratio))
                        Capsule()
                            .fill(tint)
                            .frame(width: w)
                            .offset(x: half - w)
                    }
                    Rectangle()
                        .fill(Color.white.opacity(0.25))
                        .frame(width: 1, height: 5)
                        .offset(x: half - 0.5)
                }
            }
            .frame(height: 3.5)
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 6)
        .background(StudioTheme.bgPanel)
        .clipShape(RoundedRectangle(cornerRadius: 6))
        .overlay(RoundedRectangle(cornerRadius: 6).stroke(StudioTheme.borderSubtle, lineWidth: 0.8))
    }
}

// MARK: - 可自由缩放与 1:1 像素平移的对焦检视画布
private struct ZoomableLoupeCanvas: View {
    let image: NSImage?
    let pixelSize: CGSize?
    let isLoading: Bool
    let emptyTitle: String
    let emptySubtitle: String

    @State private var committedScale: CGFloat = 1.0
    @GestureState private var pinchFactor: CGFloat = 1.0
    @State private var panOffset: CGSize = .zero
    @State private var lastDragOffset: CGSize = .zero

    private var effectiveScale: CGFloat {
        min(max(committedScale * pinchFactor, 1.0), 14.0)
    }

    var body: some View {
        GeometryReader { geo in
            let oneToOneScale = computeOneToOneScale(viewport: geo.size)

            ZStack(alignment: .bottom) {
                StudioTheme.bgMatteBlack

                if let image {
                    Image(nsImage: image)
                        .resizable()
                        .interpolation(.high)
                        .scaledToFit()
                        .scaleEffect(effectiveScale)
                        .offset(effectiveScale > 1.01 ? panOffset : .zero)
                        .frame(width: geo.size.width, height: max(geo.size.height, 120))
                        .clipped()
                        .contentShape(Rectangle())
                        .gesture(
                            SimultaneousGesture(
                                MagnificationGesture()
                                    .updating($pinchFactor) { value, state, _ in
                                        state = value
                                    }
                                    .onEnded { finalValue in
                                        committedScale = min(max(committedScale * finalValue, 1.0), 14.0)
                                        if committedScale <= 1.02 {
                                            committedScale = 1.0
                                            panOffset = .zero
                                            lastDragOffset = .zero
                                        }
                                    },
                                DragGesture()
                                    .onChanged { value in
                                        guard effectiveScale > 1.01 else { return }
                                        panOffset = CGSize(
                                            width: lastDragOffset.width + value.translation.width,
                                            height: lastDragOffset.height + value.translation.height
                                        )
                                    }
                                    .onEnded { _ in
                                        lastDragOffset = panOffset
                                    }
                            )
                        )
                        .onTapGesture(count: 2) {
                            withAnimation(.easeInOut(duration: 0.2)) {
                                if committedScale > 1.05 {
                                    resetZoom()
                                } else {
                                    committedScale = oneToOneScale
                                }
                            }
                        }
                } else {
                    VStack(spacing: 10) {
                        ZStack {
                            Circle()
                                .stroke(StudioTheme.borderSubtle, lineWidth: 1)
                                .frame(width: 56, height: 56)
                            Image(systemName: "viewfinder")
                                .font(.system(size: 24))
                                .foregroundStyle(StudioTheme.textMuted)
                        }
                        Text(emptyTitle)
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(StudioTheme.textSecondary)
                        Text(emptySubtitle)
                            .font(.system(size: 10.5))
                            .foregroundStyle(StudioTheme.textMuted)
                            .multilineTextAlignment(.center)
                    }
                    .padding(24)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }

                VStack(spacing: 8) {
                    if isLoading {
                        HStack(spacing: 7) {
                            ProgressView().controlSize(.small)
                            Text("正在拉取高清原图（1:1 检视）...")
                                .font(.system(size: 10.5, weight: .medium))
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 5)
                        .background(.ultraThinMaterial)
                        .background(Color.black.opacity(0.65))
                        .clipShape(Capsule())
                        .overlay(Capsule().stroke(StudioTheme.borderHighlight, lineWidth: 0.8))
                    }

                    if image != nil {
                        // 悬浮毛玻璃缩放操控胶囊（不挤压暗房看图面积）
                        HStack(spacing: 7) {
                            zoomPresetButton("适应", active: effectiveScale <= 1.05) {
                                withAnimation(.easeInOut(duration: 0.15)) { resetZoom() }
                            }
                            zoomPresetButton("1:1", active: abs(effectiveScale - oneToOneScale) < 0.3 && oneToOneScale > 1.05) {
                                withAnimation(.easeInOut(duration: 0.15)) {
                                    committedScale = oneToOneScale
                                    panOffset = .zero
                                    lastDragOffset = .zero
                                }
                            }
                            zoomPresetButton("4x", active: abs(effectiveScale - 4.0) < 0.3) {
                                withAnimation(.easeInOut(duration: 0.15)) {
                                    committedScale = 4.0
                                }
                            }

                            Rectangle()
                                .fill(StudioTheme.borderStrong)
                                .frame(width: 1, height: 13)

                            Button {
                                committedScale = max(1.0, committedScale / 1.35)
                                if committedScale <= 1.02 { resetZoom() }
                            } label: {
                                Image(systemName: "minus.magnifyingglass")
                                    .font(.system(size: 11))
                            }
                            .buttonStyle(.plain)

                            Slider(
                                value: Binding(
                                    get: { Double(committedScale) },
                                    set: { newVal in
                                        committedScale = CGFloat(newVal)
                                        if newVal <= 1.02 {
                                            panOffset = .zero
                                            lastDragOffset = .zero
                                        }
                                    }
                                ),
                                in: 1.0...12.0
                            )
                            .frame(width: 72)
                            .tint(StudioTheme.nikonGold)

                            Button {
                                committedScale = min(14.0, committedScale * 1.35)
                            } label: {
                                Image(systemName: "plus.magnifyingglass")
                                    .font(.system(size: 11))
                            }
                            .buttonStyle(.plain)

                            Text(String(format: "%.1fx", effectiveScale))
                                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                                .monospacedDigit()
                                .foregroundStyle(StudioTheme.nikonGold)
                                .frame(width: 32, alignment: .trailing)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5.5)
                        .background(.ultraThinMaterial)
                        .background(StudioTheme.bgPanel.opacity(0.75))
                        .clipShape(Capsule())
                        .overlay(Capsule().stroke(StudioTheme.borderHighlight, lineWidth: 0.8))
                        .shadow(color: .black.opacity(0.45), radius: 12, y: 4)
                    }
                }
                .padding(.bottom, 12)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .onChange(of: pixelSize) {
            resetZoom()
        }
    }

    private func computeOneToOneScale(viewport: CGSize) -> CGFloat {
        guard let px = pixelSize, px.width > 0, px.height > 0,
              viewport.width > 40, viewport.height > 40
        else {
            return 3.0
        }
        let fitW = viewport.width / px.width
        let fitH = viewport.height / px.height
        let fitRatio = min(fitW, fitH)
        guard fitRatio > 0 else { return 3.0 }
        // 让图像在屏幕上的缩放等于真实像素 100%（上限 10x）
        return min(max(1.0 / fitRatio, 2.0), 10.0)
    }

    private func resetZoom() {
        committedScale = 1.0
        panOffset = .zero
        lastDragOffset = .zero
    }

    private func zoomPresetButton(_ title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 10, weight: active ? .bold : .medium))
                .padding(.horizontal, 8)
                .padding(.vertical, 4)
                .background(active ? StudioTheme.nikonGold : StudioTheme.bgCard)
                .foregroundStyle(active ? .black : StudioTheme.textSecondary)
                .clipShape(RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
    }
}

// MARK: - 卡片组件与样式修饰符
private struct ContactSheetCard: View {
    let item: CameraMediaItem
    let image: NSImage?
    let isThumbFailed: Bool
    let isFocused: Bool
    let isSelected: Bool
    let isExported: Bool
    let onToggleSelect: () -> Void
    let onInspect: () -> Void
    let onOpenLightbox: () -> Void

    @State private var isHovered = false

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                StudioTheme.bgMatteBlack

                if let image {
                    Image(nsImage: image)
                        .resizable()
                        .interpolation(.high)
                        .scaledToFill()
                } else if isThumbFailed {
                    Image(systemName: item.kind == .video ? "video" : "photo")
                        .font(.system(size: 20))
                        .foregroundStyle(StudioTheme.textMuted)
                } else {
                    ProgressView().controlSize(.small)
                }

                // 悬停时柔和底部暗角与快捷全屏图标
                if isHovered {
                    LinearGradient(
                        colors: [.clear, Color.black.opacity(0.45)],
                        startPoint: .center,
                        endPoint: .bottom
                    )
                    .allowsHitTesting(false)
                }
            }
            .aspectRatio(3 / 2, contentMode: .fit)
            .clipped()
            .overlay(alignment: .topLeading) {
                HStack(spacing: 4) {
                    Text(item.kind.rawValue)
                        .font(.system(size: 9.5, weight: .heavy, design: .rounded))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.black.opacity(0.72))
                        .foregroundStyle(item.kind.badgeColor)
                        .clipShape(Capsule())
                        .overlay(Capsule().stroke(item.kind.badgeColor.opacity(0.3), lineWidth: 0.6))

                    if isExported {
                        Text("已导")
                            .font(.system(size: 9, weight: .bold))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 2)
                            .background(StudioTheme.accentEmerald.opacity(0.9))
                            .foregroundStyle(.black)
                            .clipShape(Capsule())
                    }
                }
                .padding(7)
            }
            .overlay(alignment: .topTrailing) {
                Button {
                    onToggleSelect()
                } label: {
                    Image(systemName: isSelected ? "checkmark.circle.fill" : "circle")
                        .font(.system(size: 18, weight: .semibold))
                        .foregroundStyle(isSelected ? StudioTheme.nikonGold : .white.opacity(isHovered ? 0.95 : 0.72))
                        .shadow(color: .black.opacity(0.75), radius: 3)
                        .padding(6)
                }
                .buttonStyle(.plain)
            }
            .overlay(alignment: .bottomTrailing) {
                if isHovered && image != nil {
                    Button {
                        onOpenLightbox()
                    } label: {
                        Image(systemName: "arrow.up.left.and.arrow.down.right")
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(.white)
                            .padding(5)
                            .background(.black.opacity(0.68))
                            .clipShape(Circle())
                            .overlay(Circle().stroke(Color.white.opacity(0.25), lineWidth: 0.7))
                            .padding(6)
                    }
                    .buttonStyle(.plain)
                    .transition(.opacity)
                }
            }

            HStack(spacing: 6) {
                Text(item.filename)
                    .font(.system(size: 11, weight: .semibold, design: .monospaced))
                    .foregroundStyle(isSelected ? StudioTheme.nikonGold : StudioTheme.textPrimary)
                    .lineLimit(1)
                Spacer()
                if let time = item.capturedAtText?.split(separator: " ").last {
                    Text(String(time))
                        .font(.system(size: 10, design: .monospaced))
                        .monospacedDigit()
                        .foregroundStyle(StudioTheme.textMuted)
                }
            }
            .padding(.horizontal, 9)
            .padding(.vertical, 6.5)
            .background(isHovered ? StudioTheme.bgCardElevated : StudioTheme.bgCard)
        }
        .clipShape(RoundedRectangle(cornerRadius: 11))
        .overlay(
            RoundedRectangle(cornerRadius: 11)
                .stroke(
                    isSelected
                        ? StudioTheme.nikonGold
                        : (isFocused ? StudioTheme.textPrimary.opacity(0.65) : (isHovered ? StudioTheme.borderStrong : StudioTheme.borderSubtle)),
                    lineWidth: isSelected ? 2 : (isFocused ? 1.5 : 1)
                )
        )
        .shadow(
            color: isSelected ? StudioTheme.nikonGold.opacity(0.18) : Color.black.opacity(isHovered ? 0.42 : 0.22),
            radius: isHovered || isSelected ? 10 : 4,
            y: isHovered ? 4 : 2
        )
        .scaleEffect(isHovered ? 1.012 : 1.0)
        .animation(.easeOut(duration: 0.14), value: isHovered)
        .contentShape(Rectangle())
        .onHover { hovering in
            isHovered = hovering
        }
        .onTapGesture(count: 2) {
            onOpenLightbox()
        }
        .onTapGesture {
            onInspect()
        }
    }
}

private struct StudioCardModifier: ViewModifier {
    func body(content: Content) -> some View {
        content
            .padding(12)
            .background(StudioTheme.bgCard)
            .clipShape(RoundedRectangle(cornerRadius: 12))
            .overlay(
                RoundedRectangle(cornerRadius: 12)
                    .stroke(
                        LinearGradient(
                            colors: [StudioTheme.borderHighlight, StudioTheme.borderSubtle],
                            startPoint: .top,
                            endPoint: .bottom
                        ),
                        lineWidth: 1
                    )
            )
            .shadow(color: Color.black.opacity(0.24), radius: 8, y: 3)
    }
}

private extension View {
    func studioCard() -> some View {
        modifier(StudioCardModifier())
    }
}
