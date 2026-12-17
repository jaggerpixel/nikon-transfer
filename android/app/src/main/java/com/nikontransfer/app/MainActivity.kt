package com.nikontransfer.app

import android.Manifest
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.activity.viewModels
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import com.nikontransfer.app.ui.NikonTransferScreen

class MainActivity : ComponentActivity() {
    private val viewModel: TransferViewModel by viewModels()

    private val permissionLauncher =
        registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
            viewModel.startDiscovery()
        }

    private val cubePickerLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            uri?.let(viewModel::importCubeUri)
        }

    private val np3PickerLauncher =
        registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
            uri?.let(viewModel::importNp3Uri)
        }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        requestDiscoveryPermissions()

        setContent {
            val state by viewModel.uiState.collectAsState()
            MaterialTheme(colorScheme = darkColorScheme()) {
                NikonTransferScreen(
                    state = state,
                    onManualHostChange = viewModel::updateManualHost,
                    onStartDiscovery = viewModel::startDiscovery,
                    onConnect = viewModel::connect,
                    onDisconnect = viewModel::disconnect,
                    onSelectStorage = viewModel::selectStorage,
                    onSelectFilter = viewModel::setFilter,
                    onToggleSelect = viewModel::toggleSelect,
                    onSelectAll = viewModel::selectAllFiltered,
                    onClearSelection = viewModel::clearSelection,
                    onLoadThumbnail = viewModel::loadThumbnail,
                    onOpenPreview = viewModel::openLargePreview,
                    onStepPreviewPhoto = viewModel::stepPreviewPhoto,
                    onDismissPreview = viewModel::dismissPreview,
                    onDownloadSingle = viewModel::downloadSingle,
                    onDownloadSelected = viewModel::downloadSelected,
                    onCancelDownload = viewModel::cancelDownload,
                    onSelectColorPreset = viewModel::selectColorPreset,
                    onUpdateLutIntensity = viewModel::updateLutIntensity,
                    onToggleShowOriginal = viewModel::toggleShowOriginal,
                    onToggleBakePreset = viewModel::setBakePresetOnExport,
                    onPickCubeFile = { cubePickerLauncher.launch(arrayOf("*/*")) },
                    onOpenPcDialog = viewModel::openPcDialog,
                    onDismissPcDialog = viewModel::dismissPcDialog,
                    onSelectPcSlot = viewModel::selectPcSlot,
                    onRefreshPcSlots = viewModel::refreshPictureControlSlots,
                    onPickNp3File = { np3PickerLauncher.launch(arrayOf("*/*")) },
                    onRecipeSearchChange = viewModel::updateRecipeSearch,
                    onSelectRecipeCategory = viewModel::selectRecipeCategory,
                    onSelectBundledRecipe = viewModel::selectBundledRecipe,
                    onWriteBuiltinPc = viewModel::writeBuiltinPcToSlot,
                    onWriteLoadedNp3 = viewModel::writeLoadedNp3ToSlot,
                    onApplyLoadedNp3ToPreview = viewModel::applyLoadedNp3ToPreview,
                    onClearPcSlot = viewModel::clearPcSlot,
                )
            }
        }
    }

    private fun requestDiscoveryPermissions() {
        val perms = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            arrayOf(Manifest.permission.NEARBY_WIFI_DEVICES)
        } else {
            arrayOf(Manifest.permission.ACCESS_FINE_LOCATION)
        }
        permissionLauncher.launch(perms)
    }
}
