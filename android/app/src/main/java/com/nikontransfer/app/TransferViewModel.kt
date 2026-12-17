package com.nikontransfer.app

import android.app.Application
import android.content.ContentValues
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.provider.OpenableColumns
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.ByteArrayInputStream
import java.io.File
import java.util.UUID

enum class MediaFilter(val label: String) {
    ALL("全部"),
    NEF("NEF"),
    JPG("JPG"),
    VIDEO("视频"),
}

data class BuiltinCameraPcPreset(
    val id: String,
    val cameraName: String,
    val title: String,
    val subtitle: String,
    val baseId: Int,
    val sharpening: Int,
    val clarity: Int,
    val contrast: Int,
    val brightness: Int,
    val saturation: Int,
    val hue: Int,
)

data class BundledRecipeItem(
    val id: String,
    val displayName: String,
    val category: String,
    val subfolder: String?,
    val fileExtension: String,
    val assetPath: String,
)

val BUILTIN_CAMERA_PC_RECIPES: List<BuiltinCameraPcPreset> = listOf(
    BuiltinCameraPcPreset(
        id = "cam.airy",
        cameraName = "Cloud Airy",
        title = "Cloud Airy（日系空气感）",
        subtitle = "基于「人像」微降反差与清晰度，柔和肤色",
        baseId = 5,
        sharpening = 1,
        clarity = -2,
        contrast = -2,
        brightness = 1,
        saturation = -1,
        hue = 1,
    ),
    BuiltinCameraPcPreset(
        id = "cam.film",
        cameraName = "Cloud Film",
        title = "Cloud Film（复古胶片风）",
        subtitle = "基于「标准」增强反差并略降饱和，街拍人文",
        baseId = 1,
        sharpening = 2,
        clarity = 1,
        contrast = 2,
        brightness = 0,
        saturation = -2,
        hue = 1,
    ),
    BuiltinCameraPcPreset(
        id = "cam.mono",
        cameraName = "Cloud Mono",
        title = "Cloud Mono（银盐高反差黑白）",
        subtitle = "基于「单色」高锐度与高反差，纪实扫街",
        baseId = 4,
        sharpening = 2,
        clarity = 2,
        contrast = 3,
        brightness = 0,
        saturation = 0,
        hue = 0,
    ),
)

private fun defaultPlaceholderPcSlots(): List<PictureControlSlot> = (1..9).map { idx ->
    PictureControlSlot(
        slotIndex = idx,
        slotId = 200L + idx,
        isEmpty = true,
        name = "C$idx 未读取",
        baseId = 0,
        hasCustomCurve = false,
    )
}

data class TransferProgressState(
    val filename: String,
    val currentIndex: Int,
    val totalCount: Int,
    val bytesDone: Long,
    val totalBytes: Long,
    val bytesPerSecond: Double,
)

data class TransferUiState(
    val discoveredCameras: List<DiscoveredCamera> = emptyList(),
    val manualHost: String = "192.168.1.1",
    val isScanning: Boolean = false,
    val isConnecting: Boolean = false,
    val connectedCameraName: String? = null,
    val storages: List<StorageSlot> = emptyList(),
    val selectedStorageId: Long? = null,
    val allMedia: List<CameraMediaItem> = emptyList(),
    val filter: MediaFilter = MediaFilter.ALL,
    val selectedHandles: Set<Long> = emptySet(),
    val exportedHandles: Set<Long> = emptySet(),
    val thumbnails: Map<Long, Bitmap> = emptyMap(),
    val failedThumbnails: Set<Long> = emptySet(),
    val activePreviewItem: CameraMediaItem? = null,
    val previewBitmap: Bitmap? = null,
    val isLoadingPreview: Boolean = false,
    val colorPresets: List<ColorPresetItem> = ColorGradingEngine.builtinPresets,
    val selectedColorPreset: ColorPresetItem = ColorPresetItem.ORIGINAL,
    val lutIntensity: Float = 1.0f,
    val isShowingOriginal: Boolean = false,
    val bakePresetOnExport: Boolean = true,
    val gradedPreviewBitmap: Bitmap? = null,
    val pcSlots: List<PictureControlSlot> = defaultPlaceholderPcSlots(),
    val selectedPcSlotIndex: Int = 1,
    val loadedNp3: ParsedNp3Preset? = null,
    val isPcDialogOpen: Boolean = false,
    val isPcBusy: Boolean = false,
    val pcStatusMessage: String = "连接相机后可无线读写机身 C1–C9 优化校准",
    val bundledRecipes: List<BundledRecipeItem> = emptyList(),
    val recipeSearchText: String = "",
    val selectedRecipeCategory: String = "全部",
    val selectedBundledRecipeId: String? = null,
    val downloadProgress: TransferProgressState? = null,
    val statusMessage: String = "请开启相机 Wi-Fi 或连接相机热点后开始搜索",
    val errorMessage: String? = null,
    val pairingPinHint: String? = null,
) {
    val activeDisplayBitmap: Bitmap?
        get() = if (isShowingOriginal) previewBitmap else (gradedPreviewBitmap ?: previewBitmap)

    val recipeCategories: List<String>
        get() {
            val preferred = listOf("Nikon Creators", "Color Grading", "NikonPC", "Third Party Creators")
            val existing = bundledRecipes.map { it.category }.toSet()
            val ordered = preferred.filter { it in existing }
            val extra = (existing - preferred.toSet()).sorted()
            return listOf("全部") + ordered + extra
        }

    val filteredBundledRecipes: List<BundledRecipeItem>
        get() {
            val q = recipeSearchText.trim().lowercase()
            return bundledRecipes.filter { item ->
                val catOk = selectedRecipeCategory == "全部" || item.category == selectedRecipeCategory
                if (!catOk) return@filter false
                if (q.isEmpty()) return@filter true
                item.displayName.lowercase().contains(q) ||
                    item.category.lowercase().contains(q) ||
                    (item.subfolder?.lowercase()?.contains(q) == true)
            }
        }

    val filteredMedia: List<CameraMediaItem>
        get() = when (filter) {
            MediaFilter.ALL -> allMedia
            MediaFilter.NEF -> allMedia.filter { it.kind == CameraMediaKind.RAW_NEF }
            MediaFilter.JPG -> allMedia.filter { it.kind == CameraMediaKind.JPEG }
            MediaFilter.VIDEO -> allMedia.filter { it.kind == CameraMediaKind.VIDEO }
        }

    fun countFor(f: MediaFilter): Int = when (f) {
        MediaFilter.ALL -> allMedia.size
        MediaFilter.NEF -> allMedia.count { it.kind == CameraMediaKind.RAW_NEF }
        MediaFilter.JPG -> allMedia.count { it.kind == CameraMediaKind.JPEG }
        MediaFilter.VIDEO -> allMedia.count { it.kind == CameraMediaKind.VIDEO }
    }
}

