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

import android.annotation.SuppressLint
import android.content.Context
import android.util.Log
import com.yervant.huntmem.BuildConfig
import dalvik.annotation.optimization.FastNative
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.io.File
import java.util.concurrent.atomic.AtomicLong

object NativeBridge {

    private const val LIB_NAME = "hmem_jni"
    private const val TAG = "NativeBridge"

    const val MAP_FLAG_REQUIRE_READ = 1 shl 0
    const val MAP_FLAG_REQUIRE_WRITE = 1 shl 1
    const val MAP_FLAG_INCLUDE_SWAPPED = 1 shl 2
    const val MAP_FLAGS_DEFAULT = MAP_FLAG_REQUIRE_READ or MAP_FLAG_INCLUDE_SWAPPED
    const val PINNED_HMKPM_VERSION = BuildConfig.HMKPM_VERSION
    const val FSNOTIFY_MODE_OFF = 0
    const val FSNOTIFY_MODE_GLOBAL = 1
    const val FSNOTIFY_MODE_CALLER_UIDS = 2
    const val FSNOTIFY_MAX_UIDS = 16
    const val KERNEL_SCAN_FLAG_SKIP_UNACCESSED = 1 shl 3
    const val KERNEL_SCAN_FLAG_LOW_CONTENTION = 1 shl 4
    const val KERNEL_SCAN_FLAGS_MASK =
        KERNEL_SCAN_FLAG_SKIP_UNACCESSED or KERNEL_SCAN_FLAG_LOW_CONTENTION
    @Volatile
    private var isLibraryLoaded = false

    val isLoaded: Boolean
        get() = isLibraryLoaded

    /**
     * Loads the native library. Must be invoked ONLY in the root daemon process (HMemService).
     * Does NOT run or autoload in the normal app process.
     */
    @SuppressLint("UnsafeDynamicallyLoadedCode")
    fun loadLibrary(context: Context? = null, customLibDir: String? = null) {
        if (isLibraryLoaded) return

        val expectedLibDir = context?.applicationInfo?.nativeLibraryDir
            ?.takeIf { it.isNotBlank() }
            ?.let { runCatching { File(it).canonicalFile }.getOrNull() }

        // 1. Try explicit directory only if it matches the app's canonical nativeLibraryDir
        if (!customLibDir.isNullOrBlank() && expectedLibDir != null) {
            try {
                val candidateDir = File(customLibDir).canonicalFile
                if (candidateDir == expectedLibDir) {
                    val libFile = File(candidateDir, "lib$LIB_NAME.so").canonicalFile
                    if (libFile.parentFile == expectedLibDir && libFile.isFile) {
                        System.load(libFile.absolutePath)
                        isLibraryLoaded = true
                        Log.i(TAG, "Native library loaded from verified directory: ${libFile.absolutePath}")
                        return
                    } else {
                        Log.w(TAG, "lib$LIB_NAME.so not found in verified directory")
                    }
                } else {
                    Log.w(TAG, "Rejected untrusted native library directory")
                }
            } catch (e: Throwable) {
                Log.w(TAG, "Failed loading from customLibDir: ${e.message}")
            }
        }

        // 2. Try context.applicationInfo.nativeLibraryDir directly
        if (expectedLibDir != null) {
            try {
                val libFile = File(expectedLibDir, "lib$LIB_NAME.so").canonicalFile
                if (libFile.parentFile == expectedLibDir && libFile.isFile) {
                    System.load(libFile.absolutePath)
                    isLibraryLoaded = true
                    Log.i(TAG, "Native library loaded from nativeLibraryDir: ${libFile.absolutePath}")
                    return
                }
            } catch (e: Throwable) {
                Log.w(TAG, "Failed loading from context.applicationInfo.nativeLibraryDir: ${e.message}")
            }
        }

        // 3. Fallback to standard System.loadLibrary
        try {
            System.loadLibrary(LIB_NAME)
            isLibraryLoaded = true
            Log.i(TAG, "Native library '$LIB_NAME' loaded via System.loadLibrary")
            return
        } catch (e: Throwable) {
            Log.w(TAG, "System.loadLibrary($LIB_NAME) failed: ${e.message}")
        }
    }

