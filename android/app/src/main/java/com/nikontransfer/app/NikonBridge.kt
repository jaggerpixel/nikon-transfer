package com.nikontransfer.app

enum class CameraMediaKind(val badge: String) {
    RAW_NEF("NEF"),
    JPEG("JPG"),
    VIDEO("MOV"),
    HEIF("HIF"),
    OTHER("FILE"),
}

data class StorageSlot(
    val storageId: Long,
    val description: String,
    val maxCapacityBytes: Long,
    val freeSpaceBytes: Long,
)

data class CameraMediaItem(
    val handle: Long,
    val storageId: Long,
    val kind: CameraMediaKind,
    val filename: String,
    val sizeBytes: Long,
    val capturedAtText: String?,
)

data class CameraPairingResult(
    val pinHint: String?,
    val initiatorGuidHex: String,
    val cameraGuidHex: String,
)

data class PictureControlSlot(
    val slotIndex: Int,
    val slotId: Long,
    val isEmpty: Boolean,
    val name: String,
    val baseId: Int,
    val hasCustomCurve: Boolean,
)

data class ParsedNp3Preset(
    val name: String,
    val version: String,
    val baseId: Int,
    val isFlexibleColor: Boolean,
    val dataset: ByteArray,
    val contrast: Int,
    val brightness: Int,
    val saturation: Int,
    val hue: Int,
    val sharpening: Int,
    val clarity: Int,
    val lut17Rgb: FloatArray,
    val warnings: List<String>,
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is ParsedNp3Preset) return false
        return name == other.name && dataset.contentEquals(other.dataset) && lut17Rgb.contentEquals(other.lut17Rgb)
    }

    override fun hashCode(): Int = name.hashCode() * 31 + dataset.contentHashCode()
}

interface NikonSessionHandle {
    val cameraName: String
    val cameraGuidHex: String
    val initiatorGuidHex: String

    fun runPairing(): CameraPairingResult
    fun listStorages(): List<StorageSlot>
    fun listMedia(storageId: Long): List<CameraMediaItem>
    fun getObjectInfo(storageId: Long, handle: Long): CameraMediaItem
    fun getThumbnail(handle: Long): ByteArray
    fun getHdThumbnail(handle: Long, kind: CameraMediaKind, totalSizeBytes: Long): ByteArray
    fun getLargePreview(handle: Long, kind: CameraMediaKind, totalSizeBytes: Long): ByteArray
    fun getNefEmbeddedPreview(handle: Long, totalSizeBytes: Long): ByteArray
    fun listPictureControlSlots(): List<PictureControlSlot>
    fun writePictureControlSlot(slotIndex: Int, dataset: ByteArray): PictureControlSlot
    fun deletePictureControlSlot(slotIndex: Int)
    fun downloadFile(
        handle: Long,
        filenameHint: String,
        destPath: String,
        knownSizeBytes: Long,
        onProgress: (bytesDone: Long, totalBytes: Long) -> Unit,
    ): Long

    fun cancelTransfer()
    fun close()
}

interface NikonBridge {
    fun probeApGateways(timeoutMs: Int = 800): List<DiscoveredCamera>
    fun parseNp3Preset(bytes: ByteArray): ParsedNp3Preset
    fun buildBuiltinPcDataset(
        name: String,
        baseId: Int,
        sharpening: Int,
        clarity: Int,
        contrast: Int,
        brightness: Int,
        saturation: Int,
        hue: Int,
    ): ByteArray
    fun connect(
        host: String,
        port: Int,
        initiatorGuidHex: String,
        hostName: String,
    ): NikonSessionHandle
}

/**
 * 根据是否已通过 `./scripts/build_android.sh` 生成原生库与 UniFFI 绑定，
 * Gradle sourceSet 会自动选择 `src/ffi/java`（真实引擎）或 `src/stub/java`（UI 开发占位）。
 */
object DefaultNikonBridge : NikonBridge by NikonBridgeProvider.create()
