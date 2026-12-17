package com.nikontransfer.app.ui

import android.text.format.Formatter
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import com.nikontransfer.app.BUILTIN_CAMERA_PC_RECIPES
import com.nikontransfer.app.BuiltinCameraPcPreset
import com.nikontransfer.app.BundledRecipeItem
import com.nikontransfer.app.CameraMediaItem
import com.nikontransfer.app.CameraMediaKind
import com.nikontransfer.app.CameraMode
import com.nikontransfer.app.ColorPresetItem
import com.nikontransfer.app.MediaFilter
import com.nikontransfer.app.TransferUiState

private object DarkroomPalette {
    val BgCanvas = Color(0xFF0B0C0F)
    val BgPanel = Color(0xFF121419)
    val BgCard = Color(0xFF191C23)
    val BorderSubtle = Color(0x14FFFFFF)
    val BorderHighlight = Color(0x22FFFFFF)
    val NikonGold = Color(0xFFF7C60C)
    val TextPrimary = Color(0xFFF4F6F9)
    val TextSecondary = Color(0xFF9FA7B6)
    val Amber = Color(0xFFF7A219)
    val Emerald = Color(0xFF18C28B)
    val Sky = Color(0xFF40C0FA)
    val Violet = Color(0xFFAD91FC)
}

private fun presetSwatchColors(id: String): Pair<Color, Color> = when (id) {
    "builtin.original" -> Color(0xFF616161) to Color(0xFFD1D1D1)
    "builtin.airy" -> Color(0xFF8CC7E0) to Color(0xFFF2F5FA)
    "builtin.kodak_warm" -> Color(0xFF8F592E) to Color(0xFFFAC96B)
    "builtin.classic_chrome" -> Color(0xFF335C6B) to Color(0xFFCCBDA8)
    "builtin.teal_orange" -> Color(0xFF178A9E) to Color(0xFFF58F38)
    "builtin.leica_mono" -> Color(0xFF1A1A1A) to Color(0xFFEBEBEB)
    "builtin.cinestill_800t" -> Color(0xFF1F7A94) to Color(0xFFF55C6B)
    "builtin.portra_400" -> Color(0xFFA38070) to Color(0xFFFADBC2)
    "builtin.pro400h" -> Color(0xFF5CA394) to Color(0xFFE0F0E8)
    "builtin.hk_wong" -> Color(0xFF2E7047) to Color(0xFFE0C76B)
    else -> DarkroomPalette.Violet to DarkroomPalette.NikonGold
}

