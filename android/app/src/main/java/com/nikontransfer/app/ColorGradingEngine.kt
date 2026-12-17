package com.nikontransfer.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Matrix
import android.media.ExifInterface
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import kotlin.math.abs
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt

/**
 * Android 端 3D LUT 色彩预设数据模型
 */
data class ColorPresetItem(
    val id: String,
    val name: String,
    val subtitle: String,
    val cubeDimension: Int,
    /** RGBA 紧密排列，长度 = cubeDimension^3 * 3（RGB 范围 0f..1f） */
    val rgbData: FloatArray,
    val isBuiltin: Boolean,
) {
    override fun equals(other: Any?): Boolean {
        if (this === other) return true
        if (other !is ColorPresetItem) return false
        return id == other.id && cubeDimension == other.cubeDimension
    }

    override fun hashCode(): Int = id.hashCode() * 31 + cubeDimension

    companion object {
        val ORIGINAL = ColorPresetItem(
            id = "builtin.original",
            name = "相机原图",
            subtitle = "不叠加软件调色",
            cubeDimension = 0,
            rgbData = FloatArray(0),
            isBuiltin = true,
        )
    }
}

/**
 * Android 端纯 Kotlin 3D LUT 调色引擎（支持内置 6 款云创风与标准 .cube 导入、三线性插值与 JPG 烘培）
 */
object ColorGradingEngine {

