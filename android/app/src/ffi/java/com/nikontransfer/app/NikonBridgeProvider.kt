package com.nikontransfer.app

import uniffi.nikon_ffi.FfiMediaItem
import uniffi.nikon_ffi.FfiMediaKind
import uniffi.nikon_ffi.FfiPictureControlSlot
import uniffi.nikon_ffi.FfiServiceMode
import uniffi.nikon_ffi.FfiTransferListener
import uniffi.nikon_ffi.NikonTransferClient
import uniffi.nikon_ffi.makeBuiltinPcDataset as ffiMakeBuiltinPcDataset
import uniffi.nikon_ffi.parseNp3Preset as ffiParseNp3Preset
import uniffi.nikon_ffi.probeApGateways as ffiProbeApGateways

/**
 * 真实 UniFFI 原生引擎适配器（当 `./scripts/build_android.sh` 生成绑定与 .so 后自动启用）
 */
object NikonBridgeProvider {
    fun create(): NikonBridge = UniFfiNikonBridge
}

private object UniFfiNikonBridge : NikonBridge {
    override fun probeApGateways(timeoutMs: Int): List<DiscoveredCamera> {
        return ffiProbeApGateways(timeoutMs.toUInt()).map { ep ->
            val mode = when (ep.mode) {
                FfiServiceMode.PAIRING -> CameraMode.PAIRING
                FfiServiceMode.CONTROL_OR_TRANSFER -> CameraMode.TRANSFER
                FfiServiceMode.UNKNOWN -> CameraMode.UNKNOWN
            }
            DiscoveredCamera(
                name = ep.name,
                host = ep.host,
                port = ep.port.toInt(),
                guid = ep.guid,
                mode = mode,
                isApFallback = ep.isApFallback,
            )
        }
    }

    override fun parseNp3Preset(bytes: ByteArray): ParsedNp3Preset {
        val res = ffiParseNp3Preset(bytes)
        return ParsedNp3Preset(
            name = res.name,
            version = res.version,
            baseId = res.baseId.toInt(),
            isFlexibleColor = res.isFlexibleColor,
            dataset = res.dataset,
            contrast = res.contrast.toInt(),
            brightness = res.brightness.toInt(),
            saturation = res.saturation.toInt(),
            hue = res.hue.toInt(),
            sharpening = res.sharpening.toInt(),
            clarity = res.clarity.toInt(),
            lut17Rgb = res.lut17Rgb.toFloatArray(),
            warnings = res.warnings,
        )
    }

    override fun buildBuiltinPcDataset(
        name: String,
        baseId: Int,
        sharpening: Int,
        clarity: Int,
        contrast: Int,
        brightness: Int,
        saturation: Int,
        hue: Int,
    ): ByteArray {
        return ffiMakeBuiltinPcDataset(
            name = name,
            baseId = baseId.toUShort(),
            sharpening = sharpening.toByte(),
            clarity = clarity.toByte(),
            contrast = contrast.toByte(),
            brightness = brightness.toByte(),
            saturation = saturation.toByte(),
            hue = hue.toByte(),
        )
    }

    override fun connect(
        host: String,
        port: Int,
        initiatorGuidHex: String,
        hostName: String,
    ): NikonSessionHandle {
        val client = NikonTransferClient.connect(
            host = host,
            port = port.toUShort(),
            initiatorGuidHex = initiatorGuidHex,
            hostName = hostName,
            timeoutMs = 10_000u,
        )
        return UniFfiSessionAdapter(client)
    }
}

