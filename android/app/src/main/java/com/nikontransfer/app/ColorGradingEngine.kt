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
                val lift = 0.035f
                var rr = r.pow(0.92f) * 0.97f + lift
                var gg = g.pow(0.94f) * 0.98f + lift * 1.05f
                var bb = b.pow(0.90f) * 1.02f + lift * 1.25f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.90f)
                gg = mix(lum, gg, 0.92f)
                bb = mix(lum, bb, 0.96f)
                floatArrayOf(sCurve(rr, 0.08f), sCurve(gg, 0.08f), sCurve(bb, 0.05f))
            },
            buildPreset(
                id = "builtin.kodak_warm",
                name = "Kodak 暖阳胶片",
                subtitle = "琥珀高光 · 柔和暗部 · 黄金人像",
                dim = 17,
            ) { r, g, b ->
                val cr = sCurve(r, 0.20f)
                val cg = sCurve(g, 0.18f)
                val cb = sCurve(b, 0.16f)
                val rr = min(1f, cr * 1.05f + 0.025f)
                val gg = min(1f, cg * 1.01f + 0.015f)
                val bb = max(0f, cb * 0.90f + 0.03f * (1f - cb))
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                floatArrayOf(mix(lum, rr, 1.08f), mix(lum, gg, 1.05f), mix(lum, bb, 0.95f))
            },
            buildPreset(
                id = "builtin.classic_chrome",
                name = "经典负片",
                subtitle = "电影叙事感 · 内敛饱和 · 青蓝阴影",
                dim = 17,
            ) { r, g, b ->
                var rr = sCurve(r, 0.26f)
                var gg = sCurve(g, 0.24f)
                var bb = sCurve(b, 0.22f)
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.80f)
                gg = mix(lum, gg, 0.84f)
                bb = mix(lum, bb, 0.88f)
                val shadowW = (1f - lum).coerceIn(0f, 1f)
                bb = min(1f, bb + 0.025f * shadowW)
                floatArrayOf(rr, gg, bb)
            },
            buildPreset(
                id = "builtin.teal_orange",
                name = "青橙电影感",
                subtitle = "青色暗部 · 暖橙高光与肤色",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val highlight = lum.pow(1.1f)
                val shadow = 1f - lum
                val rr = sCurve(r + 0.08f * highlight - 0.05f * shadow, 0.22f)
                val gg = sCurve(g + 0.02f * highlight + 0.01f * shadow, 0.20f)
                val bb = sCurve(b - 0.07f * highlight + 0.09f * shadow, 0.22f)
                floatArrayOf(rr, gg, bb)
            },
            buildPreset(
                id = "builtin.leica_mono",
                name = "银盐高反差黑白",
                subtitle = "深沉黑位 · 细腻灰阶 · 街头纪实",
                dim = 17,
            ) { r, g, b ->
                val y = 0.25f * r + 0.65f * g + 0.10f * b
                val crisp = sCurve(y, 0.36f)
                floatArrayOf(crisp, crisp, crisp)
            },
            buildPreset(
                id = "builtin.cinestill_800t",
                name = "CineStill 800T",
                subtitle = "霓虹夜景 · 青绿底调 · 暖红高光",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val sh = max(0f, 1f - lum * 1.6f)
                val hi = max(0f, (lum - 0.55f) * 2.0f)
                val rr = sCurve(r * 0.94f + 0.11f * hi - 0.03f * sh, 0.22f)
                val gg = sCurve(g * 0.98f + 0.02f * hi + 0.03f * sh, 0.20f)
                val bb = sCurve(b * 1.03f - 0.03f * hi + 0.07f * sh, 0.18f)
                floatArrayOf(rr, gg, bb)
            },
            buildPreset(
                id = "builtin.portra_400",
                name = "Portra 400",
                subtitle = "奶油肤色 · 温和粉调 · 柔和太阳感",
                dim = 17,
            ) { r, g, b ->
                val lift = 0.022f
                var rr = r.pow(0.95f) * 1.02f + lift
                var gg = g.pow(0.97f) * 0.99f + lift
                var bb = b.pow(0.98f) * 0.95f + lift * 1.1f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.94f)
                gg = mix(lum, gg, 0.93f)
                bb = mix(lum, bb, 0.90f)
                floatArrayOf(sCurve(rr, 0.12f), sCurve(gg, 0.12f), sCurve(bb, 0.10f))
            },
            buildPreset(
                id = "builtin.pro400h",
                name = "Fuji Pro 400H",
                subtitle = "日系清透 · 青绿草木 · 通透灰阶",
                dim = 17,
            ) { r, g, b ->
                val lift = 0.028f
                var rr = r * 0.95f + lift * 0.9f
                var gg = g * 1.01f + lift * 1.15f
                var bb = b * 1.00f + lift * 1.1f
                val lum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                rr = mix(lum, rr, 0.88f)
                gg = mix(lum, gg, 0.94f)
                bb = mix(lum, bb, 0.93f)
                floatArrayOf(sCurve(rr, 0.10f), sCurve(gg, 0.10f), sCurve(bb, 0.08f))
            },
            buildPreset(
                id = "builtin.hk_wong",
                name = "港风胶片绿",
                subtitle = "90s 胶片叙事 · 黄绿暗部 · 怀旧肌理",
                dim = 17,
            ) { r, g, b ->
                val lum = 0.299f * r + 0.587f * g + 0.114f * b
                val sh = max(0f, 1f - lum * 1.5f)
                val rr = sCurve(r * 0.96f + 0.02f - 0.02f * sh, 0.20f)
                val gg = sCurve(g * 1.03f + 0.025f + 0.03f * sh, 0.22f)
                val bb = sCurve(b * 0.88f + 0.01f * sh, 0.18f)
                val nLum = 0.299f * rr + 0.587f * gg + 0.114f * bb
                floatArrayOf(mix(nLum, rr, 0.90f), mix(nLum, gg, 0.94f), mix(nLum, bb, 0.84f))
            },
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

        val w = source.width
        val h = source.height
        val pixels = IntArray(w * h)
        source.getPixels(pixels, 0, w, 0, 0, w, h)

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