private fun badgeColor(kind: CameraMediaKind): Color = when (kind) {
    CameraMediaKind.RAW_NEF -> DarkroomPalette.Amber
    CameraMediaKind.JPEG -> DarkroomPalette.Emerald
    CameraMediaKind.VIDEO -> DarkroomPalette.Sky
    CameraMediaKind.HEIF -> DarkroomPalette.Violet
    CameraMediaKind.OTHER -> DarkroomPalette.TextSecondary
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NikonTransferScreen(
    state: TransferUiState,
    onManualHostChange: (String) -> Unit,
    onStartDiscovery: () -> Unit,
    onConnect: (host: String, port: Int, pairFirst: Boolean) -> Unit,
    onDisconnect: () -> Unit,
    onSelectStorage: (Long) -> Unit,
    onSelectFilter: (MediaFilter) -> Unit,
    onToggleSelect: (Long) -> Unit,
    onSelectAll: () -> Unit,
    onClearSelection: () -> Unit,
    onLoadThumbnail: (CameraMediaItem) -> Unit,
    onOpenPreview: (CameraMediaItem) -> Unit,
    onStepPreviewPhoto: (Int) -> Unit,
    onDismissPreview: () -> Unit,
    onDownloadSingle: (CameraMediaItem) -> Unit,
    onDownloadSelected: () -> Unit,
    onCancelDownload: () -> Unit,
    onSelectColorPreset: (ColorPresetItem) -> Unit,
    onUpdateLutIntensity: (Float) -> Unit,
    onToggleShowOriginal: () -> Unit,
    onToggleBakePreset: (Boolean) -> Unit,
    onPickCubeFile: () -> Unit,
    onOpenPcDialog: () -> Unit,
    onDismissPcDialog: () -> Unit,
    onSelectPcSlot: (Int) -> Unit,
    onRefreshPcSlots: () -> Unit,
    onPickNp3File: () -> Unit,
    onRecipeSearchChange: (String) -> Unit,
    onSelectRecipeCategory: (String) -> Unit,
    onSelectBundledRecipe: (BundledRecipeItem) -> Unit,
    onWriteBuiltinPc: (BuiltinCameraPcPreset, Int) -> Unit,
    onWriteLoadedNp3: (Int) -> Unit,
    onApplyLoadedNp3ToPreview: () -> Unit,
    onClearPcSlot: (Int) -> Unit,
) {
    val context = LocalContext.current

    Scaffold(
        containerColor = DarkroomPalette.BgCanvas,
        topBar = {
            TopAppBar(
                colors = TopAppBarDefaults.topAppBarColors(
                    containerColor = DarkroomPalette.BgPanel,
                    titleContentColor = DarkroomPalette.TextPrimary,
                ),
                title = {
                    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                        Box(
                            modifier = Modifier
                                .size(30.dp)
                                .clip(RoundedCornerShape(8.dp))
                                .background(DarkroomPalette.NikonGold),
                            contentAlignment = Alignment.Center,
                        ) {
                            Icon(Icons.Default.Camera, contentDescription = null, tint = Color.Black, modifier = Modifier.size(18.dp))
                        }
                        Column {
                            Text(
                                text = state.connectedCameraName ?: "NIKON TRANSFER",
                                fontSize = 15.sp,
                                fontWeight = FontWeight.Bold,
                            )
                            Text(
                                text = if (state.connectedCameraName != null) "PTP/IP 高速无线连接" else "暗房无线传图",
                                fontSize = 11.sp,
                                color = if (state.connectedCameraName != null) DarkroomPalette.Emerald else DarkroomPalette.TextSecondary,
                            )
                        }
                    }
                },
                actions = {
                    IconButton(onClick = onOpenPcDialog) {
                        Icon(Icons.Default.Palette, contentDescription = "云创色彩 / C1–C9", tint = DarkroomPalette.NikonGold)
                    }
                    if (state.connectedCameraName != null) {
                        if (state.selectedHandles.isNotEmpty()) {
                            TextButton(onClick = onClearSelection) {
                                Text("取消 (${state.selectedHandles.size})", color = DarkroomPalette.TextSecondary)
                            }
                        } else {
                            TextButton(onClick = onSelectAll) {
                                Text("全选", color = DarkroomPalette.NikonGold)
                            }
                        }
                        IconButton(onClick = onDisconnect) {
                            Icon(Icons.Default.LinkOff, contentDescription = "断开连接", tint = DarkroomPalette.TextSecondary)
                        }
                    } else {
                        IconButton(onClick = onStartDiscovery, enabled = !state.isScanning) {
                            Icon(Icons.Default.Refresh, contentDescription = "重新搜索", tint = DarkroomPalette.NikonGold)
                        }
                    }
                }
            )
        },
        floatingActionButton = {
            if (state.selectedHandles.isNotEmpty() && state.downloadProgress == null) {
                ExtendedFloatingActionButton(
                    onClick = onDownloadSelected,
                    containerColor = DarkroomPalette.NikonGold,
                    contentColor = Color.Black,
                    icon = { Icon(Icons.Default.Download, contentDescription = null) },
                    text = { Text("导入相册 (${state.selectedHandles.size})", fontWeight = FontWeight.Bold) },
                )
            }
        }
    ) { padding ->
        Column(
            modifier = Modifier
                .fillMaxSize()
                .padding(padding)
                .padding(horizontal = 12.dp)
        ) {
            state.errorMessage?.let { err ->
                Surface(
                    color = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.25f),
                    shape = RoundedCornerShape(8.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 8.dp),
                ) {
                    Text(
                        text = err,
                        color = MaterialTheme.colorScheme.error,
                        fontSize = 12.sp,
                        modifier = Modifier.padding(10.dp),
                    )
                }
            }

            state.downloadProgress?.let { dl ->
                val pct = if (dl.totalBytes > 0) dl.bytesDone.toFloat() / dl.totalBytes else 0f
                val speedMb = dl.bytesPerSecond / (1024.0 * 1024.0)
                Surface(
                    color = DarkroomPalette.BgCard,
                    shape = RoundedCornerShape(12.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(top = 8.dp)
                        .border(1.dp, DarkroomPalette.BorderSubtle, RoundedCornerShape(12.dp)),
                ) {
                    Column(Modifier.padding(12.dp)) {
                        Row(
                            Modifier.fillMaxWidth(),
                            horizontalArrangement = Arrangement.SpaceBetween,
                            verticalAlignment = Alignment.CenterVertically,
                        ) {
                            Text(
                                "[${dl.currentIndex}/${dl.totalCount}] ${dl.filename}",
                                fontFamily = FontFamily.Monospace,
                                fontSize = 12.sp,
                                color = DarkroomPalette.TextPrimary,
                            )
                            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                Text(
                                    String.format("%.1f MB/s", speedMb),
                                    fontFamily = FontFamily.Monospace,
                                    fontSize = 11.sp,
                                    color = DarkroomPalette.NikonGold,
                                )
                                TextButton(onClick = onCancelDownload) {
                                    Text("取消", color = MaterialTheme.colorScheme.error)
                                }
                            }
                        }
                        LinearProgressIndicator(
                            progress = { pct.coerceIn(0f, 1f) },
                            color = DarkroomPalette.NikonGold,
                            trackColor = Color.White.copy(alpha = 0.08f),
                            modifier = Modifier.fillMaxWidth().clip(CircleShape),
                        )
                    }
                }
            }

            if (state.connectedCameraName == null) {
                Spacer(Modifier.height(12.dp))

                // 相机接入引导卡
                Surface(
                    color = DarkroomPalette.BgPanel,
                    shape = RoundedCornerShape(14.dp),
                    modifier = Modifier
                        .fillMaxWidth()
                        .border(1.dp, DarkroomPalette.BorderSubtle, RoundedCornerShape(14.dp)),
                ) {
                    Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                        Text(state.statusMessage, color = DarkroomPalette.TextSecondary, fontSize = 12.sp)
                        OutlinedTextField(
                            value = state.manualHost,
                            onValueChange = onManualHostChange,
                            label = { Text("相机 IP / 热点网关") },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )
                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                            Button(
                                onClick = { onConnect(state.manualHost, 15740, false) },
                                enabled = !state.isConnecting,
                                colors = ButtonDefaults.buttonColors(containerColor = DarkroomPalette.NikonGold, contentColor = Color.Black),
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(if (state.isConnecting) "连接中..." else "直连传图", fontWeight = FontWeight.Bold)
                            }
                            OutlinedButton(
                                onClick = { onConnect(state.manualHost, 15740, true) },
                                enabled = !state.isConnecting,
                                modifier = Modifier.weight(1f),
                            ) { Text("首次配对") }
                        }
                        if (state.bundledRecipes.isNotEmpty()) {
                            OutlinedButton(
                                onClick = onOpenPcDialog,
                                modifier = Modifier.fillMaxWidth(),
                            ) {
                                Icon(Icons.Default.Palette, contentDescription = null, tint = DarkroomPalette.NikonGold, modifier = Modifier.size(16.dp))
                                Spacer(Modifier.width(6.dp))
                                Text("浏览内置云创配方库 (${state.bundledRecipes.size} 款) / 机身 C1–C9", fontSize = 12.sp, color = DarkroomPalette.TextPrimary)
                            }
                        }
                    }
                }

                Spacer(Modifier.height(16.dp))
                Text(
                    "附近尼康相机 (${state.discoveredCameras.size})",
                    color = DarkroomPalette.TextPrimary,
                    fontSize = 13.sp,
                    fontWeight = FontWeight.Bold,
                )
                Spacer(Modifier.height(8.dp))

                state.discoveredCameras.forEach { cam ->
                    Surface(
                        color = DarkroomPalette.BgCard,
                        shape = RoundedCornerShape(12.dp),
                        modifier = Modifier
                            .fillMaxWidth()
                            .padding(bottom = 8.dp)
                            .border(1.dp, DarkroomPalette.BorderSubtle, RoundedCornerShape(12.dp))
                            .clickable {
                                onConnect(cam.host, cam.port, cam.mode == CameraMode.PAIRING)
                            },
                    ) {
                        Row(
                            Modifier.padding(14.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(12.dp),
                        ) {
                            Icon(Icons.Default.PhotoCamera, contentDescription = null, tint = DarkroomPalette.NikonGold)
                            Column(Modifier.weight(1f)) {
                                Text(cam.name, color = DarkroomPalette.TextPrimary, fontWeight = FontWeight.SemiBold)
                                Text(
                                    "${cam.host}:${cam.port} · ${cam.mode.label}",
                                    color = DarkroomPalette.TextSecondary,
                                    fontSize = 12.sp,
                                    fontFamily = FontFamily.Monospace,
                                )
                            }
                            Icon(Icons.Default.ChevronRight, contentDescription = null, tint = DarkroomPalette.TextSecondary)
                        }
                    }
                }
            } else {
                // 卡槽选择器 + 筛选条
                if (state.storages.isNotEmpty()) {
                    LazyRow(
                        modifier = Modifier.fillMaxWidth().padding(top = 8.dp),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        items(state.storages, key = { it.storageId }) { slot ->
                            val selected = slot.storageId == state.selectedStorageId
                            Surface(
                                color = if (selected) DarkroomPalette.BgCard else DarkroomPalette.BgPanel,
                                shape = RoundedCornerShape(10.dp),
                                modifier = Modifier
                                    .border(
                                        1.dp,
                                        if (selected) DarkroomPalette.NikonGold else DarkroomPalette.BorderSubtle,
                                        RoundedCornerShape(10.dp),
                                    )
                                    .clickable { onSelectStorage(slot.storageId) },
                            ) {
                                Row(
                                    Modifier.padding(horizontal = 12.dp, vertical = 7.dp),
                                    verticalAlignment = Alignment.CenterVertically,
                                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                                ) {
                                    Icon(
                                        Icons.Default.SdCard,
                                        contentDescription = null,
                                        tint = if (selected) DarkroomPalette.NikonGold else DarkroomPalette.TextSecondary,
                                        modifier = Modifier.size(16.dp),
                                    )
                                    Text(
                                        "${slot.description} (${Formatter.formatShortFileSize(context, slot.freeSpaceBytes)} 可用)",
                                        fontSize = 11.sp,
                                        color = DarkroomPalette.TextPrimary,
                                    )
                                }
                            }
                        }
                    }
                }

                LazyRow(
                    modifier = Modifier.fillMaxWidth().padding(vertical = 8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(MediaFilter.entries) { f ->
                        val active = state.filter == f
                        FilterChip(
                            selected = active,
                            onClick = { onSelectFilter(f) },
                            colors = FilterChipDefaults.filterChipColors(
                                selectedContainerColor = DarkroomPalette.NikonGold,
                                selectedLabelColor = Color.Black,
                            ),
                            label = { Text("${f.label} (${state.countFor(f)})") },
                        )
                    }
                }

                LazyVerticalGrid(
                    columns = GridCells.Adaptive(minSize = 116.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    contentPadding = PaddingValues(bottom = 84.dp),
                    modifier = Modifier.fillMaxSize(),
                ) {
                    items(state.filteredMedia, key = { it.handle }) { item ->
                        LaunchedEffect(item.handle) {
                            onLoadThumbnail(item)
                        }
                        val selected = item.handle in state.selectedHandles
                        val exported = item.handle in state.exportedHandles
                        val thumb = state.thumbnails[item.handle]
                        Column(
                            modifier = Modifier
                                .clip(RoundedCornerShape(10.dp))
                                .background(DarkroomPalette.BgCard)
                                .border(
                                    width = if (selected) 2.dp else 1.dp,
                                    color = if (selected) DarkroomPalette.NikonGold else DarkroomPalette.BorderSubtle,
                                    shape = RoundedCornerShape(10.dp),
                                )
                                .clickable { onOpenPreview(item) }
                        ) {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .aspectRatio(1.33f)
                                    .background(Color(0xFF0A0B0D))
                            ) {
                                if (thumb != null) {
                                    Image(
                                        bitmap = thumb.asImageBitmap(),
                                        contentDescription = item.filename,
                                        contentScale = ContentScale.Crop,
                                        modifier = Modifier.fillMaxSize(),
                                    )
                                } else if (item.handle in state.failedThumbnails) {
                                    Icon(
                                        imageVector = if (item.kind == CameraMediaKind.VIDEO) Icons.Default.Videocam else Icons.Default.Photo,
                                        contentDescription = null,
                                        tint = DarkroomPalette.TextSecondary.copy(alpha = 0.6f),
                                        modifier = Modifier.size(28.dp).align(Alignment.Center),
                                    )
                                } else {
                                    CircularProgressIndicator(
                                        modifier = Modifier.size(20.dp).align(Alignment.Center),
                                        strokeWidth = 2.dp,
                                        color = DarkroomPalette.TextSecondary,
                                    )
                                }

                                Row(
                                    Modifier.align(Alignment.TopStart).padding(5.dp),
                                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                                ) {
                                    Text(
                                        text = item.kind.badge,
                                        color = badgeColor(item.kind),
                                        fontSize = 10.sp,
                                        fontWeight = FontWeight.Bold,
                                        modifier = Modifier
                                            .background(Color.Black.copy(alpha = 0.72f), RoundedCornerShape(4.dp))
                                            .padding(horizontal = 5.dp, vertical = 2.dp),
                                    )
                                    if (exported) {
                                        Text(
                                            text = "已导",
                                            color = Color.Black,
                                            fontSize = 9.sp,
                                            fontWeight = FontWeight.Bold,
                                            modifier = Modifier
                                                .background(DarkroomPalette.Emerald, RoundedCornerShape(4.dp))
                                                .padding(horizontal = 4.dp, vertical = 2.dp),
                                        )
                                    }
                                }

                                IconButton(
                                    onClick = { onToggleSelect(item.handle) },
                                    modifier = Modifier.align(Alignment.TopEnd).size(30.dp),
                                ) {
                                    Icon(
                                        imageVector = if (selected) Icons.Default.CheckCircle else Icons.Default.RadioButtonUnchecked,
                                        contentDescription = "选择",
                                        tint = if (selected) DarkroomPalette.NikonGold else Color.White.copy(alpha = 0.85f),
                                        modifier = Modifier.size(20.dp),
                                    )
                                }
                            }

                            Text(
                                text = item.filename,
                                color = DarkroomPalette.TextPrimary,
                                fontSize = 11.sp,
                                fontFamily = FontFamily.Monospace,
                                maxLines = 1,
                                overflow = TextOverflow.Ellipsis,
                                modifier = Modifier.padding(horizontal = 6.dp, vertical = 5.dp),
                            )
                        }
                    }
                }
            }
        }
    }

    // 全屏高清晰放大预览窗 (支持双指缩放与单张直导)
    state.activePreviewItem?.let { item ->
        var scale by remember(item.handle) { mutableFloatStateOf(1f) }
        var offsetX by remember(item.handle) { mutableFloatStateOf(0f) }
        var offsetY by remember(item.handle) { mutableFloatStateOf(0f) }

        Dialog(
            onDismissRequest = onDismissPreview,
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            Surface(
                color = Color(0xFF090A0C),
                modifier = Modifier.fillMaxSize(),
            ) {
                Column(Modifier.fillMaxSize()) {
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .background(DarkroomPalette.BgPanel)
                            .padding(horizontal = 12.dp, vertical = 8.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        IconButton(onClick = onDismissPreview) {
                            Icon(Icons.Default.Close, contentDescription = "关闭", tint = DarkroomPalette.TextPrimary)
                        }
                        Column(Modifier.weight(1f)) {
                            Text(item.filename, color = DarkroomPalette.TextPrimary, fontFamily = FontFamily.Monospace, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                            val meta = buildString {
                                append(item.kind.badge)
                                if (item.sizeBytes > 0) {
                                    append(" · ")
                                    append(Formatter.formatShortFileSize(context, item.sizeBytes))
                                }
                                item.capturedAtText?.let {
                                    append(" · ")
                                    append(it)
                                }
                            }
                            Text(meta, color = DarkroomPalette.TextSecondary, fontSize = 11.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        }
                        IconButton(onClick = { onStepPreviewPhoto(-1) }) {
                            Icon(Icons.Default.ChevronLeft, contentDescription = "上一张", tint = DarkroomPalette.TextPrimary)
                        }
                        IconButton(onClick = { onStepPreviewPhoto(1) }) {
                            Icon(Icons.Default.ChevronRight, contentDescription = "下一张", tint = DarkroomPalette.TextPrimary)
                        }
                        Button(
                            onClick = { onDownloadSingle(item) },
                            colors = ButtonDefaults.buttonColors(containerColor = DarkroomPalette.NikonGold, contentColor = Color.Black),
                            contentPadding = PaddingValues(horizontal = 12.dp, vertical = 6.dp),
                        ) {
                            Text(
                                if (state.bakePresetOnExport && state.selectedColorPreset.cubeDimension >= 2 && state.lutIntensity > 0.01f) "存图+套色" else "保存原图",
                                fontWeight = FontWeight.Bold,
                                fontSize = 12.sp,
                            )
                        }
                    }

                    Box(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .pointerInput(item.handle) {
                                detectTransformGestures { _, pan, zoom, _ ->
                                    val nextScale = (scale * zoom).coerceIn(1f, 8f)
                                    scale = nextScale
                                    if (nextScale > 1f) {
                                        offsetX += pan.x
                                        offsetY += pan.y
                                    } else {
                                        offsetX = 0f
                                        offsetY = 0f
                                    }
                                }
                            },
                        contentAlignment = Alignment.Center,
                    ) {
                        val bmp = state.activeDisplayBitmap
                        if (bmp != null) {
                            Image(
                                bitmap = bmp.asImageBitmap(),
                                contentDescription = item.filename,
                                contentScale = ContentScale.Fit,
                                modifier = Modifier
                                    .fillMaxSize()
                                    .graphicsLayer(
                                        scaleX = scale,
                                        scaleY = scale,
                                        translationX = offsetX,
                                        translationY = offsetY,
                                    ),
                            )
                        }

                        // 悬浮毛玻璃缩放快捷胶囊（适应 / 1:1 / 4x）
                        Column(
                            modifier = Modifier.align(Alignment.BottomCenter).padding(bottom = 12.dp),
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            if (state.isLoadingPreview) {
                                Surface(
                                    color = Color.Black.copy(alpha = 0.78f),
                                    shape = CircleShape,
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 12.dp, vertical = 6.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                                    ) {
                                        CircularProgressIndicator(modifier = Modifier.size(14.dp), strokeWidth = 2.dp, color = DarkroomPalette.NikonGold)
                                        Text("正在拉取高清大图...", color = DarkroomPalette.TextPrimary, fontSize = 11.sp)
                                    }
                                }
                            }
                            if (bmp != null) {
                                Surface(
                                    color = DarkroomPalette.BgPanel.copy(alpha = 0.86f),
                                    shape = CircleShape,
                                    modifier = Modifier.border(0.8.dp, DarkroomPalette.BorderHighlight, CircleShape),
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 8.dp, vertical = 4.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                                    ) {
                                        listOf("适应" to 1f, "2.5x" to 2.5f, "5x" to 5f).forEach { (label, target) ->
                                            val active = kotlin.math.abs(scale - target) < 0.25f
                                            Surface(
                                                color = if (active) DarkroomPalette.NikonGold else Color.Transparent,
                                                shape = CircleShape,
                                                modifier = Modifier.clickable {
                                                    scale = target
                                                    if (target <= 1.05f) {
                                                        offsetX = 0f
                                                        offsetY = 0f
                                                    }
                                                },
                                            ) {
                                                Text(
                                                    label,
                                                    color = if (active) Color.Black else DarkroomPalette.TextSecondary,
                                                    fontSize = 11.sp,
                                                    fontWeight = if (active) FontWeight.Bold else FontWeight.Medium,
                                                    modifier = Modifier.padding(horizontal = 9.dp, vertical = 3.dp),
                                                )
                                            }
                                        }
                                        Text(
                                            String.format("%.1fx", scale),
                                            color = DarkroomPalette.NikonGold,
                                            fontSize = 10.sp,
                                            fontFamily = FontFamily.Monospace,
                                            fontWeight = FontWeight.Bold,
                                            modifier = Modifier.padding(horizontal = 6.dp),
                                        )
                                    }
                                }
                            }
                        }
                    }

                    // 底部云创色彩预设与套色导出控制栏
                    Surface(
                        color = DarkroomPalette.BgPanel,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Text("云创滤镜", color = DarkroomPalette.NikonGold, fontSize = 11.sp, fontWeight = FontWeight.Bold)
                                Spacer(Modifier.weight(1f))
                                if (state.selectedColorPreset.cubeDimension >= 2) {
                                    TextButton(onClick = onToggleShowOriginal, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) {
                                        Text(
                                            if (state.isShowingOriginal) "正在看原图" else "原图对比",
                                            color = if (state.isShowingOriginal) DarkroomPalette.Amber else DarkroomPalette.TextSecondary,
                                            fontSize = 11.sp,
                                        )
                                    }
                                }
                                TextButton(onClick = onOpenPcDialog, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) {
                                    Text("机身 C1–C9", color = DarkroomPalette.TextSecondary, fontSize = 11.sp)
                                }
                                TextButton(onClick = onPickCubeFile, contentPadding = PaddingValues(horizontal = 8.dp, vertical = 2.dp)) {
                                    Text("+ .cube/.NP3", color = DarkroomPalette.NikonGold, fontSize = 11.sp)
                                }
                            }

                            LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                items(state.colorPresets, key = { it.id }) { preset ->
                                    val active = state.selectedColorPreset.id == preset.id
                                    val (sw0, sw1) = presetSwatchColors(preset.id)
                                    FilterChip(
                                        selected = active,
                                        onClick = { onSelectColorPreset(preset) },
                                        colors = FilterChipDefaults.filterChipColors(
                                            selectedContainerColor = DarkroomPalette.NikonGold,
                                            selectedLabelColor = Color.Black,
                                        ),
                                        leadingIcon = {
                                            Box(
                                                modifier = Modifier
                                                    .size(10.dp)
                                                    .clip(CircleShape)
                                                    .background(Brush.linearGradient(listOf(sw0, sw1)))
                                                    .border(
                                                        0.8.dp,
                                                        if (active) Color.Black.copy(alpha = 0.35f) else Color.White.copy(alpha = 0.3f),
                                                        CircleShape,
                                                    )
                                            )
                                        },
                                        label = { Text(preset.name, fontSize = 11.sp) },
                                    )
                                }
                            }

                            if (state.selectedColorPreset.cubeDimension >= 2) {
                                Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                                    Text("强度 ${(state.lutIntensity * 100).toInt()}%", color = DarkroomPalette.TextSecondary, fontSize = 11.sp)
                                    Slider(
                                        value = state.lutIntensity,
                                        onValueChange = onUpdateLutIntensity,
                                        valueRange = 0f..1f,
                                        colors = SliderDefaults.colors(thumbColor = DarkroomPalette.NikonGold, activeTrackColor = DarkroomPalette.NikonGold),
                                        modifier = Modifier.weight(1f),
                                    )
                                    Row(verticalAlignment = Alignment.CenterVertically) {
                                        Checkbox(
                                            checked = state.bakePresetOnExport,
                                            onCheckedChange = onToggleBakePreset,
                                            colors = CheckboxDefaults.colors(checkedColor = DarkroomPalette.NikonGold, checkmarkColor = Color.Black),
                                        )
                                        Text("烘培JPG", color = DarkroomPalette.TextSecondary, fontSize = 11.sp)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // Z7 II 机身优化校准 C1–C9 与内置 279 款云创配方库管理弹窗
    if (state.isPcDialogOpen) {
        var activeTab by remember { mutableIntStateOf(0) } // 0 = 机身 C1–C9，1 = 云创配方库 (279)

        Dialog(
            onDismissRequest = onDismissPcDialog,
            properties = DialogProperties(usePlatformDefaultWidth = false),
        ) {
            Surface(
                color = DarkroomPalette.BgPanel,
                shape = RoundedCornerShape(16.dp),
                modifier = Modifier
                    .fillMaxWidth(0.95f)
                    .fillMaxHeight(0.88f)
                    .border(1.dp, DarkroomPalette.BorderHighlight, RoundedCornerShape(16.dp)),
            ) {
                Column(Modifier.fillMaxSize().padding(14.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
                    Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                        Column(Modifier.weight(1f)) {
                            Text("Z7 II 云创配方与机身校准 (C1–C9)", color = DarkroomPalette.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 15.sp)
                            Text("已内置 ${state.bundledRecipes.size} 款创作者/胶片配方 · Wi-Fi 无线读写", color = DarkroomPalette.TextSecondary, fontSize = 11.sp)
                        }
                        IconButton(onClick = onDismissPcDialog) {
                            Icon(Icons.Default.Close, contentDescription = "关闭", tint = DarkroomPalette.TextSecondary)
                        }
                    }

                    // 顶部双标签页（移动端手指友好）
                    Row(
                        Modifier
                            .fillMaxWidth()
                            .clip(RoundedCornerShape(10.dp))
                            .background(DarkroomPalette.BgCard)
                            .padding(3.dp),
                        horizontalArrangement = Arrangement.spacedBy(4.dp),
                    ) {
                        listOf("机身 C1–C9" to 0, "云创配方库 (${state.bundledRecipes.size})" to 1).forEach { (title, idx) ->
                            val selected = activeTab == idx
                            Surface(
                                color = if (selected) DarkroomPalette.NikonGold else Color.Transparent,
                                shape = RoundedCornerShape(8.dp),
                                modifier = Modifier
                                    .weight(1f)
                                    .clickable { activeTab = idx },
                            ) {
                                Text(
                                    title,
                                    color = if (selected) Color.Black else DarkroomPalette.TextSecondary,
                                    fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                                    fontSize = 12.sp,
                                    modifier = Modifier.padding(vertical = 7.dp).wrapContentWidth(Alignment.CenterHorizontally),
                                )
                            }
                        }
                    }

                    if (activeTab == 1) {
                        // 标签 1：279 款内置云创配方浏览器
                        OutlinedTextField(
                            value = state.recipeSearchText,
                            onValueChange = onRecipeSearchChange,
                            placeholder = { Text("搜索 Cine / Kodak / Fuji / BW...", fontSize = 12.sp) },
                            leadingIcon = { Icon(Icons.Default.Search, contentDescription = null, modifier = Modifier.size(18.dp)) },
                            singleLine = true,
                            modifier = Modifier.fillMaxWidth(),
                        )

                        LazyRow(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                            items(state.recipeCategories) { cat ->
                                val active = state.selectedRecipeCategory == cat
                                FilterChip(
                                    selected = active,
                                    onClick = { onSelectRecipeCategory(cat) },
                                    colors = FilterChipDefaults.filterChipColors(
                                        selectedContainerColor = DarkroomPalette.NikonGold,
                                        selectedLabelColor = Color.Black,
                                    ),
                                    label = { Text(cat, fontSize = 11.sp) },
                                )
                            }
                        }

                        LazyColumn(
                            modifier = Modifier.weight(1f).fillMaxWidth(),
                            verticalArrangement = Arrangement.spacedBy(6.dp),
                        ) {
                            items(state.filteredBundledRecipes, key = { it.id }) { item ->
                                val selected = state.selectedBundledRecipeId == item.id
                                Surface(
                                    color = DarkroomPalette.BgCard,
                                    shape = RoundedCornerShape(9.dp),
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .border(
                                            width = if (selected) 1.5.dp else 1.dp,
                                            color = if (selected) DarkroomPalette.NikonGold else DarkroomPalette.BorderSubtle,
                                            shape = RoundedCornerShape(9.dp),
                                        )
                                        .clickable {
                                            onSelectBundledRecipe(item)
                                            activeTab = 0
                                        },
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 11.dp, vertical = 9.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(Modifier.weight(1f)) {
                                            Text(item.displayName, color = DarkroomPalette.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                            val sub = buildString {
                                                append(item.category)
                                                item.subfolder?.let { append(" · $it") }
                                            }
                                            Text(sub, color = DarkroomPalette.NikonGold, fontSize = 10.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                                        }
                                        Text(
                                            item.fileExtension,
                                            color = DarkroomPalette.TextSecondary,
                                            fontSize = 10.sp,
                                            fontFamily = FontFamily.Monospace,
                                            modifier = Modifier
                                                .background(Color.White.opacityCompat(0.06f), RoundedCornerShape(4.dp))
                                                .padding(horizontal = 6.dp, vertical = 2.dp),
                                        )
                                    }
                                }
                            }
                        }
                    } else {
                        // 标签 0：机身 C1–C9 槽位读写与参数仪表
                        Column(
                            Modifier
                                .weight(1f)
                                .verticalScroll(rememberScrollState()),
                            verticalArrangement = Arrangement.spacedBy(10.dp),
                        ) {
                            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), modifier = Modifier.fillMaxWidth()) {
                                Button(
                                    onClick = onRefreshPcSlots,
                                    enabled = !state.isPcBusy && state.connectedCameraName != null,
                                    colors = ButtonDefaults.buttonColors(containerColor = DarkroomPalette.NikonGold, contentColor = Color.Black),
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text("读取机身 C1–C9", fontSize = 12.sp, fontWeight = FontWeight.Bold)
                                }
                                OutlinedButton(
                                    onClick = onPickNp3File,
                                    modifier = Modifier.weight(1f),
                                ) {
                                    Text("外部 .NP3/.NCP", fontSize = 12.sp)
                                }
                            }

                            Text(state.pcStatusMessage, color = DarkroomPalette.TextSecondary, fontSize = 11.sp)

                            LazyVerticalGrid(
                                columns = GridCells.Fixed(3),
                                horizontalArrangement = Arrangement.spacedBy(6.dp),
                                verticalArrangement = Arrangement.spacedBy(6.dp),
                                modifier = Modifier.height(172.dp),
                            ) {
                                items(state.pcSlots, key = { it.slotIndex }) { slot ->
                                    val selected = slot.slotIndex == state.selectedPcSlotIndex
                                    Surface(
                                        color = DarkroomPalette.BgCard,
                                        shape = RoundedCornerShape(8.dp),
                                        modifier = Modifier
                                            .border(
                                                width = if (selected) 1.5.dp else 1.dp,
                                                color = if (selected) DarkroomPalette.NikonGold else DarkroomPalette.BorderSubtle,
                                                shape = RoundedCornerShape(8.dp),
                                            )
                                            .clickable { onSelectPcSlot(slot.slotIndex) },
                                    ) {
                                        Column(Modifier.padding(8.dp), verticalArrangement = Arrangement.spacedBy(3.dp)) {
                                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.SpaceBetween) {
                                                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(5.dp)) {
                                                    Box(
                                                        modifier = Modifier
                                                            .size(6.dp)
                                                            .clip(CircleShape)
                                                            .background(if (slot.isEmpty) DarkroomPalette.TextSecondary.copy(alpha = 0.35f) else DarkroomPalette.Emerald)
                                                    )
                                                    Text(
                                                        "C${slot.slotIndex}",
                                                        color = if (selected) DarkroomPalette.NikonGold else DarkroomPalette.TextPrimary,
                                                        fontWeight = FontWeight.Bold,
                                                        fontSize = 12.sp,
                                                        fontFamily = FontFamily.Monospace,
                                                    )
                                                }
                                                Text(
                                                    if (slot.isEmpty) "空" else "已占",
                                                    color = if (slot.isEmpty) DarkroomPalette.TextSecondary else DarkroomPalette.Emerald,
                                                    fontSize = 10.sp,
                                                )
                                            }
                                            Text(
                                                slot.name,
                                                color = DarkroomPalette.TextPrimary,
                                                fontSize = 11.sp,
                                                maxLines = 1,
                                                overflow = TextOverflow.Ellipsis,
                                            )
                                        }
                                    }
                                }
                            }

                            state.loadedNp3?.let { np3 ->
                                Surface(
                                    color = DarkroomPalette.BgCard,
                                    shape = RoundedCornerShape(10.dp),
                                    modifier = Modifier
                                        .fillMaxWidth()
                                        .border(1.dp, DarkroomPalette.NikonGold.copy(alpha = 0.45f), RoundedCornerShape(10.dp)),
                                ) {
                                    Column(Modifier.padding(10.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                            Column(Modifier.weight(1f)) {
                                                Text("已选配方：${np3.name} (v${np3.version})", color = DarkroomPalette.TextPrimary, fontWeight = FontWeight.Bold, fontSize = 12.sp)
                                                Text("DataSet ${np3.dataset.size}B · Base=${np3.baseId}", color = DarkroomPalette.TextSecondary, fontSize = 10.sp, fontFamily = FontFamily.Monospace)
                                            }
                                            Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                                                OutlinedButton(
                                                    onClick = onApplyLoadedNp3ToPreview,
                                                    contentPadding = PaddingValues(horizontal = 8.dp, vertical = 4.dp),
                                                ) {
                                                    Text("套色预览", fontSize = 11.sp, color = DarkroomPalette.NikonGold)
                                                }
                                                Button(
                                                    onClick = { onWriteLoadedNp3(state.selectedPcSlotIndex) },
                                                    enabled = !state.isPcBusy && state.connectedCameraName != null,
                                                    colors = ButtonDefaults.buttonColors(containerColor = DarkroomPalette.NikonGold, contentColor = Color.Black),
                                                    contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
                                                ) {
                                                    Text("写入 C${state.selectedPcSlotIndex}", fontSize = 11.sp, fontWeight = FontWeight.Bold)
                                                }
                                            }
                                        }

                                        Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(4.dp)) {
                                            listOf(
                                                Triple("对比", np3.contrast, 12),
                                                Triple("亮度", np3.brightness, 6),
                                                Triple("饱和", np3.saturation, 12),
                                                Triple("色相", np3.hue, 12),
                                                Triple("锐度", np3.sharpening, 2),
                                                Triple("清晰", np3.clarity, 20),
                                            ).forEach { (lbl, v, _) ->
                                                val tint = when {
                                                    v > 0 -> DarkroomPalette.NikonGold
                                                    v < 0 -> DarkroomPalette.Sky
                                                    else -> DarkroomPalette.TextSecondary
                                                }
                                                Column(
                                                    modifier = Modifier
                                                        .weight(1f)
                                                        .clip(RoundedCornerShape(6.dp))
                                                        .background(DarkroomPalette.BgPanel)
                                                        .padding(vertical = 5.dp),
                                                    horizontalAlignment = Alignment.CenterHorizontally,
                                                ) {
                                                    Text(lbl, color = DarkroomPalette.TextSecondary, fontSize = 9.sp)
                                                    Text(
                                                        if (v > 0) "+$v" else "$v",
                                                        color = tint,
                                                        fontSize = 11.sp,
                                                        fontWeight = FontWeight.Bold,
                                                        fontFamily = FontFamily.Monospace,
                                                    )
                                                }
                                            }
                                        }

                                        if (np3.warnings.isNotEmpty()) {
                                            Text(np3.warnings.joinToString("；"), color = DarkroomPalette.Amber, fontSize = 10.sp)
                                        }
                                    }
                                }
                            }

                            Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
                                Text("快捷配方写入 C${state.selectedPcSlotIndex}", color = DarkroomPalette.TextSecondary, fontSize = 11.sp, modifier = Modifier.weight(1f))
                                val cur = state.pcSlots.firstOrNull { it.slotIndex == state.selectedPcSlotIndex }
                                if (cur != null && !cur.isEmpty) {
                                    TextButton(
                                        onClick = { onClearPcSlot(state.selectedPcSlotIndex) },
                                        enabled = !state.isPcBusy && state.connectedCameraName != null,
                                    ) {
                                        Text("清空 C${state.selectedPcSlotIndex}", color = MaterialTheme.colorScheme.error, fontSize = 11.sp)
                                    }
                                }
                            }

                            BUILTIN_CAMERA_PC_RECIPES.forEach { recipe ->
                                Surface(
                                    color = DarkroomPalette.BgCard,
                                    shape = RoundedCornerShape(8.dp),
                                    modifier = Modifier.fillMaxWidth(),
                                ) {
                                    Row(
                                        Modifier.padding(horizontal = 10.dp, vertical = 7.dp),
                                        verticalAlignment = Alignment.CenterVertically,
                                    ) {
                                        Column(Modifier.weight(1f)) {
                                            Text(recipe.title, color = DarkroomPalette.TextPrimary, fontSize = 12.sp, fontWeight = FontWeight.SemiBold)
                                            Text(recipe.subtitle, color = DarkroomPalette.TextSecondary, fontSize = 10.sp)
                                        }
                                        OutlinedButton(
                                            onClick = { onWriteBuiltinPc(recipe, state.selectedPcSlotIndex) },
                                            enabled = !state.isPcBusy && state.connectedCameraName != null,
                                            contentPadding = PaddingValues(horizontal = 10.dp, vertical = 4.dp),
                                        ) {
                                            Text("写入", fontSize = 11.sp)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

private fun Color.opacityCompat(alpha: Float): Color = this.copy(alpha = alpha)