class TransferViewModel(application: Application) : AndroidViewModel(application) {
    private val discovery = NikonDiscoveryManager(application)
    private val prefs = application.getSharedPreferences("nikon_transfer_prefs", Context.MODE_PRIVATE)
    private val bridge: NikonBridge = DefaultNikonBridge
    private var session: NikonSessionHandle? = null
    private val thumbLock = Any()
    private val thumbPendingOrder = ArrayDeque<Long>()
    private val hdUpgradePendingOrder = ArrayDeque<Long>()
    private val thumbItemMap = HashMap<Long, CameraMediaItem>()
    private val hdUpgradedHandles = HashSet<Long>()
    private var thumbWorkerJob: Job? = null
    private var previewJob: Job? = null
    private var lutRenderJob: Job? = null

    private val _uiState = MutableStateFlow(TransferUiState())
    val uiState: StateFlow<TransferUiState> = _uiState.asStateFlow()

    init {
        loadBundledRecipes()
    }

    private fun loadBundledRecipes() {
        viewModelScope.launch(Dispatchers.IO) {
            val loaded = runCatching {
                getApplication<Application>().assets.open("recipes_index.txt").bufferedReader().useLines { lines ->
                    lines.mapNotNull { raw ->
                        val parts = raw.split('\t')
                        if (parts.size < 5) return@mapNotNull null
                        val cat = parts[0]
                        val sub = parts[1].ifBlank { null }
                        val name = parts[2]
                        val ext = parts[3]
                        val path = parts[4]
                        BundledRecipeItem(
                            id = path,
                            displayName = name,
                            category = cat,
                            subfolder = sub,
                            fileExtension = ext,
                            assetPath = path,
                        )
                    }.toList()
                }
            }.getOrDefault(emptyList())
            _uiState.update { it.copy(bundledRecipes = loaded) }
        }
    }

    fun updateRecipeSearch(query: String) {
        _uiState.update { it.copy(recipeSearchText = query) }
    }

    fun selectRecipeCategory(category: String) {
        _uiState.update { it.copy(selectedRecipeCategory = category) }
    }

