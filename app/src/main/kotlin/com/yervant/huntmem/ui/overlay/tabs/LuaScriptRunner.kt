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

import com.yervant.huntmem.backend.HMemServiceConnection
import com.yervant.huntmem.backend.MemoryEngine
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.launch
import java.util.concurrent.atomic.AtomicLong

/**
 * Lifecycle-scoped controller for executing and cancelling Lua 5.4 scripts.
 *
 * Owned by `OverlayService` (`lifecycleScope`) so minimizing the overlay menu or switching
 * tabs does not accidentally cancel long-running scripts (e.g. continuous 2D canvas loops) or leave
 * `LuaUiBridge.isScriptRunning` stuck in `true`.
 */
class LuaScriptRunner(
    private val scope: CoroutineScope
) {
    private companion object {
        val globalRunId = AtomicLong(0L)
    }

    private val lock = Any()
    private var activeJob: Job? = null
    private var stopJob: Job? = null

    /**
     * Starts executing a Lua script against [pid] on `Dispatchers.IO`.
     * Ignored if another script is currently active.
     */
    fun start(pid: Int, scriptCode: String) {
        if (pid <= 0) {
            LuaUiBridge.postLog("[Error] Please attach to a target process in the Processes tab first.")
            return
        }

        synchronized(lock) {
            if (activeJob?.isActive == true) {
                return
            }

            val pendingStop = stopJob
            val currentRunId = globalRunId.incrementAndGet()
            LuaUiBridge.setDialogsEnabled(true)
            LuaUiBridge.setScriptRunning(true)
            LuaUiBridge.postLog("[Script] Starting execution...")

            activeJob = scope.launch(Dispatchers.IO) {
                val job = currentCoroutineContext()[Job]
                try {
                    pendingStop?.join()
                    val result = MemoryEngine.runLuaScript(pid, scriptCode)
                    result.onSuccess { res ->
                        if (res.success) {
                            LuaUiBridge.postLog("[Script] Completed successfully. Result: ${res.result ?: "nil"}")
                        } else {
                            LuaUiBridge.postLog("[Script Error] ${res.error}")
                        }
                    }.onFailure { e ->
                        LuaUiBridge.postLog("[Execution Failed] ${e.message}")
                    }
                } catch (ce: CancellationException) {
                    throw ce
                } catch (e: Throwable) {
                    LuaUiBridge.postLog("[Execution Failed] ${e.message}")
                } finally {
                    if (globalRunId.get() == currentRunId) {
                        LuaUiBridge.cancelPendingDialog()
                        LuaUiBridge.setScriptRunning(false)
                    }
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
     * Requests cooperative cancellation of the currently running Lua script and immediately
     * unblocks any pending synchronous UI dialog without touching the Main Thread for IPC.
     */
    fun stop() {
        LuaUiBridge.postLog("[Script] Stopping script execution...")
        LuaUiBridge.cancelPendingDialog()
        val dispatchedStop = HMemServiceConnection.dispatchTeardown("stopLuaScript") {
            MemoryEngine.stopLuaScript()
        }
        synchronized(lock) {
            stopJob = dispatchedStop
        }
    }

    /**
     * Tears down any active script execution when `OverlayService` is destroyed.
     * Must be called before `super.onDestroy()` cancels `lifecycleScope`.
     */
    fun shutdown() {
        val hadActiveScript: Boolean
        synchronized(lock) {
            hadActiveScript = activeJob?.isActive == true || LuaUiBridge.isScriptRunning.value
            globalRunId.incrementAndGet()
        }
        LuaUiBridge.setDialogsEnabled(false)
        LuaUiBridge.cancelPendingDialog()
        if (hadActiveScript) {
            val dispatchedStop = HMemServiceConnection.dispatchTeardown("shutdownLuaScript") {
                MemoryEngine.stopLuaScript()
            }
            synchronized(lock) {
                stopJob = dispatchedStop
            }
        }
        synchronized(lock) {
            activeJob?.cancel()
            activeJob = null
        }
        LuaUiBridge.setScriptRunning(false)
    }
}
