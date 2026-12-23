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

import android.util.Log
import kotlinx.coroutines.CancellationException
import java.util.UUID
import kotlin.math.abs

class MemoryScanManager {

    suspend fun readMemory(pid: Int, addr: Long, datatype: String): Number? {
        return try {
            val res = MemoryEngine.readMem(pid, addr, datatype).getOrNull()
            if (res != null) {
                when (datatype.lowercase()) {
                    "byte" -> res.toByteOrNull()
                    "short" -> res.toShortOrNull()
                    "float16" -> res.toFloatOrNull()
                    "int" -> res.toIntOrNull()
                    "long" -> res.toLongOrNull()
                    "float" -> res.toFloatOrNull()
                    "double" -> res.toDoubleOrNull()
                    else -> res.toLongOrNull()
                }
            } else {
                Log.w(TAG, "Failed to read $datatype at 0x${addr.toString(16)}")
                null
            }
        } catch (ce: CancellationException) {
            throw ce
        } catch (e: Exception) {
            Log.e(TAG, "Error reading memory at 0x${addr.toString(16)}: ${e.message}")
            null
        }
    }

    suspend fun createMatchFromOffset(address: String, dataType: String?, pid: Int): MatchInfo? {
        val resolvedAddr = MemoryEngine.parseAddressExpression(pid, address) ?: return null
        val type = (dataType ?: "int").lowercase()
        val value: Number = readMemory(pid, resolvedAddr, type) ?: 0

        val size = when (type) {
            "byte" -> 1
            "short", "float16" -> 2
            "int", "float" -> 4
            "long", "double" -> 8
            else -> return null
        }

        return MatchInfo(
            id = UUID.randomUUID().toString(),
            pid = pid,
            address = resolvedAddr,
            prevValue = value,
            valueType = type,
            size = size
        )
    }

