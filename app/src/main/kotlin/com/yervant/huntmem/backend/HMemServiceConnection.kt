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

package com.yervant.huntmem.backend

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import android.util.Log
import com.topjohnwu.superuser.ipc.RootService
import com.yervant.huntmem.IHMemService
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CoroutineExceptionHandler
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File

object HMemServiceConnection : ServiceConnection {
    private const val TAG = "HMemServiceConnection"

    private val exceptionHandler = CoroutineExceptionHandler { _, throwable ->
        Log.e(TAG, "Unhandled error in connectionScope: ${throwable.message}", throwable)
    }

    private val connectionScope = CoroutineScope(SupervisorJob() + Dispatchers.IO + exceptionHandler)
    private val stateLock = Any()
    private val scanModeChannel = Channel<Int>(Channel.CONFLATED)
    private val kernelScanFlagsChannel = Channel<Int>(Channel.CONFLATED)
    private var modeSyncJob: Job? = null
    private var kernelScanFlagsSyncJob: Job? = null
    private var reconnectJob: Job? = null

    @Volatile
    private var appContext: Context? = null

    @Volatile
    var service: IHMemService? = null
        private set

    private val _isConnected = MutableStateFlow(false)
    val isConnected: StateFlow<Boolean> = _isConnected.asStateFlow()

    @Volatile
    private var binding = false

    fun bind(context: Context, force: Boolean = false) {
        val appCtx = context.applicationContext
        appContext = appCtx
        synchronized(stateLock) {
            if (!force && (service != null || binding)) return
            reconnectJob?.cancel()
            reconnectJob = null
            binding = true
        }
        Log.i(TAG, "Binding to HMemService (force=$force)...")
        connectionScope.launch {
            val sandboxDumpsDir = (appCtx.getExternalFilesDir("dumps") ?: File(appCtx.filesDir, "dumps")).absolutePath
            val intent = Intent(appCtx, HMemService::class.java).apply {
                putExtra("NATIVE_LIB_DIR", appCtx.applicationInfo.nativeLibraryDir)
                putExtra("PACKAGE_NAME", appCtx.packageName)
                putExtra("SANDBOX_DUMPS_DIR", sandboxDumpsDir)
            }
            withContext(Dispatchers.Main) {
                try {
                    RootService.bind(intent, this@HMemServiceConnection)
                } catch (e: Throwable) {
                    Log.e(TAG, "RootService.bind failed: ${e.message}", e)
                    synchronized(stateLock) {
                        binding = false
                    }
                }
            }
        }
    }

    private fun ensureModeSyncWorker() {
        synchronized(stateLock) {
            if (modeSyncJob?.isActive == true) return
            modeSyncJob = connectionScope.launch {
                for (modeCode in scanModeChannel) {
                    try {
                        NativeBridge.setScanEngineMode(modeCode)
                    } catch (ce: CancellationException) {
                        throw ce
                    } catch (t: Throwable) {
                        Log.w(TAG, "Failed to sync scan engine mode ($modeCode): ${t.message}")
                    }
                }
            }
        }
    }

    /** Queues scan engine mode changes for serialized Binder IPC delivery on the connection IO scope. */
    fun syncScanEngineMode(modeCode: Int) {
        scanModeChannel.trySend(modeCode)
        ensureModeSyncWorker()
    }

    private fun ensureKernelScanFlagsSyncWorker() {
        synchronized(stateLock) {
            if (kernelScanFlagsSyncJob?.isActive == true) return
            kernelScanFlagsSyncJob = connectionScope.launch {
                for (flags in kernelScanFlagsChannel) {
                    try {
                        NativeBridge.setKernelScanFlags(flags)
                    } catch (ce: CancellationException) {
                        throw ce
                    } catch (t: Throwable) {
                        Log.w(TAG, "Failed to sync kernel scan flags ($flags): ${t.message}")
                    }
                }
            }
        }
    }

    /** Queues opt-in HMKPM v3.3.0 scan flags for serialized Binder IPC delivery on the connection IO scope. */
    fun syncKernelScanFlags(flags: Int) {
        kernelScanFlagsChannel.trySend(flags and NativeBridge.KERNEL_SCAN_FLAGS_MASK)
        ensureKernelScanFlagsSyncWorker()
    }

    /**
     * Dispatches best-effort cleanup IPC to the root daemon on the process-scoped connection scope
     * so teardown outlives a destroyed `LifecycleService` without attaching `NonCancellable` jobs.
     */
    fun dispatchTeardown(label: String, block: suspend () -> Unit): Job =
        connectionScope.launch {
            try {
                block()
            } catch (ce: CancellationException) {
                throw ce
            } catch (t: Throwable) {
                Log.w(TAG, "Teardown '$label' failed: ${t.message}")
            }
        }

    override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
        synchronized(stateLock) {
            reconnectJob?.cancel()
            reconnectJob = null
            service = IHMemService.Stub.asInterface(binder)
            binding = false
        }
        NativeBridge.invalidateHmkpmCache()
        _isConnected.value = true
        Log.i(TAG, "Root HMemService connected successfully!")
        syncScanEngineMode(MemoryEngine.globalScanEngineMode.code)
        syncKernelScanFlags(MemoryEngine.globalKernelScanFlags)
        connectionScope.launch {
            try {
                NativeBridge.getHmkpmVersionInfo(forceRefresh = true)
            } catch (ce: CancellationException) {
                throw ce
            } catch (t: Throwable) {
                Log.w(TAG, "Initial HMKPM version refresh failed: ${t.message}")
            }
        }
    }

    override fun onServiceDisconnected(name: ComponentName?) {
        synchronized(stateLock) {
            service = null
            binding = false
        }
        NativeBridge.invalidateHmkpmCache()
        _isConnected.value = false
        Log.w(TAG, "Root HMemService disconnected.")
        scheduleReconnect()
    }

    override fun onBindingDied(name: ComponentName?) {
        synchronized(stateLock) {
            service = null
            binding = false
        }
        NativeBridge.invalidateHmkpmCache()
        _isConnected.value = false
        Log.w(TAG, "Root HMemService binding died.")
        scheduleReconnect()
    }

    override fun onNullBinding(name: ComponentName?) {
        synchronized(stateLock) {
            reconnectJob?.cancel()
            reconnectJob = null
            service = null
            binding = false
        }
        NativeBridge.invalidateHmkpmCache()
        _isConnected.value = false
        Log.w(TAG, "Root HMemService null binding.")
    }

    private fun scheduleReconnect() {
        val ctx = appContext ?: return
        synchronized(stateLock) {
            reconnectJob?.cancel()
            reconnectJob = connectionScope.launch {
                delay(500L)
                val shouldBind = synchronized(stateLock) { service == null && !binding }
                if (shouldBind) {
                    withContext(Dispatchers.Main) {
                        bind(ctx, force = false)
                    }
                }
            }
        }
    }
}