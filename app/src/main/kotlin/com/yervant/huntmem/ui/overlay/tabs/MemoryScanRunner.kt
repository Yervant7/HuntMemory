/*
 * HuntMemory - Process Memory Editor & Scanner for Android
 * Copyright (C) 2026 Yervant7
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <https://www.gnu.org/licenses/>.
 *
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

package com.yervant.huntmem.ui.overlay.tabs

import android.content.Context
import com.yervant.huntmem.backend.MemoryEngine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch

/**
 * Lifecycle-scoped controller for executing memory scans and refinements.
 *
 * Owned by `OverlayService` (`lifecycleScope`) so minimizing the overlay menu or switching
 * tabs does not cancel an active scan or leave `MemoryScanRepository.isScanOnGoing` stuck in `true`.
 */
class MemoryScanRunner(
    private val scope: CoroutineScope
) {
    private val lock = Any()
    private var activeJob: Job? = null

    private val _pendingError = MutableStateFlow<String?>(null)
    val pendingError: StateFlow<String?> = _pendingError.asStateFlow()

    /** Clears the currently displayed scan error after it has been consumed by the UI. */
    fun consumeError() {
        _pendingError.value = null
    }

    /**
     * Launches a memory scan or refinement for [tabState] on the owning service scope.
     * Ignored if another scan job is currently active.
     */
    fun startScan(
        context: Context,
        tabState: TabState,
        scanOptions: ScanOptions
    ) {
        val appContext = context.applicationContext
        val wasInitial = !tabState.initialScanDone.value

        synchronized(lock) {
            if (activeJob?.isActive == true) {
                return
            }

            MemoryScanRepository.isScanOnGoing.value = true
            activeJob = scope.launch {
                val job = currentCoroutineContext()[Job]
                try {
                    onNextScanClicked(
                        scanOptions = scanOptions,
                        onBeforeScanStart = {},
                        onScanDone = {
                            if (wasInitial) {
                                tabState.title.value = tabState.scanInputVal.value.ifBlank {
                                    "? (Unknown)"
                                }
                            }
                            tabState.initialScanDone.value = true
                            updateMatches(appContext, tabState)
                        },
                        onScanError = { error ->
                            _pendingError.value = formatFriendlyScanError(
                                context = appContext,
                                error = error,
                                input = tabState.scanInputVal.value,
                                valueType = scanOptions.valueType
                            )
                        },
                        onScanFinished = {
                            MemoryScanRepository.isScanOnGoing.value = false
                        },
                        tabState = tabState
                    )
                } catch (ce: CancellationException) {
                    MemoryEngine.cancelScan()
                    throw ce
                } finally {
                    MemoryScanRepository.isScanOnGoing.value = false
                    synchronized(lock) {
                        if (activeJob === job) {
                            activeJob = null
                        }
                    }
                }
            }
        }
    }

    /**
     * Cancels any active scan when `OverlayService` is destroyed.
     * Must be invoked before `super.onDestroy()` cancels `lifecycleScope`.
     */
    fun shutdown() {
        val jobToCancel: Job?
        synchronized(lock) {
            jobToCancel = activeJob
            activeJob = null
        }
        jobToCancel?.cancel()
        MemoryScanRepository.isScanOnGoing.value = false
    }
}