    suspend fun scanMemoryValues(
        sessionId: String,
        numValStr: String,
        valueType: String,
        operator: String,
        isNewScan: Boolean,
        selectedRegions: List<MemoryEngine.MemoryRegionType>,
        customFilter: String?
    ): Pair<Int, List<MatchInfo>> {
        val pid = AttachedProcessRepository.getAttachedPid() ?: throw Exception("pid is null")
        val filterTypesStr = selectedRegions.joinToString(",") { it.code }
        val customStr = customFilter ?: ""
        val s = numValStr.trim()
        val vTypeLower = valueType.lowercase()

        // 1. Obscured (XOR key-pair) scanning (e.g. ObscuredInt, ObscuredFloat)
        if (vTypeLower.startsWith("obscured") || s.startsWith("obscured:", ignoreCase = true) || s.startsWith("xor:", ignoreCase = true)) {
            val cleanedVal = s.removePrefix("obscured:").removePrefix("OBSCURED:")
                .removePrefix("xor:").removePrefix("XOR:").trim()
            val oType = if (vTypeLower.startsWith("obscured")) vTypeLower else "obscured_int"
            return if (isNewScan) {
                MemoryEngine.searchObscuredFast(pid, sessionId, cleanedVal, oType, filterTypesStr, customStr).getOrThrow()
            } else {
                MemoryEngine.filterObscuredFast(pid, sessionId, cleanedVal, oType).getOrThrow()
            }
        }

        // 2. Scientific / BigDouble struct scanning (e.g. 1.5e6, bigdouble:1.5,6)
        if (vTypeLower == "bigdouble" || s.startsWith("bigdouble:", ignoreCase = true) || s.startsWith("mantissa:", ignoreCase = true)) {
            val cleanedVal = s.removePrefix("bigdouble:").removePrefix("BIGDOUBLE:")
                .removePrefix("mantissa:").removePrefix("MANTISSA:").trim()
            return if (isNewScan) {
                MemoryEngine.searchBigDoubleFast(pid, sessionId, cleanedVal, filterTypesStr, customStr).getOrThrow()
            } else {
                MemoryEngine.filterBigDoubleFast(pid, sessionId, cleanedVal).getOrThrow()
            }
        }

        // 3. Tolerance / Epsilon / Fuzzy floating point scanning (e.g. 100 +- 0.5 or -100 +- 5%)
        if (s.contains("+-") || s.contains("±")) {
            val delimiter = if (s.contains("+-")) "+-" else "±"
            val parts = s.split(delimiter)
            if (parts.size == 2) {
                val center = parts[0].trim().toDoubleOrNull() ?: 0.0
                val tolStr = parts[1].trim()
                val (minVal, maxVal) = if (tolStr.endsWith("%")) {
                    val pct = abs(tolStr.removeSuffix("%").trim().toDoubleOrNull() ?: 0.0) / 100.0
                    val delta = (abs(center) * pct).coerceAtLeast(0.0001)
                    val lo = minOf(center - delta, center + delta)
                    val hi = maxOf(center - delta, center + delta)
                    Pair(lo.toString(), hi.toString())
                } else {
                    val tol = abs(tolStr.toDoubleOrNull() ?: 0.0)
                    val lo = minOf(center - tol, center + tol)
                    val hi = maxOf(center - tol, center + tol)
                    Pair(lo.toString(), hi.toString())
                }

                val primaryType = if (vTypeLower.contains("double")) "double" else if (vTypeLower.contains("float16")) "float16" else "float"
                return if (isNewScan) {
                    MemoryEngine.searchRangeFast(pid, sessionId, minVal, maxVal, primaryType, filterTypesStr, customStr).getOrThrow()
                } else {
                    MemoryEngine.filterRangeFast(pid, sessionId, minVal, maxVal).getOrThrow()
                }
            }
        }

        // 4. Scaled / Multiplier fixed-point scanning (e.g. 10.5*1000 or scaled:10.5:1000)
        if (s.startsWith("scaled:", ignoreCase = true) || (s.contains("*") && !s.contains(";"))) {
            val cleaned = s.removePrefix("scaled:").removePrefix("SCALED:").trim()
            val parts = cleaned.split(if (cleaned.contains(":")) ":" else "*")
            if (parts.size == 2) {
                val base = parts[0].trim().toDoubleOrNull() ?: 0.0
                val mult = parts[1].trim().toDoubleOrNull() ?: 1.0
                val scaledInt = (base * mult).toLong().toString()
                return if (isNewScan) {
                    MemoryEngine.searchFast(pid, sessionId, scaledInt, vTypeLower, filterTypesStr, customStr, operator).getOrThrow()
                } else {
                    MemoryEngine.filterAddressesFast(pid, sessionId, scaledInt, operator).getOrThrow()
                }
            }
        }

        // 5. Group / Struct scanning (e.g. 100;200:512 or f64:1.5;i64:6:16)
        if (s.contains(";")) {
            if (isNewScan) {
                return MemoryEngine.searchGroupFast(pid, sessionId, s, vTypeLower, filterTypesStr, customStr).getOrThrow()
            } else {
                val firstVal = extractFirstGroupTargetValue(s)
                return MemoryEngine.filterAddressesFast(pid, sessionId, firstVal, operator).getOrThrow()
            }
        }

        // 6. Range scanning (e.g. 10..20 or 10~20)
        if (s.contains("..") || s.contains("~")) {
            val delimiter = if (s.contains("..")) ".." else "~"
            val values = s.split(delimiter)
            if (values.size >= 2) {
                val minStr = values[0].trim()
                val maxStr = values[1].trim()
                return if (isNewScan) {
                    MemoryEngine.searchRangeFast(pid, sessionId, minStr, maxStr, vTypeLower, filterTypesStr, customStr).getOrThrow()
                } else {
                    MemoryEngine.filterRangeFast(pid, sessionId, minStr, maxStr).getOrThrow()
                }
            }
        }

        // 7. Standard typed / exact / relative scan
        return if (isNewScan) {
            MemoryEngine.searchFast(pid, sessionId, s, vTypeLower, filterTypesStr, customStr, operator).getOrThrow()
        } else {
            MemoryEngine.filterAddressesFast(pid, sessionId, s, operator).getOrThrow()
        }
    }

    private fun extractFirstGroupTargetValue(groupSpec: String): String {
        val firstItem = groupSpec.split(";").firstOrNull()?.trim().orEmpty()
        if (firstItem.contains(":")) {
            val itemParts = firstItem.split(":", limit = 2)
            if (itemParts.size == 2) {
                return itemParts[1].trim()
            }
        }
        return firstItem
    }

    suspend fun updateMatchValues(sessionId: String, limit: Int = 100): List<MatchInfo> {
        val pid = AttachedProcessRepository.getAttachedPid() ?: return emptyList()

        return try {
            val results = MemoryEngine.refreshResultsPage(pid, sessionId, offset = 0, limit = limit)
            results.second
        } catch (ce: CancellationException) {
            throw ce
        } catch (e: Exception) {
            Log.e(TAG, "Failed to batch update matches: ${e.message}")
            emptyList()
        }
    }

    companion object {
        const val TAG = "MemoryScanManager"
    }
}