private class UniFfiSessionAdapter(
    private val client: NikonTransferClient,
) : NikonSessionHandle {
    override val cameraName: String get() = client.cameraName()
    override val cameraGuidHex: String get() = client.cameraGuidHex()
    override val initiatorGuidHex: String get() = client.initiatorGuidHex()

    override fun runPairing(): CameraPairingResult {
        val res = client.runPairing()
        return CameraPairingResult(
            pinHint = res.pinHint,
            initiatorGuidHex = res.initiatorGuidHex,
            cameraGuidHex = res.cameraGuidHex,
        )
    }

    override fun listStorages(): List<StorageSlot> {
        return client.listStorages().map { s ->
            StorageSlot(
                storageId = s.storageId.toLong(),
                description = s.description,
                maxCapacityBytes = s.maxCapacityBytes.toLong(),
                freeSpaceBytes = s.freeSpaceBytes.toLong(),
            )
        }
    }

    override fun listMedia(storageId: Long): List<CameraMediaItem> {
        return client.listMedia(storageId.toUInt()).map(::mapMedia)
    }

    override fun getObjectInfo(storageId: Long, handle: Long): CameraMediaItem {
        return mapMedia(client.getObjectInfo(storageId.toUInt(), handle.toUInt()))
    }

    override fun getThumbnail(handle: Long): ByteArray {
        return client.getThumbnail(handle.toUInt())
    }

    override fun getHdThumbnail(handle: Long, kind: CameraMediaKind, totalSizeBytes: Long): ByteArray {
        return client.getHdThumbnail(handle.toUInt(), toFfiKind(kind), totalSizeBytes.toULong())
    }

    override fun getLargePreview(handle: Long, kind: CameraMediaKind, totalSizeBytes: Long): ByteArray {
        return client.getLargePreview(handle.toUInt(), toFfiKind(kind), totalSizeBytes.toULong())
    }

    override fun getNefEmbeddedPreview(handle: Long, totalSizeBytes: Long): ByteArray {
        return client.getNefEmbeddedPreview(handle.toUInt(), totalSizeBytes.toULong())
    }

    override fun listPictureControlSlots(): List<PictureControlSlot> {
        return client.listPictureControlSlots().map(::mapSlot)
    }

    override fun writePictureControlSlot(slotIndex: Int, dataset: ByteArray): PictureControlSlot {
        return mapSlot(client.writePictureControlSlot(slotIndex.toUByte(), dataset))
    }

    override fun deletePictureControlSlot(slotIndex: Int) {
        client.deletePictureControlSlot(slotIndex.toUByte())
    }

    override fun downloadFile(
        handle: Long,
        filenameHint: String,
        destPath: String,
        knownSizeBytes: Long,
        onProgress: (bytesDone: Long, totalBytes: Long) -> Unit,
    ): Long {
        val listener = object : FfiTransferListener {
            override fun onProgress(handle: UInt, bytesDone: ULong, totalBytes: ULong) {
                onProgress(bytesDone.toLong(), totalBytes.toLong())
            }
        }
        return client.downloadFile(
            handle = handle.toUInt(),
            filenameHint = filenameHint,
            destPath = destPath,
            knownSizeBytes = knownSizeBytes.toULong(),
            listener = listener,
        ).toLong()
    }

    override fun cancelTransfer() {
        client.cancelTransfer()
    }

    override fun close() {
        runCatching { client.disconnect() }
        client.close()
    }

    private fun toFfiKind(kind: CameraMediaKind): FfiMediaKind = when (kind) {
        CameraMediaKind.RAW_NEF -> FfiMediaKind.RAW_NEF
        CameraMediaKind.JPEG -> FfiMediaKind.JPEG
        CameraMediaKind.VIDEO -> FfiMediaKind.VIDEO
        CameraMediaKind.HEIF -> FfiMediaKind.HEIF
        CameraMediaKind.OTHER -> FfiMediaKind.OTHER
    }

    private fun mapMedia(m: FfiMediaItem): CameraMediaItem {
        val kind = when (m.kind) {
            FfiMediaKind.RAW_NEF -> CameraMediaKind.RAW_NEF
            FfiMediaKind.JPEG -> CameraMediaKind.JPEG
            FfiMediaKind.VIDEO -> CameraMediaKind.VIDEO
            FfiMediaKind.HEIF -> CameraMediaKind.HEIF
            FfiMediaKind.OTHER -> CameraMediaKind.OTHER
        }
        return CameraMediaItem(
            handle = m.handle.toLong(),
            storageId = m.storageId.toLong(),
            kind = kind,
            filename = m.filename,
            sizeBytes = m.sizeBytes.toLong(),
            capturedAtText = m.capturedAtText,
        )
    }

    private fun mapSlot(s: FfiPictureControlSlot): PictureControlSlot = PictureControlSlot(
        slotIndex = s.slotIndex.toInt(),
        slotId = s.slotId.toLong(),
        isEmpty = s.isEmpty,
        name = s.name,
        baseId = s.baseId.toInt(),
        hasCustomCurve = s.hasCustomCurve,
    )
}