    val builtinPresets: List<ColorPresetItem> by lazy {
        listOf(
            ColorPresetItem.ORIGINAL,
            buildPreset(
                id = "builtin.airy",
                name = "日系空气感",
                subtitle = "通透高光 · 清冷蓝绿 · 柔和肤色",
                dim = 17,
            ) { r, g, b ->
                val lift = 0.055f
                var rr = r.pow(0.88f) * 0.92f + lift * 0.85f
                var gg = g.pow(0.90f) * 0.98f + lift * 1.15f
                var bb = b.pow(0.85f) * 1.05f + lift * 1.45f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.78f)
                gg = mix(lum, gg, 0.84f)
                bb = mix(lum, bb, 0.94f)
                floatArrayOf(sCurve(rr, 0.06f), sCurve(gg, 0.08f), sCurve(bb, 0.04f))
            },
            buildPreset(
                id = "builtin.kodak_warm",
                name = "Kodak 暖阳胶片",
                subtitle = "琥珀高光 · 柔和暗部 · 黄金人像",
                dim = 17,
            ) { r, g, b ->
                val cr = sCurve(r, 0.26f)
                val cg = sCurve(g, 0.22f)
                val cb = sCurve(b, 0.18f)
                val lum = 0.299f * cr + 0.587f * cg + 0.114f * cb
                val sh = max(0f, 1f - lum * 1.5f)
                val rr = min(1f, cr * 1.10f + 0.04f - 0.015f * sh)
                val gg = min(1f, cg * 1.01f + 0.02f)
                val bb = max(0f, cb * 0.78f + 0.04f * sh)
                val nLum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                floatArrayOf(mix(nLum, rr, 1.16f), mix(nLum, gg, 1.08f), mix(nLum, bb, 0.88f))
            },
            buildPreset(
                id = "builtin.classic_chrome",
                name = "经典负片",
                subtitle = "电影叙事感 · 内敛饱和 · 青蓝阴影",
                dim = 17,
            ) { r, g, b ->
                var rr = sCurve(r, 0.36f)
                var gg = sCurve(g, 0.32f)
                var bb = sCurve(b, 0.26f)
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.68f)
                gg = mix(lum, gg, 0.76f)
                bb = mix(lum, bb, 0.82f)
                val shadowW = max(0f, 1f - lum * 1.6f)
                val highW = max(0f, (lum - 0.45f) * 1.6f)
                rr = rr + 0.04f * highW - 0.04f * shadowW
                gg = gg + 0.02f * highW + 0.01f * shadowW
                bb = min(1f, bb + 0.07f * shadowW - 0.04f * highW)
                floatArrayOf(rr, gg, bb)
            },
            buildPreset(
                id = "builtin.teal_orange",
                name = "青橙电影感",
                subtitle = "青色暗部 · 暖橙高光与肤色",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val shadow = max(0f, (0.58f - lum) / 0.58f)
                val highlight = max(0f, (lum - 0.35f) / 0.65f)
                val rr = sCurve(r * 0.96f + 0.16f * highlight - 0.12f * shadow, 0.32f)
                val gg = sCurve(g * 0.98f + 0.04f * highlight + 0.04f * shadow, 0.28f)
                val bb = sCurve(b * 0.96f - 0.17f * highlight + 0.18f * shadow, 0.30f)
                val nLum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                floatArrayOf(mix(nLum, rr, 1.15f), mix(nLum, gg, 1.05f), mix(nLum, bb, 1.15f))
            },
            buildPreset(
                id = "builtin.leica_mono",
                name = "银盐高反差黑白",
                subtitle = "深沉黑位 · 细腻灰阶 · 街头纪实",
                dim = 17,
            ) { r, g, b ->
                val y = 0.36f * r + 0.54f * g + 0.10f * b
                val crisp = sCurve(y, 0.55f)
                floatArrayOf(crisp, crisp * 0.99f, crisp * 0.97f)
            },
            buildPreset(
                id = "builtin.cinestill_800t",
                name = "CineStill 800T",
                subtitle = "霓虹夜景 · 青绿底调 · 暖红高光",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val sh = max(0f, (0.55f - lum) / 0.55f)
                val hi = max(0f, (lum - 0.50f) / 0.50f)
                val rr = sCurve(r * 0.88f + 0.20f * hi - 0.09f * sh, 0.28f)
                val gg = sCurve(g * 0.99f + 0.02f * hi + 0.06f * sh, 0.24f)
                val bb = sCurve(b * 1.06f - 0.08f * hi + 0.14f * sh, 0.22f)
                floatArrayOf(rr, gg, bb)
            },
            buildPreset(
                id = "builtin.portra_400",
                name = "Portra 400",
                subtitle = "奶油肤色 · 温和粉调 · 柔和太阳感",
                dim = 17,
            ) { r, g, b ->
                val lift = 0.038f
                var rr = r.pow(0.90f) * 1.06f + lift
                var gg = g.pow(0.94f) * 0.98f + lift * 0.95f
                var bb = b.pow(0.96f) * 0.88f + lift * 1.15f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.92f)
                gg = mix(lum, gg, 0.88f)
                bb = mix(lum, bb, 0.84f)
                floatArrayOf(sCurve(rr, 0.16f), sCurve(gg, 0.16f), sCurve(bb, 0.12f))
            },
            buildPreset(
                id = "builtin.pro400h",
                name = "Fuji Pro 400H",
                subtitle = "日系清透 · 青绿草木 · 通透灰阶",
                dim = 17,
            ) { r, g, b ->
                val lift = 0.045f
                var rr = r * 0.89f + lift * 0.8f
                var gg = g.pow(0.94f) * 1.04f + lift * 1.25f
                var bb = b.pow(0.93f) * 1.02f + lift * 1.2f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.82f)
                gg = mix(lum, gg, 0.94f)
                bb = mix(lum, bb, 0.92f)
                floatArrayOf(sCurve(rr, 0.12f), sCurve(gg, 0.12f), sCurve(bb, 0.08f))
            },
            buildPreset(
                id = "builtin.hk_wong",
                name = "港风胶片绿",
                subtitle = "90s 胶片叙事 · 黄绿暗部 · 怀旧肌理",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val sh = max(0f, (0.60f - lum) / 0.60f)
                val rr = sCurve(r * 0.92f + 0.02f - 0.05f * sh, 0.28f)
                val gg = sCurve(g * 1.07f + 0.045f + 0.08f * sh, 0.30f)
                val bb = sCurve(b * 0.78f + 0.02f * sh, 0.22f)
                val nLum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                floatArrayOf(mix(nLum, rr, 0.88f), mix(nLum, gg, 0.96f), mix(nLum, bb, 0.78f))
            },
        )
    }

    /**
     * 将从 `.NP3`/`.NCP` 转换出的 17³ RGB 浮点数组包装成可直接套色/导出的滤镜预设
     */
    fun fromNp3Preset(parsed: ParsedNp3Preset, displayTitle: String = parsed.name): ColorPresetItem {
        val dim = 17
        val expected = dim * dim * dim * 3
        require(parsed.lut17Rgb.size == expected) { "NP3 3D LUT 数据长度无效" }
        return ColorPresetItem(
            id = "np3.$displayTitle.${abs(parsed.dataset.contentHashCode())}",
            name = displayTitle,
            subtitle = "尼康云创 .NP3 配方 (${parsed.version})",
            cubeDimension = dim,
            rgbData = parsed.lut17Rgb,
            isBuiltin = false,
        )
    }

    /**
     * 解析标准 Adobe `.cube` 3D LUT 文件
     */
    fun parseCubeBytes(bytes: ByteArray, filename: String): ColorPresetItem {
        if (bytes.size >= 4 && bytes[0] == 0x4E.toByte() && bytes[1] == 0x43.toByte() && bytes[2] == 0x50.toByte() && bytes[3] == 0x00.toByte()) {
            throw IllegalArgumentException("这是尼康 .NP3 优化校准配方，请在「机身 C1–C9 -> 导入 .NP3」中加载")
        }
        val text = bytes.decodeToString().removePrefix("\uFEFF")
        var title = filename.removeSuffix(".cube").removeSuffix(".CUBE")
        var dim = 0
        var domMinR = 0f
        var domMinG = 0f
        var domMinB = 0f
        var domMaxR = 1f
        var domMaxG = 1f
        var domMaxB = 1f
        val samples = ArrayList<Float>()

        for (rawLine in text.lineSequence()) {
            val line = rawLine.trim()
            if (line.isEmpty() || line.startsWith("#")) continue
            when {
                line.startsWith("TITLE") -> {
                    val cleaned = line.removePrefix("TITLE").trim().trim('"')
                    if (cleaned.isNotEmpty()) title = cleaned
                }
                line.startsWith("LUT_3D_SIZE") -> {
                    val parts = line.split(Regex("\\s+"))
                    if (parts.size >= 2) dim = parts[1].toIntOrNull() ?: 0
                }
                line.startsWith("DOMAIN_MIN") -> {
                    val vals = line.split(Regex("\\s+")).drop(1).mapNotNull { it.toFloatOrNull() }
                    if (vals.size == 3) {
                        domMinR = vals[0]
                        domMinG = vals[1]
                        domMinB = vals[2]
                    }
                }
                line.startsWith("DOMAIN_MAX") -> {
                    val vals = line.split(Regex("\\s+")).drop(1).mapNotNull { it.toFloatOrNull() }
                    if (vals.size == 3) {
                        domMaxR = vals[0]
                        domMaxG = vals[1]
                        domMaxB = vals[2]
                    }
                }
                line.startsWith("LUT_1D_SIZE") -> {
                    throw IllegalArgumentException("暂仅支持 3D LUT (.cube 中包含 LUT_3D_SIZE)")
                }
                else -> {
                    val nums = line.split(Regex("\\s+")).mapNotNull { it.toFloatOrNull() }
                    if (nums.size == 3) {
                        val nr = ((nums[0] - domMinR) / max(domMaxR - domMinR, 1e-5f)).coerceIn(0f, 1f)
                        val ng = ((nums[1] - domMinG) / max(domMaxG - domMinG, 1e-5f)).coerceIn(0f, 1f)
                        val nb = ((nums[2] - domMinB) / max(domMaxB - domMinB, 1e-5f)).coerceIn(0f, 1f)
                        samples.add(nr)
                        samples.add(ng)
                        samples.add(nb)
                    }
                }
            }
        }

        require(dim in 2..128) { "LUT_3D_SIZE 无效: $dim" }
        val expectedFloats = dim * dim * dim * 3
        require(samples.size == expectedFloats) {
            ".cube 采样点数量不匹配（期望 ${dim * dim * dim}，实际 ${samples.size / 3}）"
        }

        return ColorPresetItem(
            id = "cube.$filename.${abs(filename.hashCode())}",
            name = title,
            subtitle = "外部 .cube 3D LUT ($dim³)",
            cubeDimension = dim,
            rgbData = samples.toFloatArray(),
            isBuiltin = false,
        )
    }

    /**
     * 对 Bitmap 应用 3D LUT 三线性插值（不可变输出）
     */
    fun renderBitmap(
        source: Bitmap,
        preset: ColorPresetItem,
        intensity: Double,
    ): Bitmap {
        val alpha = intensity.toFloat().coerceIn(0f, 1f)
        if (preset.cubeDimension < 2 || preset.rgbData.isEmpty() || alpha <= 0.01f) {
            return source
        }

        val safeSource = if (source.config == Bitmap.Config.ARGB_8888) {
            source
        } else {
            source.copy(Bitmap.Config.ARGB_8888, false)
        }
        val w = safeSource.width
        val h = safeSource.height
        val pixels = IntArray(w * h)
        safeSource.getPixels(pixels, 0, w, 0, 0, w, h)

        val dim = preset.cubeDimension
        val cube = preset.rgbData
        val maxIdx = (dim - 1).toFloat()
        val dimSq = dim * dim
        val inv255 = 1f / 255f

        for (i in pixels.indices) {
            val c = pixels[i]
            val a = c and -0x1000000
            val sr = ((c ushr 16) and 0xFF) * inv255
            val sg = ((c ushr 8) and 0xFF) * inv255
            val sb = (c and 0xFF) * inv255

            val rf = sr * maxIdx
            val gf = sg * maxIdx
            val bf = sb * maxIdx

            val r0 = min(dim - 2, floor(rf).toInt())
            val g0 = min(dim - 2, floor(gf).toInt())
            val b0 = min(dim - 2, floor(bf).toInt())
            val r1 = r0 + 1
            val g1 = g0 + 1
            val b1 = b0 + 1

            val tr = rf - r0
            val tg = gf - g0
            val tb = bf - b0

            val i000 = (b0 * dimSq + g0 * dim + r0) * 3
            val i100 = (b0 * dimSq + g0 * dim + r1) * 3
            val i010 = (b0 * dimSq + g1 * dim + r0) * 3
            val i110 = (b0 * dimSq + g1 * dim + r1) * 3
            val i001 = (b1 * dimSq + g0 * dim + r0) * 3
            val i101 = (b1 * dimSq + g0 * dim + r1) * 3
            val i011 = (b1 * dimSq + g1 * dim + r0) * 3
            val i111 = (b1 * dimSq + g1 * dim + r1) * 3

            val w000 = (1f - tr) * (1f - tg) * (1f - tb)
            val w100 = tr * (1f - tg) * (1f - tb)
            val w010 = (1f - tr) * tg * (1f - tb)
            val w110 = tr * tg * (1f - tb)
            val w001 = (1f - tr) * (1f - tg) * tb
            val w101 = tr * (1f - tg) * tb
            val w011 = (1f - tr) * tg * tb
            val w111 = tr * tg * tb

            val lr = cube[i000] * w000 + cube[i100] * w100 + cube[i010] * w010 + cube[i110] * w110 +
                cube[i001] * w001 + cube[i101] * w101 + cube[i011] * w011 + cube[i111] * w111
            val lg = cube[i000 + 1] * w000 + cube[i100 + 1] * w100 + cube[i010 + 1] * w010 + cube[i110 + 1] * w110 +
                cube[i001 + 1] * w001 + cube[i101 + 1] * w101 + cube[i011 + 1] * w011 + cube[i111 + 1] * w111
            val lb = cube[i000 + 2] * w000 + cube[i100 + 2] * w100 + cube[i010 + 2] * w010 + cube[i110 + 2] * w110 +
                cube[i001 + 2] * w001 + cube[i101 + 2] * w101 + cube[i011 + 2] * w011 + cube[i111 + 2] * w111

            val fr = (mix(sr, lr, alpha) * 255f).roundToInt().coerceIn(0, 255)
            val fg = (mix(sg, lg, alpha) * 255f).roundToInt().coerceIn(0, 255)
            val fb = (mix(sb, lb, alpha) * 255f).roundToInt().coerceIn(0, 255)
            pixels[i] = a or (fr shl 16) or (fg shl 8) or fb
        }

        val out = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        out.setPixels(pixels, 0, w, 0, 0, w, h)
        return out
    }

    /**
     * 将输入图像字节解码、修正 EXIF 方向并渲染成成品套色 JPEG 字节
     */
    fun renderJpegBytes(
        sourceImageBytes: ByteArray,
        preset: ColorPresetItem,
        intensity: Double,
        quality: Int = 94,
    ): ByteArray? {
        val rawBmp = BitmapFactory.decodeByteArray(sourceImageBytes, 0, sourceImageBytes.size) ?: return null
        val orientation = runCatching {
            ExifInterface(ByteArrayInputStream(sourceImageBytes)).getAttributeInt(
                ExifInterface.TAG_ORIENTATION,
                ExifInterface.ORIENTATION_NORMAL,
            )
        }.getOrDefault(ExifInterface.ORIENTATION_NORMAL)

        val deg = when (orientation) {
            ExifInterface.ORIENTATION_ROTATE_90 -> 90f
            ExifInterface.ORIENTATION_ROTATE_180 -> 180f
            ExifInterface.ORIENTATION_ROTATE_270 -> 270f
            else -> 0f
        }
        val oriented = if (deg == 0f) {
            rawBmp
        } else {
            val matrix = Matrix().apply { postRotate(deg) }
            Bitmap.createBitmap(rawBmp, 0, 0, rawBmp.width, rawBmp.height, matrix, true).also {
                if (it !== rawBmp) rawBmp.recycle()
            }
        }

        val graded = renderBitmap(oriented, preset, intensity)
        val baos = ByteArrayOutputStream()
        graded.compress(Bitmap.CompressFormat.JPEG, quality, baos)
        if (graded !== oriented) graded.recycle()
        oriented.recycle()
        return baos.toByteArray()
    }

    private fun buildPreset(
        id: String,
        name: String,
        subtitle: String,
        dim: Int,
        transform: (Float, Float, Float) -> FloatArray,
    ): ColorPresetItem {
        val data = FloatArray(dim * dim * dim * 3)
        val denom = (dim - 1).toFloat()
        var offset = 0
        for (bIdx in 0 until dim) {
            val b = bIdx / denom
            for (gIdx in 0 until dim) {
                val g = gIdx / denom
                for (rIdx in 0 until dim) {
                    val r = rIdx / denom
                    val rgb = transform(r, g, b)
                    data[offset++] = rgb[0].coerceIn(0f, 1f)
                    data[offset++] = rgb[1].coerceIn(0f, 1f)
                    data[offset++] = rgb[2].coerceIn(0f, 1f)
                }
            }
        }
        return ColorPresetItem(
            id = id,
            name = name,
            subtitle = subtitle,
            cubeDimension = dim,
            rgbData = data,
            isBuiltin = true,
        )
    }

    private fun mix(a: Float, b: Float, t: Float): Float = a * (1f - t) + b * t

    private fun sCurve(x: Float, amount: Float): Float {
        val xc = x.coerceIn(0f, 1f)
        val smooth = xc * xc * (3f - 2f * xc)
        return mix(xc, smooth, amount).coerceIn(0f, 1f)
    }
}