    fun selectBundledRecipe(item: BundledRecipeItem) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val bytes = getApplication<Application>().assets.open(item.assetPath).use { it.readBytes() }
                val parsed = bridge.parseNp3Preset(bytes)
                val targetSlot = _uiState.value.selectedPcSlotIndex
                val preset = ColorGradingEngine.fromNp3Preset(parsed, item.displayName)
                _uiState.update { state ->
                    val nextList = state.colorPresets.filterNot { it.id == preset.id } + preset
                    state.copy(
                        loadedNp3 = parsed,
                        selectedBundledRecipeId = item.id,
                        colorPresets = nextList,
                        selectedColorPreset = preset,
                        isShowingOriginal = false,
                        pcStatusMessage = "已加载「${item.displayName}」→ 已同步生成软件套色滤镜，可直接预览/导出或写入 C$targetSlot",
                    )
                }
                refreshGradedPreview()
            }.onFailure { err ->
                _uiState.update {
                    it.copy(pcStatusMessage = "解析「${item.displayName}」失败: ${err.message}")
                }
            }
        }
    }

    fun applyLoadedNp3ToPreview() {
        val np3 = _uiState.value.loadedNp3 ?: return
        val displayTitle = _uiState.value.bundledRecipes
            .firstOrNull { it.id == _uiState.value.selectedBundledRecipeId }
            ?.displayName ?: np3.name
        val preset = ColorGradingEngine.fromNp3Preset(np3, displayTitle)
        _uiState.update { state ->
            val nextList = state.colorPresets.filterNot { it.id == preset.id } + preset
            state.copy(
                colorPresets = nextList,
                selectedColorPreset = preset,
                isShowingOriginal = false,
                isPcDialogOpen = false,
                statusMessage = "已应用云创配方「$displayTitle」套色预览 (${(state.lutIntensity * 100).toInt()}%)",
            )
        }
        refreshGradedPreview()
    }

    fun stepPreviewPhoto(delta: Int) {
        val snap = _uiState.value
        val list = snap.filteredMedia
        if (list.isEmpty()) return
        val cur = snap.activePreviewItem
        val idx = if (cur != null) list.indexOfFirst { it.handle == cur.handle } else -1
        if (idx < 0) {
            openLargePreview(list.first())
            return
        }
        val nextIdx = (idx + delta + list.size) % list.size
        openLargePreview(list[nextIdx])
    }

    fun startDiscovery() {
        _uiState.update { it.copy(isScanning = true, statusMessage = "正在通过 mDNS 与热点网关扫描相机...") }
        discovery.startMdnsDiscovery { list ->
            mergeDiscovered(list)
        }
        viewModelScope.launch(Dispatchers.IO) {
            val apFound = bridge.probeApGateways()
            mergeDiscovered(apFound)
            _uiState.update { it.copy(isScanning = false) }
        }
    }

    fun updateManualHost(host: String) {
        _uiState.update { it.copy(manualHost = host) }
    }

    fun setFilter(filter: MediaFilter) {
        _uiState.update { it.copy(filter = filter) }
    }

    fun selectStorage(storageId: Long) {
        val active = session ?: return
        resetThumbnailQueues()
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val media = active.listMedia(storageId).sortedByDescending { it.handle }
                _uiState.update {
                    it.copy(
                        selectedStorageId = storageId,
                        allMedia = media,
                        thumbnails = emptyMap(),
                        failedThumbnails = emptySet(),
                        statusMessage = "已切换存储卡，共读取 ${media.size} 个文件",
                    )
                }
            }.onFailure { err ->
                _uiState.update { it.copy(errorMessage = "读取卡槽失败: ${err.message}") }
            }
        }
    }

    fun toggleSelect(handle: Long) {
        _uiState.update { state ->
            val next = if (handle in state.selectedHandles) {
                state.selectedHandles - handle
            } else {
                state.selectedHandles + handle
            }
            state.copy(selectedHandles = next)
        }
    }

    fun selectAllFiltered() {
        _uiState.update { state ->
            state.copy(selectedHandles = state.selectedHandles + state.filteredMedia.map { it.handle })
        }
    }

    fun clearSelection() {
        _uiState.update { it.copy(selectedHandles = emptySet()) }
    }

    fun connect(host: String, port: Int = 15740, pairFirst: Boolean = false) {
        resetThumbnailQueues()
        _uiState.update {
            it.copy(
                isConnecting = true,
                errorMessage = null,
                thumbnails = emptyMap(),
                failedThumbnails = emptySet(),
                statusMessage = "正在连接 $host:$port...",
            )
        }
        viewModelScope.launch(Dispatchers.IO) {
            discovery.bindActiveWifiNetwork()
            val guid = loadOrGenerateGuid()
            runCatching {
                val handle = bridge.connect(host, port, guid, Build.MODEL ?: "Android")
                session = handle
                _uiState.update { it.copy(connectedCameraName = handle.cameraName) }

                if (pairFirst) {
                    _uiState.update { it.copy(statusMessage = "请在相机屏幕上点击确定完成配对...") }
                    val res = handle.runPairing()
                    prefs.edit().putString(KEY_INITIATOR_GUID, res.initiatorGuidHex).apply()
                    _uiState.update { it.copy(pairingPinHint = res.pinHint) }
                }

                val storages = handle.listStorages()
                val firstId = storages.firstOrNull()?.storageId
                val media = if (firstId != null) {
                    handle.listMedia(firstId).sortedByDescending { it.handle }
                } else {
                    emptyList()
                }
                _uiState.update {
                    it.copy(
                        isConnecting = false,
                        storages = storages,
                        selectedStorageId = firstId,
                        allMedia = media,
                        statusMessage = "已连接 ${handle.cameraName} · ${media.size} 个媒体文件",
                    )
                }
            }.onFailure { err ->
                _uiState.update {
                    it.copy(
                        isConnecting = false,
                        errorMessage = err.message ?: "连接失败",
                        statusMessage = "连接失败",
                    )
                }
            }
        }
    }

    fun loadThumbnail(item: CameraMediaItem) {
        if (session == null) return
        val snap = _uiState.value
        val alreadyHasThumb = item.handle in snap.thumbnails
        val alreadyFailed = item.handle in snap.failedThumbnails
        if (alreadyFailed) return

        synchronized(thumbLock) {
            if (alreadyHasThumb && (item.handle in hdUpgradedHandles || (item.kind != CameraMediaKind.RAW_NEF && item.kind != CameraMediaKind.JPEG))) {
                return
            }
            thumbItemMap[item.handle] = item
            if (!alreadyHasThumb) {
                thumbPendingOrder.remove(item.handle)
                thumbPendingOrder.addLast(item.handle)
            } else if (item.handle !in hdUpgradedHandles) {
                hdUpgradePendingOrder.remove(item.handle)
                hdUpgradePendingOrder.addLast(item.handle)
            }
            if (thumbWorkerJob?.isActive != true) {
                thumbWorkerJob = startThumbnailWorker()
            }
        }
    }

    private fun startThumbnailWorker(): Job = viewModelScope.launch(Dispatchers.IO) {
        while (true) {
            val active = session ?: break
            val snap = _uiState.value
            if (snap.isLoadingPreview || snap.downloadProgress != null) {
                delay(80)
                continue
            }

            var isFastStage = true
            val nextItem: CameraMediaItem? = synchronized(thumbLock) {
                val fastHandle = thumbPendingOrder.removeLastOrNull()
                if (fastHandle != null) {
                    thumbItemMap[fastHandle]
                } else {
                    isFastStage = false
                    val hdHandle = hdUpgradePendingOrder.removeLastOrNull()
                    if (hdHandle != null) thumbItemMap[hdHandle] else null
                }
            }

            if (nextItem == null) {
                val hasMore = synchronized(thumbLock) {
                    thumbPendingOrder.isNotEmpty() || hdUpgradePendingOrder.isNotEmpty()
                }
                if (!hasMore) break else continue
            }

            if (isFastStage) {
                if (nextItem.handle in _uiState.value.thumbnails) continue
                val fastBytes = runCatching { active.getThumbnail(nextItem.handle) }.getOrNull()
                val fastBmp = fastBytes?.let { decodeSampledBitmapWithExif(it, maxDim = 640) }
                if (fastBmp != null) {
                    _uiState.update { state ->
                        state.copy(thumbnails = state.thumbnails + (nextItem.handle to fastBmp))
                    }
                    if (nextItem.kind == CameraMediaKind.RAW_NEF || nextItem.kind == CameraMediaKind.JPEG) {
                        synchronized(thumbLock) {
                            if (nextItem.handle !in hdUpgradedHandles) {
                                hdUpgradePendingOrder.remove(nextItem.handle)
                                hdUpgradePendingOrder.addLast(nextItem.handle)
                            }
                        }
                    }
                } else {
                    val fallbackBytes = runCatching {
                        active.getHdThumbnail(nextItem.handle, nextItem.kind, nextItem.sizeBytes)
                    }.getOrNull()
                    val fallbackBmp = fallbackBytes?.let { decodeSampledBitmapWithExif(it, maxDim = 640) }
                    if (fallbackBmp != null) {
                        synchronized(thumbLock) { hdUpgradedHandles.add(nextItem.handle) }
                        _uiState.update { state ->
                            state.copy(thumbnails = state.thumbnails + (nextItem.handle to fallbackBmp))
                        }
                    } else {
                        _uiState.update { state ->
                            state.copy(failedThumbnails = state.failedThumbnails + nextItem.handle)
                        }
                    }
                }
            } else {
                val alreadyUpgraded = synchronized(thumbLock) { nextItem.handle in hdUpgradedHandles }
                if (alreadyUpgraded) continue
                val hdBytes = runCatching {
                    active.getHdThumbnail(nextItem.handle, nextItem.kind, nextItem.sizeBytes)
                }.getOrNull()
                val hdBmp = hdBytes?.let { decodeSampledBitmapWithExif(it, maxDim = 640) }
                synchronized(thumbLock) { hdUpgradedHandles.add(nextItem.handle) }
                if (hdBmp != null && (hdBmp.width > 160 || hdBmp.height > 160)) {
                    _uiState.update { state ->
                        state.copy(thumbnails = state.thumbnails + (nextItem.handle to hdBmp))
                    }
                }
            }
        }
    }

    private fun resetThumbnailQueues() {
        thumbWorkerJob?.cancel()
        thumbWorkerJob = null
        previewJob?.cancel()
        previewJob = null
        synchronized(thumbLock) {
            thumbPendingOrder.clear()
            hdUpgradePendingOrder.clear()
            thumbItemMap.clear()
            hdUpgradedHandles.clear()
        }
    }

    fun openLargePreview(item: CameraMediaItem) {
        val active = session ?: return
        previewJob?.cancel()
        _uiState.update {
            it.copy(
                activePreviewItem = item,
                previewBitmap = it.thumbnails[item.handle],
                isLoadingPreview = true,
            )
        }
        refreshGradedPreview()
        val targetHandle = item.handle
        previewJob = viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val enriched = if (item.sizeBytes == 0L) {
                    runCatching { active.getObjectInfo(item.storageId, item.handle) }.getOrDefault(item)
                } else {
                    item
                }
                val bytes = active.getLargePreview(enriched.handle, enriched.kind, enriched.sizeBytes)
                val bmp = decodeSampledBitmapWithExif(bytes, maxDim = 2560)
                _uiState.update { state ->
                    val updatedList = state.allMedia.map { m -> if (m.handle == enriched.handle) enriched else m }
                    if (state.activePreviewItem?.handle == targetHandle) {
                        state.copy(
                            allMedia = updatedList,
                            activePreviewItem = enriched,
                            previewBitmap = bmp ?: state.previewBitmap,
                            isLoadingPreview = false,
                        )
                    } else {
                        state.copy(allMedia = updatedList)
                    }
                }
                if (_uiState.value.activePreviewItem?.handle == targetHandle) {
                    refreshGradedPreview()
                }
            }.onFailure { err ->
                _uiState.update { state ->
                    if (state.activePreviewItem?.handle == targetHandle) {
                        state.copy(isLoadingPreview = false, errorMessage = "高清预览加载失败: ${err.message}")
                    } else {
                        state
                    }
                }
            }
        }
    }

    fun dismissPreview() {
        previewJob?.cancel()
        previewJob = null
        lutRenderJob?.cancel()
        _uiState.update {
            it.copy(
                activePreviewItem = null,
                previewBitmap = null,
                gradedPreviewBitmap = null,
                isShowingOriginal = false,
                isLoadingPreview = false,
            )
        }
    }

    fun downloadSingle(item: CameraMediaItem) {
        downloadItems(listOf(item))
    }

    fun downloadSelected() {
        val targets = _uiState.value.allMedia.filter { it.handle in _uiState.value.selectedHandles }
        downloadItems(targets)
    }

    private fun downloadItems(targets: List<CameraMediaItem>) {
        val active = session ?: return
        if (targets.isEmpty()) return

        viewModelScope.launch(Dispatchers.IO) {
            val cacheDir = File(getApplication<Application>().cacheDir, "nikon_dl").apply { mkdirs() }
            val snap = _uiState.value
            val activePreset = snap.selectedColorPreset
            val activeIntensity = snap.lutIntensity
            val shouldBakeLut = snap.bakePresetOnExport && activePreset.cubeDimension >= 2 && activeIntensity > 0.01f
            var successCount = 0
            var bakedCount = 0

            targets.forEachIndexed { idx, item ->
                runCatching {
                    val detail = if (item.sizeBytes == 0L) {
                        active.getObjectInfo(item.storageId, item.handle)
                    } else {
                        item
                    }
                    val tempDest = File(cacheDir, detail.filename)
                    val startedAt = System.nanoTime()
                    active.downloadFile(
                        handle = detail.handle,
                        filenameHint = detail.filename,
                        destPath = tempDest.absolutePath,
                        knownSizeBytes = detail.sizeBytes,
                    ) { done, total ->
                        val elapsedSec = ((System.nanoTime() - startedAt).coerceAtLeast(50_000_000L)) / 1e9
                        _uiState.update {
                            it.copy(
                                downloadProgress = TransferProgressState(
                                    filename = detail.filename,
                                    currentIndex = idx + 1,
                                    totalCount = targets.size,
                                    bytesDone = done,
                                    totalBytes = total,
                                    bytesPerSecond = done / elapsedSec,
                                )
                            )
                        }
                    }
                    saveToMediaStore(tempDest, detail)

                    if (shouldBakeLut && (
                            detail.kind == CameraMediaKind.JPEG ||
                                detail.kind == CameraMediaKind.RAW_NEF ||
                                detail.kind == CameraMediaKind.HEIF
                            )
                    ) {
                        var jpgBytes = if (detail.kind == CameraMediaKind.JPEG || detail.kind == CameraMediaKind.HEIF) {
                            runCatching {
                                ColorGradingEngine.renderJpegBytes(tempDest.readBytes(), activePreset, activeIntensity.toDouble())
                            }.getOrNull()
                        } else {
                            null
                        }
                        if (jpgBytes == null) {
                            val previewBytes = runCatching {
                                active.getLargePreview(detail.handle, detail.kind, detail.sizeBytes)
                            }.getOrNull()
                            if (previewBytes != null) {
                                jpgBytes = runCatching {
                                    ColorGradingEngine.renderJpegBytes(previewBytes, activePreset, activeIntensity.toDouble())
                                }.getOrNull()
                            }
                        }
                        if (jpgBytes != null) {
                            val stem = tempDest.nameWithoutExtension
                            val tag = sanitizeTag(activePreset.name)
                            val lutName = "${stem}_${tag}.jpg"
                            val lutTemp = File(cacheDir, lutName)
                            lutTemp.writeBytes(jpgBytes)
                            saveToMediaStore(lutTemp, detail.copy(kind = CameraMediaKind.JPEG, filename = lutName))
                            lutTemp.delete()
                            bakedCount++
                        }
                    }

                    tempDest.delete()
                    _uiState.update { state ->
                        state.copy(exportedHandles = state.exportedHandles + detail.handle)
                    }
                    successCount++
                }.onFailure { err ->
                    _uiState.update {
                        it.copy(errorMessage = "下载 ${item.filename} 失败: ${err.message}")
                    }
                }
            }

            _uiState.update {
                val msg = if (bakedCount > 0) {
                    "已导出 $successCount/${targets.size} 个原文件（另生成 $bakedCount 张「${activePreset.name}」套色 JPG）至 Pictures/NikonTransfer"
                } else {
                    "已成功导出 $successCount/${targets.size} 个文件到系统相册 Pictures/NikonTransfer"
                }
                it.copy(downloadProgress = null, statusMessage = msg)
            }
        }
    }

    // MARK: - 云创风 3D LUT 实时调色控制

    fun selectColorPreset(preset: ColorPresetItem) {
        _uiState.update {
            it.copy(
                selectedColorPreset = preset,
                isShowingOriginal = false,
                statusMessage = if (preset.cubeDimension >= 2) {
                    "已应用色彩预设「${preset.name}」(${(it.lutIntensity * 100).toInt()}%)"
                } else {
                    "已恢复相机原始色彩预览"
                },
            )
        }
        refreshGradedPreview()
    }

    fun updateLutIntensity(value: Float) {
        _uiState.update {
            it.copy(lutIntensity = value.coerceIn(0f, 1f), isShowingOriginal = false)
        }
        refreshGradedPreview()
    }

    fun toggleShowOriginal() {
        _uiState.update { it.copy(isShowingOriginal = !it.isShowingOriginal) }
    }

    fun setBakePresetOnExport(enabled: Boolean) {
        _uiState.update { it.copy(bakePresetOnExport = enabled) }
    }

    fun importCubeUri(uri: Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val (filename, bytes) = readDocumentBytes(uri, fallbackName = "custom.cube")
                val isNp3 = bytes.size >= 4 &&
                    bytes[0] == 0x4E.toByte() &&
                    bytes[1] == 0x43.toByte() &&
                    bytes[2] == 0x50.toByte() &&
                    bytes[3] == 0x00.toByte()
                val preset = if (isNp3) {
                    val parsed = bridge.parseNp3Preset(bytes)
                    val title = filename.substringBeforeLast('.').ifBlank { parsed.name }
                    ColorGradingEngine.fromNp3Preset(parsed, title)
                } else {
                    ColorGradingEngine.parseCubeBytes(bytes, filename)
                }
                _uiState.update { state ->
                    val nextList = state.colorPresets.filterNot { it.id == preset.id } + preset
                    state.copy(
                        colorPresets = nextList,
                        selectedColorPreset = preset,
                        isShowingOriginal = false,
                        statusMessage = if (isNp3) {
                            "已将尼康配方「${preset.name}」转为软件套色滤镜"
                        } else {
                            "已导入 .cube LUT「${preset.name}」"
                        },
                    )
                }
                refreshGradedPreview()
            }.onFailure { err ->
                _uiState.update { it.copy(errorMessage = "导入滤镜失败: ${err.message}") }
            }
        }
    }

    private fun refreshGradedPreview() {
        lutRenderJob?.cancel()
        val snap = _uiState.value
        val base = snap.previewBitmap
        val preset = snap.selectedColorPreset
        val intensity = snap.lutIntensity

        if (base == null || preset.cubeDimension < 2 || intensity <= 0.01f) {
            _uiState.update { it.copy(gradedPreviewBitmap = null) }
            return
        }

        lutRenderJob = viewModelScope.launch(Dispatchers.Default) {
            val rendered = ColorGradingEngine.renderBitmap(base, preset, intensity.toDouble())
            _uiState.update { current ->
                if (current.previewBitmap === base && current.selectedColorPreset.id == preset.id) {
                    current.copy(gradedPreviewBitmap = rendered)
                } else {
                    current
                }
            }
        }
    }

    // MARK: - Z7 II 机身 C1–C9 优化校准无线管理

    fun openPcDialog() {
        _uiState.update { it.copy(isPcDialogOpen = true) }
        if (session != null && !_uiState.value.isPcBusy) {
            refreshPictureControlSlots()
        }
    }

    fun dismissPcDialog() {
        _uiState.update { it.copy(isPcDialogOpen = false) }
    }

    fun selectPcSlot(slotIndex: Int) {
        _uiState.update { it.copy(selectedPcSlotIndex = slotIndex) }
    }

    fun refreshPictureControlSlots() {
        val active = session
        if (active == null) {
            _uiState.update { it.copy(pcStatusMessage = "请先连接尼康相机后再读取 C1–C9 槽位") }
            return
        }
        _uiState.update { it.copy(isPcBusy = true, pcStatusMessage = "正在通过 PTP/IP 读取机身 C1–C9 优化校准...") }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val slots = active.listPictureControlSlots()
                val used = slots.count { !it.isEmpty }
                _uiState.update {
                    it.copy(
                        isPcBusy = false,
                        pcSlots = slots,
                        pcStatusMessage = "读取完成：当前已使用 $used/9 个自定义优化校准槽位",
                    )
                }
            }.onFailure { err ->
                _uiState.update { it.copy(isPcBusy = false, pcStatusMessage = "读取机身槽位失败: ${err.message}") }
            }
        }
    }

    fun importNp3Uri(uri: Uri) {
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val (filename, bytes) = readDocumentBytes(uri, fallbackName = "preset.NP3")
                val parsed = bridge.parseNp3Preset(bytes)
                val title = filename.substringBeforeLast('.').ifBlank { parsed.name }
                val preset = ColorGradingEngine.fromNp3Preset(parsed, title)
                _uiState.update { state ->
                    val nextList = state.colorPresets.filterNot { it.id == preset.id } + preset
                    state.copy(
                        loadedNp3 = parsed,
                        colorPresets = nextList,
                        selectedColorPreset = preset,
                        isShowingOriginal = false,
                        pcStatusMessage = "已解析 .NP3「${parsed.name}」(v${parsed.version})并生成套色滤镜，可预览或写入机身",
                    )
                }
                refreshGradedPreview()
            }.onFailure { err ->
                _uiState.update { it.copy(pcStatusMessage = "解析 .NP3 失败: ${err.message}") }
            }
        }
    }

    fun writeBuiltinPcToSlot(recipe: BuiltinCameraPcPreset, slotIndex: Int) {
        val active = session
        if (active == null) {
            _uiState.update { it.copy(pcStatusMessage = "请先连接相机后再写入机身") }
            return
        }
        _uiState.update { it.copy(isPcBusy = true, pcStatusMessage = "正在将「${recipe.cameraName}」写入 C$slotIndex...") }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val dataset = bridge.buildBuiltinPcDataset(
                    name = recipe.cameraName,
                    baseId = recipe.baseId,
                    sharpening = recipe.sharpening,
                    clarity = recipe.clarity,
                    contrast = recipe.contrast,
                    brightness = recipe.brightness,
                    saturation = recipe.saturation,
                    hue = recipe.hue,
                )
                val updated = active.writePictureControlSlot(slotIndex, dataset)
                _uiState.update { state ->
                    state.copy(
                        isPcBusy = false,
                        pcSlots = state.pcSlots.map { if (it.slotIndex == slotIndex) updated else it },
                        pcStatusMessage = "成功写入 C$slotIndex：「${updated.name}」",
                    )
                }
            }.onFailure { err ->
                _uiState.update { it.copy(isPcBusy = false, pcStatusMessage = "写入 C$slotIndex 失败: ${err.message}") }
            }
        }
    }

    fun writeLoadedNp3ToSlot(slotIndex: Int) {
        val np3 = _uiState.value.loadedNp3 ?: return
        val active = session
        if (active == null) {
            _uiState.update { it.copy(pcStatusMessage = "请先连接相机后再写入机身") }
            return
        }
        _uiState.update { it.copy(isPcBusy = true, pcStatusMessage = "正在将「${np3.name}」写入 C$slotIndex...") }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                val updated = active.writePictureControlSlot(slotIndex, np3.dataset)
                _uiState.update { state ->
                    state.copy(
                        isPcBusy = false,
                        pcSlots = state.pcSlots.map { if (it.slotIndex == slotIndex) updated else it },
                        pcStatusMessage = "成功写入 C$slotIndex：「${updated.name}」",
                    )
                }
            }.onFailure { err ->
                _uiState.update { it.copy(isPcBusy = false, pcStatusMessage = "写入 C$slotIndex 失败: ${err.message}") }
            }
        }
    }

    fun clearPcSlot(slotIndex: Int) {
        val active = session
        if (active == null) {
            _uiState.update { it.copy(pcStatusMessage = "请先连接相机后再清空槽位") }
            return
        }
        _uiState.update { it.copy(isPcBusy = true, pcStatusMessage = "正在清空 C$slotIndex...") }
        viewModelScope.launch(Dispatchers.IO) {
            runCatching {
                active.deletePictureControlSlot(slotIndex)
                val emptySlot = PictureControlSlot(
                    slotIndex = slotIndex,
                    slotId = 200L + slotIndex,
                    isEmpty = true,
                    name = "C$slotIndex 空槽位",
                    baseId = 0,
                    hasCustomCurve = false,
                )
                _uiState.update { state ->
                    state.copy(
                        isPcBusy = false,
                        pcSlots = state.pcSlots.map { if (it.slotIndex == slotIndex) emptySlot else it },
                        pcStatusMessage = "已清空相机 C$slotIndex",
                    )
                }
            }.onFailure { err ->
                _uiState.update { it.copy(isPcBusy = false, pcStatusMessage = "清空 C$slotIndex 失败: ${err.message}") }
            }
        }
    }

    private fun readDocumentBytes(uri: Uri, fallbackName: String): Pair<String, ByteArray> {
        val resolver = getApplication<Application>().contentResolver
        var displayName = fallbackName
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val idx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (idx >= 0) {
                    cursor.getString(idx)?.takeIf { it.isNotBlank() }?.let { displayName = it }
                }
            }
        }
        val bytes = resolver.openInputStream(uri)?.use { it.readBytes() }
            ?: throw IllegalStateException("无法读取所选文件")
        return displayName to bytes
    }

    private fun sanitizeTag(raw: String): String {
        val cleaned = raw.replace(Regex("[^\\p{L}\\p{N}_-]"), "_").trim('_')
        return cleaned.ifEmpty { "LUT" }.take(24)
    }

    fun cancelDownload() {
        session?.cancelTransfer()
    }

    fun disconnect() {
        resetThumbnailQueues()
        session?.close()
        session = null
        discovery.clearNetworkBinding()
        _uiState.update {
            it.copy(
                connectedCameraName = null,
                storages = emptyList(),
                selectedStorageId = null,
                allMedia = emptyList(),
                selectedHandles = emptySet(),
                thumbnails = emptyMap(),
                failedThumbnails = emptySet(),
                activePreviewItem = null,
                previewBitmap = null,
                gradedPreviewBitmap = null,
                isShowingOriginal = false,
                isPcDialogOpen = false,
                pcSlots = defaultPlaceholderPcSlots(),
                pcStatusMessage = "连接相机后可无线读写机身 C1–C9 优化校准",
                statusMessage = "已断开连接",
            )
        }
    }

    override fun onCleared() {
        super.onCleared()
        discovery.stopMdnsDiscovery()
        disconnect()
    }

    private fun decodeSampledBitmapWithExif(bytes: ByteArray, maxDim: Int): Bitmap? {
        val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(bytes, 0, bytes.size, bounds)
        var sampleSize = 1
        while ((bounds.outWidth / sampleSize) > maxDim * 2 || (bounds.outHeight / sampleSize) > maxDim * 2) {
            sampleSize *= 2
        }
        val opts = BitmapFactory.Options().apply { inSampleSize = sampleSize }
        val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null

        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(bytes)).getAttributeInt(
                ExifInterface.TAG_ORIENTATION,
                ExifInterface.ORIENTATION_NORMAL,
            )
        }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)

        val degrees = when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90f
            ExifInterface.ORIENTATION_ROTATE_180 -> 180f
            ExifInterface.ORIENTATION_ROTATE_270 -> 270f
            else -> 0f
        }
        if (degrees == 0f) return bmp
        val matrix = Matrix().apply { postRotate(degrees) }
        return Bitmap.createBitmap(bmp, 0, 0, bmp.width, bmp.height, matrix, true)
    }

    private suspend fun saveToMediaStore(srcFile: File, item: CameraMediaItem) = withContext(Dispatchers.IO) {
        val resolver = getApplication<Application>().contentResolver
        val isVideo = item.kind == CameraMediaKind.VIDEO
        val collection = if (isVideo) {
            MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        } else {
            MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        }

        val mime = when (item.kind) {
            CameraMediaKind.RAW_NEF -> "image/x-nikon-nef"
            CameraMediaKind.JPEG -> "image/jpeg"
            CameraMediaKind.HEIF -> "image/heif"
            CameraMediaKind.VIDEO -> "video/quicktime"
            CameraMediaKind.OTHER -> "application/octet-stream"
        }

        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, item.filename)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
                val baseDir = if (isVideo) Environment.DIRECTORY_MOVIES else Environment.DIRECTORY_PICTURES
                put(MediaStore.MediaColumns.RELATIVE_PATH, "$baseDir/NikonTransfer")
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
        }

        val uri = resolver.insert(collection, values) ?: return@withContext
        resolver.openOutputStream(uri)?.use { out ->
            srcFile.inputStream().use { input -> input.copyTo(out) }
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            values.clear()
            values.put(MediaStore.MediaColumns.IS_PENDING, 0)
            resolver.update(uri, values, null, null)
        }
    }

    private fun mergeDiscovered(incoming: List<DiscoveredCamera>) {
        _uiState.update { state ->
            val map = state.discoveredCameras.associateBy { it.id }.toMutableMap()
            incoming.forEach { map[it.id] = it }
            state.copy(discoveredCameras = map.values.sortedBy { it.name })
        }
    }

    private fun loadOrGenerateGuid(): String {
        val saved = prefs.getString(KEY_INITIATOR_GUID, null)
        if (!saved.isNullOrBlank() && saved.length == 32) return saved
        val fresh = UUID.randomUUID().toString().replace("-", "").lowercase()
        prefs.edit().putString(KEY_INITIATOR_GUID, fresh).apply()
        return fresh
    }

    private companion object {
        const val KEY_INITIATOR_GUID = "initiator_guid_hex"
    }
}