    /** returns "error" in error */
    external fun nativeReadMemory(
        pid: Int,
        address: Long,
        valueType: String
    ): String
    fun readMemory(
        pid: Int,
        address: Long,
        valueType: String
    ): String {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeReadMemory(pid, address, valueType)
            } catch (_: Exception) {
                "error"
            }
        } else {
            "error"
        }
    }

    /** Write typed value. Returns 0 success, -1 error */
    external fun nativeWriteMemory(
        pid: Int,
        address: Long,
        value: String,
        valueType: String
    ): Int
    fun writeMemory(
        pid: Int,
        address: Long,
        value: String,
        valueType: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeWriteMemory(pid, address, value, valueType)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    data class HmkpmVersion(
        val available: Boolean,
        val versionStr: String = "",
        val versionCode: Int = 0,
        val features: Long = 0L,
        val isLockless: Boolean = false,
        val lockSource: String = "lockless",
        val mmapLockOffset: Int = -1,
        val pageSize: Int = 4096,
        val kver: Int = 0,
        val kverStr: String = "",
        val vaBits: Int = 0,
        val tbi0: Boolean = false,
        val swPanMode: String = "off",
        val fsnotifyMode: String = "off",
        val supportsRead: Boolean = false,
        val supportsWrite: Boolean = false,
        val supportsReadBatch: Boolean = false,
        val supportsWriteBatch: Boolean = false,
        val supportsV2pBatch: Boolean = false,
        val supportsKernelScan: Boolean = false,
        val supportsLockless: Boolean = false,
        val supportsReadChain: Boolean = false,
        val supportsScanRefine: Boolean = false,
        val supportsEnumRegions: Boolean = false,
        val supportsScanExt: Boolean = false,
        val supportsFsnotifyFilter: Boolean = false,
        val supportsEnumVmas: Boolean = false,
        val supportsFsnotifyCtl: Boolean = false,
        val supportsAfFilter: Boolean = false,
        val supportsIoFlags: Boolean = false,
        val error: String? = null
    )

    data class FsnotifyStatus(
        val available: Boolean,
        val hooked: Boolean = false,
        val mode: String = "off",
        val modeCode: Int = FSNOTIFY_MODE_OFF,
        val uids: List<Int> = emptyList(),
        val error: String? = null
    )

    /** Checks if the HMKPM KernelPatch module is available and responsive. */
    @JvmStatic
    external fun nativeIsHmkpmAvailable(): Boolean
    fun isHmkpmAvailable(): Boolean {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                return s.nativeIsHmkpmAvailable()
            } catch (e: Exception) {
                Log.w(TAG, "nativeIsHmkpmAvailable on root service failed: ${e.message}")
            }
        }
        return false
    }

    private val _hmkpmVersion = MutableStateFlow<HmkpmVersion?>(null)
    val hmkpmVersion: StateFlow<HmkpmVersion?> = _hmkpmVersion.asStateFlow()
    private val hmkpmQueryGeneration = AtomicLong(0L)

    /** Clears the in-process HMKPM version cache (e.g., on root daemon disconnect/reconnect). */
    fun invalidateHmkpmCache() {
        hmkpmQueryGeneration.incrementAndGet()
        _hmkpmVersion.value = null
    }

    /** Retrieves detailed HMKPM version and supported features metadata. */
    external fun nativeGetHmkpmVersionInfo(): String
    fun getHmkpmVersionInfo(forceRefresh: Boolean = false): HmkpmVersion {
        if (!forceRefresh) {
            val cached = _hmkpmVersion.value
            if (cached != null && cached.available) {
                return cached
            }
        }

        val generation = hmkpmQueryGeneration.incrementAndGet()
        val s = HMemServiceConnection.service
        val jsonStr = if (s != null) {
            try {
                s.nativeGetHmkpmVersionInfo()
            } catch (e: Exception) {
                Log.w(TAG, "nativeGetHmkpmVersionInfo on root service failed: ${e.message}")
                ""
            }
        } else {
            ""
        }

        if (jsonStr.isBlank()) {
            val disconnected = HmkpmVersion(available = false, error = "Service disconnected")
            if (hmkpmQueryGeneration.get() == generation && HMemServiceConnection.service === s) {
                _hmkpmVersion.value = disconnected
            }
            return disconnected
        }

        val parsed = try {
            val obj = org.json.JSONObject(jsonStr)
            val available = obj.optBoolean("available", false)
            if (!available) {
                HmkpmVersion(available = false, error = obj.optString("error", "Not available"))
            } else {
                val detectedVersion = obj.optString("version", "")
                if (detectedVersion.isNotBlank() && detectedVersion != PINNED_HMKPM_VERSION) {
                    HmkpmVersion(
                        available = false,
                        versionStr = detectedVersion,
                        error = "Incompatible HMKPM version: pinned to v$PINNED_HMKPM_VERSION, detected v$detectedVersion"
                    )
                } else {
                    HmkpmVersion(
                        available = true,
                        versionStr = detectedVersion.ifBlank { PINNED_HMKPM_VERSION },
                        versionCode = obj.optInt("version_code", 0),
                        features = obj.optLong("features", 0L),
                        isLockless = obj.optBoolean("is_lockless", false),
                        lockSource = obj.optString("lock_source", "lockless"),
                        mmapLockOffset = obj.optInt("mmap_lock_offset", -1),
                        pageSize = obj.optInt("page_size", 4096),
                        kver = obj.optInt("kver", 0),
                        kverStr = obj.optString("kver_str", ""),
                        vaBits = obj.optInt("va_bits", 0),
                        tbi0 = obj.optBoolean("tbi0", false),
                        swPanMode = obj.optString("sw_pan_mode", "off"),
                        fsnotifyMode = obj.optString("fsnotify_mode", "off"),
                        supportsRead = obj.optBoolean("supports_read", false),
                        supportsWrite = obj.optBoolean("supports_write", false),
                        supportsReadBatch = obj.optBoolean("supports_read_batch", false),
                        supportsWriteBatch = obj.optBoolean("supports_write_batch", false),
                        supportsV2pBatch = obj.optBoolean("supports_v2p_batch", false),
                        supportsKernelScan = obj.optBoolean("supports_kernel_scan", false),
                        supportsLockless = obj.optBoolean("supports_lockless", false),
                        supportsReadChain = obj.optBoolean("supports_read_chain", false),
                        supportsScanRefine = obj.optBoolean("supports_scan_refine", false),
                        supportsEnumRegions = obj.optBoolean("supports_enum_regions", false),
                        supportsScanExt = obj.optBoolean("supports_scan_ext", false),
                        supportsFsnotifyFilter = obj.optBoolean("supports_fsnotify_filter", false),
                        supportsEnumVmas = obj.optBoolean("supports_enum_vmas", false),
                        supportsFsnotifyCtl = obj.optBoolean("supports_fsnotify_ctl", false),
                        supportsAfFilter = obj.optBoolean("supports_af_filter", false),
                        supportsIoFlags = obj.optBoolean("supports_io_flags", false)
                    )
                }
            }
        } catch (e: Exception) {
            HmkpmVersion(available = false, error = e.message)
        }

        if (hmkpmQueryGeneration.get() == generation && HMemServiceConnection.service === s) {
            _hmkpmVersion.value = parsed
        }
        return parsed
    }

    private fun parseFsnotifyStatusJson(jsonStr: String): FsnotifyStatus {
        if (jsonStr.isBlank()) {
            return FsnotifyStatus(available = false, error = "Service disconnected")
        }
        return try {
            val obj = org.json.JSONObject(jsonStr)
            val available = obj.optBoolean("available", false)
            if (!available) {
                FsnotifyStatus(available = false, error = obj.optString("error", "Not available"))
            } else {
                val uidsArr = obj.optJSONArray("uids")
                val uids = buildList {
                    if (uidsArr != null) {
                        for (i in 0 until uidsArr.length()) {
                            add(uidsArr.optInt(i))
                        }
                    }
                }
                FsnotifyStatus(
                    available = true,
                    hooked = obj.optBoolean("hooked", false),
                    mode = obj.optString("mode", "off"),
                    modeCode = obj.optInt("mode_code", FSNOTIFY_MODE_OFF),
                    uids = uids
                )
            }
        } catch (e: Exception) {
            FsnotifyStatus(available = false, error = e.message)
        }
    }

    external fun nativeGetFsnotifyStatus(): String
    fun getFsnotifyStatus(): FsnotifyStatus {
        val s = HMemServiceConnection.service ?: return FsnotifyStatus(available = false, error = "Service disconnected")
        val jsonStr = try {
            s.nativeGetFsnotifyStatus()
        } catch (e: Exception) {
            Log.w(TAG, "nativeGetFsnotifyStatus failed: ${e.message}")
            ""
        }
        return parseFsnotifyStatusJson(jsonStr)
    }

    external fun nativeSetFsnotifyMode(mode: Int): String
    fun setFsnotifyMode(mode: Int): FsnotifyStatus {
        val s = HMemServiceConnection.service ?: return FsnotifyStatus(available = false, error = "Service disconnected")
        val jsonStr = try {
            s.nativeSetFsnotifyMode(mode)
        } catch (e: Exception) {
            Log.w(TAG, "nativeSetFsnotifyMode failed: ${e.message}")
            ""
        }
        val status = parseFsnotifyStatusJson(jsonStr)
        if (status.available) {
            _hmkpmVersion.update { current ->
                current?.copy(fsnotifyMode = status.mode)
            }
        }
        return status
    }

    external fun nativeSetFsnotifyUids(uids: IntArray): String
    fun setFsnotifyUids(uids: IntArray): FsnotifyStatus {
        val s = HMemServiceConnection.service ?: return FsnotifyStatus(available = false, error = "Service disconnected")
        val jsonStr = try {
            s.nativeSetFsnotifyUids(uids)
        } catch (e: Exception) {
            Log.w(TAG, "nativeSetFsnotifyUids failed: ${e.message}")
            ""
        }
        return parseFsnotifyStatusJson(jsonStr)
    }

    /** Translates virtual addresses to physical addresses in batch via kernel page table walk. */
    external fun nativeTranslateV2P(pid: Int, addresses: LongArray): LongArray?
    fun translateV2P(pid: Int, addresses: LongArray): LongArray? {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeTranslateV2P(pid, addresses)
            } catch (e: Exception) {
                Log.w(TAG, "nativeTranslateV2P failed: ${e.message}")
                null
            }
        } else {
            null
        }
    }

    external fun nativeClearSession(sessionId: String)
    fun clearSession(sessionId: String) {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                s.nativeClearSession(sessionId)
            } catch (_: Exception) {
            }
        }
    }

    /** Batch write binary. Returns count of successful writes */
    external fun nativeBatchWriteBinary(
        pid: Int,
        payload: ByteArray
    ): Int
    fun batchWriteBinary(
        pid: Int,
        payload: ByteArray
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeBatchWriteBinary(pid, payload)
            } catch (_: Exception) {
                0
            }
        } else {
            0
        }
    }

    fun encodeBatchWrites(writes: List<Pair<Long, ByteArray>>): ByteArray {
        var totalSize = 4
        for ((_, data) in writes) {
            totalSize += 8 + 2 + data.size
        }
        val buffer = java.nio.ByteBuffer.allocate(totalSize).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        buffer.putInt(writes.size)
        for ((addr, data) in writes) {
            buffer.putLong(addr)
            buffer.putShort(data.size.toShort())
            buffer.put(data)
        }
        return buffer.array()
    }

    fun valueStringToBytes(value: String, valueType: String): ByteArray? {
        val s = value.trim()
        val vt = valueType.uppercase()
        return try {
            when {
                vt == "BYTE" || vt == "I8" -> {
                    val num = s.decodeIntOrHex()
                    byteArrayOf(num.toByte())
                }
                vt == "SHORT" || vt == "WORD" || vt == "I16" -> {
                    val num = s.decodeIntOrHex()
                    val buf = java.nio.ByteBuffer.allocate(2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putShort(num.toShort())
                    buf.array()
                }
                vt == "INT" || vt == "DWORD" || vt == "I32" || vt == "AUTO" -> {
                    val num = s.decodeLongOrHex()
                    val buf = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putInt(num.toInt())
                    buf.array()
                }
                vt == "LONG" || vt == "QWORD" || vt == "I64" || vt == "XOR" -> {
                    val num = s.decodeLongOrHex()
                    val buf = java.nio.ByteBuffer.allocate(8).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putLong(num)
                    buf.array()
                }
                vt == "FLOAT16" || vt == "F16" || vt == "HALF" || vt == "H" -> {
                    val halfBits: Short = if (s.startsWith("0x", ignoreCase = true) || s.startsWith("-0x", ignoreCase = true)) {
                        s.decodeIntOrHex().toShort()
                    } else {
                        android.util.Half.toHalf(s.toFloat())
                    }
                    val buf = java.nio.ByteBuffer.allocate(2).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putShort(halfBits)
                    buf.array()
                }
                vt == "FLOAT" || vt == "F32" -> {
                    val num = s.toFloat()
                    val buf = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putFloat(num)
                    buf.array()
                }
                vt == "DOUBLE" || vt == "F64" -> {
                    val num = s.toDouble()
                    val buf = java.nio.ByteBuffer.allocate(8).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putDouble(num)
                    buf.array()
                }
                vt == "HEX" -> {
                    val clean = s.replace(" ", "").removePrefix("0x").removePrefix("0X")
                    if (clean.length % 2 != 0) null
                    else ByteArray(clean.length / 2) { i ->
                        clean.substring(i * 2, i * 2 + 2).toInt(16).toByte()
                    }
                }
                vt == "TEXT" || vt == "UTF8" -> {
                    s.toByteArray(Charsets.UTF_8)
                }
                else -> {
                    val num = s.decodeLongOrHex()
                    val buf = java.nio.ByteBuffer.allocate(4).order(java.nio.ByteOrder.LITTLE_ENDIAN)
                    buf.putInt(num.toInt())
                    buf.array()
                }
            }
        } catch (_: Exception) {
            null
        }
    }

    private fun String.decodeIntOrHex(): Int {
        val s = this.trim()
        return if (s.startsWith("0x", ignoreCase = true)) {
            s.substring(2).toLong(16).toInt()
        } else if (s.startsWith("-0x", ignoreCase = true)) {
            -s.substring(3).toLong(16).toInt()
        } else {
            s.toInt()
        }
    }

    private fun String.decodeLongOrHex(): Long {
        val s = this.trim()
        return if (s.startsWith("0x", ignoreCase = true)) {
            s.substring(2).toULong(16).toLong()
        } else if (s.startsWith("-0x", ignoreCase = true)) {
            -s.substring(3).toULong(16).toLong()
        } else {
            s.toLong()
        }
    }

    /** Freeze address to value */
    external fun nativeFreezeAddress(
        pid: Int,
        address: Long,
        value: String,
        valueType: String
    ): Int
    fun freezeAddress(
        pid: Int,
        address: Long,
        value: String,
        valueType: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeFreezeAddress(pid, address, value, valueType)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    /** Unfreeze address */
    external fun nativeUnfreezeAddress(
        pid: Int,
        address: Long
    ): Boolean
    fun unfreezeAddress(
        pid: Int,
        address: Long
    ): Boolean {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeUnfreezeAddress(pid, address)
            } catch (_: Exception) {
                false
            }
        } else {
            false
        }
    }

    /** Unfreeze all addresses */
    external fun nativeUnfreezeAll(): Int
    fun unfreezeAll(): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeUnfreezeAll()
            } catch (_: Exception) {
                0
            }
        } else {
            0
        }
    }

    /** Check if address is frozen */
    external fun nativeIsAddressFrozen(
        pid: Int,
        address: Long
    ): Boolean
    fun isAddressFrozen(
        pid: Int,
        address: Long
    ): Boolean {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeIsAddressFrozen(pid, address)
            } catch (_: Exception) {
                false
            }
        } else {
            false
        }
    }

    /** Checks whether target PID exists via zero-FD kill(pid, 0) in UID 0 daemon. */
    @FastNative
    external fun nativeIsProcessAlive(pid: Int): Boolean

    fun isProcessAlive(pid: Int): Boolean {
        val s = HMemServiceConnection.service ?: return false
        return try {
            s.nativeIsProcessAlive(pid)
        } catch (_: Exception) {
            false
        }
    }

    data class BatchReadEntry(
        val valueStr: String?,
        val isFrozen: Boolean
    )

    data class BatchReadResult(
        val processDead: Boolean,
        val entries: List<BatchReadEntry>
    )

    /** Batch reads typed values and freeze flags in a single Binder IPC transaction. */
    external fun nativeBatchReadWithFreezeBinary(
        pid: Int,
        payload: ByteArray
    ): ByteArray?

    fun batchReadWithFreezeBinary(
        pid: Int,
        payload: ByteArray
    ): ByteArray? {
        val s = HMemServiceConnection.service ?: return null
        return try {
            s.nativeBatchReadWithFreezeBinary(pid, payload)
        } catch (_: Exception) {
            null
        }
    }

    fun valueTypeToBatchCode(valueType: String): Byte = when (valueType.lowercase().trim()) {
        "byte", "i8", "u8", "b" -> 0
        "short", "i16", "u16", "w", "word" -> 1
        "int", "i32", "u32", "d", "dword" -> 2
        "long", "i64", "u64", "q", "qword" -> 3
        "float", "f32", "f", "single" -> 4
        "double", "f64", "d64" -> 5
        "float16", "f16", "half", "h" -> 6
        "obscured_int", "obscuredint", "actk_int", "xor_int", "xor_i32", "xori32", "obscured" -> 7
        "obscured_float", "obscuredfloat", "actk_float", "xor_float", "xor_f32", "xorf32" -> 8
        "obscured_double", "obscureddouble", "actk_double", "xor_double", "xor_f64", "xorf64" -> 9
        "obscured_long", "obscuredlong", "actk_long", "xor_long", "xor_i64", "xori64" -> 10
        "big_double", "bigdouble" -> 11
        else -> 2
    }

    fun encodeBatchReadRequest(items: List<Pair<Long, String>>): ByteArray {
        val totalSize = 4 + items.size * 9
        val buffer = java.nio.ByteBuffer.allocate(totalSize).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        buffer.putInt(items.size)
        for ((addr, valueType) in items) {
            buffer.putLong(addr)
            buffer.put(valueTypeToBatchCode(valueType))
        }
        return buffer.array()
    }

    fun decodeBatchReadWithFreeze(bytes: ByteArray?): BatchReadResult? {
        if (bytes == null || bytes.size < 5) return null
        val buffer = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        val status = buffer.get().toInt() and 0xFF
        val count = buffer.int
        if (status == 1) {
            return BatchReadResult(processDead = true, entries = emptyList())
        }
        val entries = ArrayList<BatchReadEntry>(count.coerceAtLeast(0))
        for (i in 0 until count) {
            if (buffer.remaining() < 2) break
            val flags = buffer.get().toInt() and 0xFF
            val readOk = (flags and (1 shl 0)) != 0
            val isFrozen = (flags and (1 shl 1)) != 0
            val valLen = buffer.get().toInt() and 0xFF
            val valueStr = if (valLen > 0 && buffer.remaining() >= valLen) {
                val start = buffer.position()
                buffer.position(start + valLen)
                if (readOk) String(bytes, start, valLen, Charsets.UTF_8) else null
            } else {
                if (readOk && valLen == 0) "" else null
            }
            entries.add(BatchReadEntry(valueStr = valueStr, isFrozen = isFrozen))
        }
        return BatchReadResult(processDead = false, entries = entries)
    }

    /**
     * Writes an obscured value (XOR keypair) into process memory at the specified address.
     *
     * JNI Contract:
     * - `pid`: Target process ID (> 0).
     * - `address`: 64-bit virtual memory address.
     * - `value`: Non-null string representation of the desired decoded value (e.g., "100", "99.5").
     * - `obscuredType`: Obscured type name ("obscured_int", "obscured_float", "obscured_double", "obscured_long").
     * - Returns 0 on success, -1 on failure.
     */
    external fun nativeWriteObscured(
        pid: Int,
        address: Long,
        value: String,
        obscuredType: String
    ): Int

    /**
     * High-level wrapper to write an obscured value via root IPC service.
     *
     * @param pid Target process ID.
     * @param address 64-bit virtual memory address.
     * @param value Target decoded value as string.
     * @param obscuredType Type identifier ("obscured_int", "obscured_float", "obscured_double", "obscured_long").
     * @return 0 on success, -1 on failure or if root service is disconnected.
     */
    fun writeObscured(
        pid: Int,
        address: Long,
        value: String,
        obscuredType: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeWriteObscured(pid, address, value, obscuredType)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    /**
     * Writes a BigDouble scientific notation struct (mantissa & exponent) into process memory.
     *
     * JNI Contract:
     * - `pid`: Target process ID (> 0).
     * - `address`: 64-bit virtual memory address.
     * - `value`: Non-null scientific notation string (e.g. "1.5e10", "1500000").
     * - Returns 0 on success, -1 on failure.
     */
    external fun nativeWriteBigDouble(
        pid: Int,
        address: Long,
        value: String
    ): Int

    /**
     * High-level wrapper to write a BigDouble struct via root IPC service.
     *
     * @param pid Target process ID.
     * @param address 64-bit virtual memory address.
     * @param value Scientific notation string (e.g. "1.5e10", "1500000").
     * @return 0 on success, -1 on failure or if root service is disconnected.
     */
    fun writeBigDouble(
        pid: Int,
        address: Long,
        value: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeWriteBigDouble(pid, address, value)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    /**
     * Executes a Lua script with sandboxed process memory access.
     *
     * JNI Contract:
     * - `pid`: Target process ID (> 0).
     * - `script`: Non-null string containing Lua script code.
     * - `callback`: Optional ILuaUiCallback instance for interactive UI/canvas/console bridging.
     * - Returns JSON string: `{"success":bool,"output":string,"error":string|null,"result":string|null}`.
     */
    external fun nativeRunLuaScript(
        pid: Int,
        script: String,
        callback: com.yervant.huntmem.ILuaUiCallback?
    ): String

    /**
     * Cancels / interrupts currently running Lua script.
     * Lock-free atomic flag store; safe for `@FastNative`.
     */
    @FastNative
    external fun nativeCancelLuaScript()

    /**
     * Configures the sandbox dump directory for `hmem.dump_memory`.
     * Invoked internally by `HMemService.onBind` in the root daemon process only.
     */
    external fun nativeSetSandboxDumpDir(dirPath: String)

    /**
     * High-level wrapper to run a Lua script via root IPC service.
     *
     * @param pid Target process ID.
     * @param script Lua 5.4 script code to execute.
     * @param callback Optional UI callback for dialogs, logs, canvas, and menus.
     * @return JSON response string with execution results.
     */
    fun runLuaScript(
        pid: Int,
        script: String,
        callback: com.yervant.huntmem.ILuaUiCallback? = null
    ): String {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeRunLuaScript(pid, script, callback)
            } catch (e: Exception) {
                "{\"success\":false,\"output\":\"\",\"error\":\"Service error: ${e.message}\",\"result\":null}"
            }
        } else {
            "{\"success\":false,\"output\":\"\",\"error\":\"Root service not connected\",\"result\":null}"
        }
    }

    /**
     * High-level wrapper to cancel running Lua script via root IPC service.
     */
    fun cancelLuaScript() {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                s.nativeCancelLuaScript()
            } catch (e: Throwable) {
                Log.w(TAG, "nativeCancelLuaScript on root service failed: ${e.message}")
            }
        }
    }

    /**
     * Retrieves the base virtual memory address of a loaded shared library or module.
     */
    external fun nativeGetModuleBase(
        pid: Int,
        moduleName: String
    ): Long

    fun getModuleBase(
        pid: Int,
        moduleName: String
    ): Long {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetModuleBase(pid, moduleName)
            } catch (_: Exception) {
                0L
            }
        } else {
            0L
        }
    }

    /**
     * Resolves a multi-level pointer chain in target process memory.
     */
    external fun nativeResolvePointerChain(
        pid: Int,
        baseExpr: String,
        offsetsJson: String
    ): Long

    fun resolvePointerChain(
        pid: Int,
        baseExpr: String,
        offsetsJson: String
    ): Long {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeResolvePointerChain(pid, baseExpr, offsetsJson)
            } catch (_: Exception) {
                0L
            }
        } else {
            0L
        }
    }

    // === FAST BINARY & PAGINATED IPC BINDINGS ===

    external fun nativeGetMemoryMapsBinary(
        pid: Int,
        requireRead: Boolean,
        requireWrite: Boolean,
        includeSwapped: Boolean,
        minSize: Long,
        filterTypes: String,
        custom: String
    ): ByteArray?

    fun getMemoryMapsBinary(
        pid: Int,
        requireRead: Boolean = true,
        requireWrite: Boolean = false,
        includeSwapped: Boolean = true,
        minSize: Long = 0L,
        filterTypes: String = "",
        custom: String = ""
    ): ByteArray? {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetMemoryMapsBinary(pid, requireRead, requireWrite, includeSwapped, minSize, filterTypes, custom)
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
    }

    external fun nativeGetResultsCount(sessionId: String): Int

    fun getResultsCount(sessionId: String): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetResultsCount(sessionId)
            } catch (_: Exception) {
                0
            }
        } else {
            0
        }
    }

    external fun nativeGetResultsPage(sessionId: String, offset: Int, limit: Int): ByteArray?

    fun getResultsPage(sessionId: String, offset: Int, limit: Int): ByteArray? {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetResultsPage(sessionId, offset, limit)
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
    }

    external fun nativeRefreshResultsPage(pid: Int, sessionId: String, offset: Int, limit: Int): ByteArray?

    fun refreshResultsPage(pid: Int, sessionId: String, offset: Int, limit: Int): ByteArray? {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeRefreshResultsPage(pid, sessionId, offset, limit)
            } catch (_: Exception) {
                null
            }
        } else {
            null
        }
    }

    external fun nativeScanMemoryFast(
        pid: Int,
        sessionId: String,
        value: String,
        valueType: String,
        filterTypes: String,
        customFilter: String,
        operator: String,
        mapFlags: Int,
        minSize: Long
    ): Int

    fun scanMemoryFast(
        pid: Int,
        sessionId: String,
        value: String,
        valueType: String,
        filterTypes: String = "",
        customFilter: String = "",
        operator: String = "equal",
        mapFlags: Int = MAP_FLAGS_DEFAULT,
        minSize: Long = 0L
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeScanMemoryFast(
                    pid, sessionId, value, valueType, filterTypes, customFilter, operator, mapFlags, minSize
                )
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeScanRangeFast(
        pid: Int,
        sessionId: String,
        minValue: String,
        maxValue: String,
        valueType: String,
        filterTypes: String,
        customFilter: String,
        mapFlags: Int,
        minSize: Long
    ): Int

    fun scanRangeFast(
        pid: Int,
        sessionId: String,
        minValue: String,
        maxValue: String,
        valueType: String,
        filterTypes: String = "",
        customFilter: String = "",
        mapFlags: Int = MAP_FLAGS_DEFAULT,
        minSize: Long = 0L
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeScanRangeFast(
                    pid, sessionId, minValue, maxValue, valueType, filterTypes, customFilter, mapFlags, minSize
                )
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeScanGroupFast(
        pid: Int,
        sessionId: String,
        groupSpec: String,
        valueType: String,
        filterTypes: String,
        customFilter: String,
        mapFlags: Int,
        minSize: Long
    ): Int

    fun scanGroupFast(
        pid: Int,
        sessionId: String,
        groupSpec: String,
        valueType: String,
        filterTypes: String = "",
        customFilter: String = "",
        mapFlags: Int = MAP_FLAGS_DEFAULT,
        minSize: Long = 0L
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeScanGroupFast(
                    pid, sessionId, groupSpec, valueType, filterTypes, customFilter, mapFlags, minSize
                )
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeScanObscuredFast(
        pid: Int,
        sessionId: String,
        value: String,
        obscuredType: String,
        filterTypes: String,
        customFilter: String,
        mapFlags: Int,
        minSize: Long
    ): Int

    fun scanObscuredFast(
        pid: Int,
        sessionId: String,
        value: String,
        obscuredType: String,
        filterTypes: String = "",
        customFilter: String = "",
        mapFlags: Int = MAP_FLAGS_DEFAULT,
        minSize: Long = 0L
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeScanObscuredFast(
                    pid, sessionId, value, obscuredType, filterTypes, customFilter, mapFlags, minSize
                )
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeScanBigDoubleFast(
        pid: Int,
        sessionId: String,
        value: String,
        filterTypes: String,
        customFilter: String,
        mapFlags: Int,
        minSize: Long
    ): Int

    fun scanBigDoubleFast(
        pid: Int,
        sessionId: String,
        value: String,
        filterTypes: String = "",
        customFilter: String = "",
        mapFlags: Int = MAP_FLAGS_DEFAULT,
        minSize: Long = 0L
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeScanBigDoubleFast(
                    pid, sessionId, value, filterTypes, customFilter, mapFlags, minSize
                )
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeFilterMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String,
        operator: String
    ): Int

    fun filterMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String,
        operator: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeFilterMatchesFast(pid, sessionId, targetValue, operator)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeFilterRangeMatchesFast(
        pid: Int,
        sessionId: String,
        minValue: String,
        maxValue: String
    ): Int

    fun filterRangeMatchesFast(
        pid: Int,
        sessionId: String,
        minValue: String,
        maxValue: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeFilterRangeMatchesFast(pid, sessionId, minValue, maxValue)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeFilterObscuredMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String,
        obscuredType: String
    ): Int

    fun filterObscuredMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String,
        obscuredType: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeFilterObscuredMatchesFast(pid, sessionId, targetValue, obscuredType)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    external fun nativeFilterBigDoubleMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String
    ): Int

    fun filterBigDoubleMatchesFast(
        pid: Int,
        sessionId: String,
        targetValue: String
    ): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeFilterBigDoubleMatchesFast(pid, sessionId, targetValue)
            } catch (_: Exception) {
                -1
            }
        } else {
            -1
        }
    }

    @FastNative
    external fun nativeSetScanEngineMode(mode: Int)

    fun setScanEngineMode(mode: Int) {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                s.nativeSetScanEngineMode(mode)
            } catch (_: Exception) {}
        }
    }

    @FastNative
    external fun nativeGetScanEngineMode(): Int

    fun getScanEngineMode(): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetScanEngineMode()
            } catch (_: Exception) {
                0
            }
        } else {
            0
        }
    }

    @FastNative
    external fun nativeSetKernelScanFlags(flags: Int)

    fun setKernelScanFlags(flags: Int) {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                s.nativeSetKernelScanFlags(flags and KERNEL_SCAN_FLAGS_MASK)
            } catch (_: Exception) {}
        }
    }

    @FastNative
    external fun nativeGetKernelScanFlags(): Int

    fun getKernelScanFlags(): Int {
        val s = HMemServiceConnection.service
        return if (s != null) {
            try {
                s.nativeGetKernelScanFlags()
            } catch (_: Exception) {
                0
            }
        } else {
            0
        }
    }

    @FastNative
    external fun nativeCancelScan()

    fun cancelScan() {
        val s = HMemServiceConnection.service
        if (s != null) {
            try {
                s.nativeCancelScan()
            } catch (e: Throwable) {
                Log.w(TAG, "nativeCancelScan on root service failed: ${e.message}")
            }
        }
    }

    external fun nativeSaveSessionCheckpoint(sessionId: String): Boolean

    fun saveSessionCheckpoint(sessionId: String): Boolean {
        val s = HMemServiceConnection.service ?: return false
        return try {
            s.nativeSaveSessionCheckpoint(sessionId)
        } catch (e: Exception) {
            Log.w(TAG, "nativeSaveSessionCheckpoint failed: ${e.message}")
            false
        }
    }

    external fun nativeUndoSession(sessionId: String): Int

    fun undoSession(sessionId: String): Int {
        val s = HMemServiceConnection.service ?: return -1
        return try {
            s.nativeUndoSession(sessionId)
        } catch (e: Exception) {
            Log.w(TAG, "nativeUndoSession failed: ${e.message}")
            -1
        }
    }

    external fun nativeGetSessionUndoCount(sessionId: String): Int

    fun getSessionUndoCount(sessionId: String): Int {
        val s = HMemServiceConnection.service ?: return 0
        return try {
            s.nativeGetSessionUndoCount(sessionId)
        } catch (e: Exception) {
            Log.w(TAG, "nativeGetSessionUndoCount failed: ${e.message}")
            0
        }
    }

    external fun nativeIsSessionSaved(sessionId: String): Boolean

    fun isSessionSaved(sessionId: String): Boolean {
        val s = HMemServiceConnection.service ?: return false
        return try {
            s.nativeIsSessionSaved(sessionId)
        } catch (e: Exception) {
            Log.w(TAG, "nativeIsSessionSaved failed: ${e.message}")
            false
        }
    }

    external fun nativeCloneSession(sourceSessionId: String, targetSessionId: String): Int

    fun cloneSession(sourceSessionId: String, targetSessionId: String): Int {
        val s = HMemServiceConnection.service ?: return -1
        return try {
            s.nativeCloneSession(sourceSessionId, targetSessionId)
        } catch (e: Exception) {
            Log.w(TAG, "nativeCloneSession failed: ${e.message}")
            -1
        }
    }

    external fun nativeCopyMatchesToSession(
        sourceSessionId: String,
        targetSessionId: String,
        addresses: LongArray
    ): Int

    fun copyMatchesToSession(
        sourceSessionId: String,
        targetSessionId: String,
        addresses: LongArray
    ): Int {
        val s = HMemServiceConnection.service ?: return -1
        return try {
            s.nativeCopyMatchesToSession(sourceSessionId, targetSessionId, addresses)
        } catch (e: Exception) {
            Log.w(TAG, "nativeCopyMatchesToSession failed: ${e.message}")
            -1
        }
    }

    // === HIGH-PERFORMANCE ZERO-JSON BYTEBUFFER DECODERS ===

    fun decodeMemoryRegions(bytes: ByteArray?): List<MemoryEngine.MemoryMapEntry> {
        if (bytes == null || bytes.size < 4) return emptyList()
        val buffer = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        val count = buffer.int
        val list = ArrayList<MemoryEngine.MemoryMapEntry>(count.coerceAtLeast(0))
        for (i in 0 until count) {
            val start = buffer.long
            val end = buffer.long
            val offset = buffer.long
            val mergedCount = buffer.int
            val permBytes = ByteArray(4)
            buffer.get(permBytes)
            val permissions = String(permBytes, Charsets.US_ASCII).trim()
            val pathLen = buffer.short.toInt() and 0xFFFF
            val pathBytes = ByteArray(pathLen)
            buffer.get(pathBytes)
            val path = String(pathBytes, Charsets.UTF_8)
            list.add(
                MemoryEngine.MemoryMapEntry(
                    start = start,
                    end = end,
                    permissions = permissions,
                    offset = offset,
                    path = path,
                    mergedCount = mergedCount
                )
            )
        }
        return list
    }

    fun decodeMatchesPage(
        sessionId: String,
        bytes: ByteArray?,
        pid: Int
    ): Pair<Int, List<MatchInfo>> {
        if (bytes == null || bytes.size < 12) return Pair(0, emptyList())
        val buffer = java.nio.ByteBuffer.wrap(bytes).order(java.nio.ByteOrder.LITTLE_ENDIAN)
        val totalCount = buffer.int
        buffer.int // pageOffset
        val pageCount = buffer.int
        val list = ArrayList<MatchInfo>(pageCount.coerceAtLeast(0))
        for (i in 0 until pageCount) {
            val address = buffer.long
            val regionStart = buffer.long
            val regionEnd = buffer.long
            val vtCode = buffer.get().toInt() and 0xFF
            val valueType = when (vtCode) {
                0 -> "byte"
                1 -> "short"
                2 -> "int"
                3 -> "long"
                4 -> "float"
                5 -> "double"
                6 -> "float16"
                else -> "int"
            }
            val permBytes = ByteArray(4)
            buffer.get(permBytes)
            val permissions = String(permBytes, Charsets.US_ASCII).trim()
            val valLen = buffer.get().toInt() and 0xFF
            val valBytes = ByteArray(valLen)
            buffer.get(valBytes)
            val valStr = String(valBytes, Charsets.UTF_8)
            val pathLen = buffer.short.toInt() and 0xFFFF
            val pathBytes = ByteArray(pathLen)
            buffer.get(pathBytes)
            val path = String(pathBytes, Charsets.UTF_8)

            val parsedValue: Any = when (valueType) {
                "byte" -> valStr.toByteOrNull() ?: 0.toByte()
                "short" -> valStr.toShortOrNull() ?: 0.toShort()
                "float16" -> valStr.toFloatOrNull() ?: 0.0f
                "int" -> valStr.toIntOrNull() ?: 0
                "long" -> valStr.toLongOrNull() ?: 0L
                "float" -> valStr.toFloatOrNull() ?: 0.0f
                "double" -> valStr.toDoubleOrNull() ?: 0.0
                else -> valStr
            }
            val size = when (valueType) {
                "byte" -> 1
                "short", "float16" -> 2
                "int", "float" -> 4
                "long", "double" -> 8
                else -> 4
            }

            list.add(
                MatchInfo(
                    id = "$sessionId-$address-$valueType",
                    pid = pid,
                    address = address,
                    prevValue = parsedValue,
                    valueType = valueType,
                    size = size,
                    memoryRegion = path,
                    regionType = MemoryEngine.determineRegionType(path),
                    regionStart = regionStart,
                    regionEnd = regionEnd,
                    permissions = permissions
                )
            )
        }
        return Pair(totalCount, list)
    }
}
