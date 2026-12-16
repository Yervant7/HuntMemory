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

package com.yervant.huntmem.ui

import android.content.pm.ApplicationInfo
import android.content.pm.PackageManager
import android.graphics.drawable.Drawable
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Apps
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Clear
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import coil.compose.AsyncImage
import com.yervant.huntmem.R
import com.yervant.huntmem.backend.NativeBridge
import com.yervant.huntmem.ui.theme.SuccessEmerald
import com.yervant.huntmem.ui.theme.TertiaryAmber
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.util.concurrent.ConcurrentHashMap

@Immutable
internal data class InstalledAppUidItem(
    val uid: Int,
    val packageName: String,
    val label: String,
    val isSystemApp: Boolean
)

/**
 * Queries installed applications via [PackageManager] on [Dispatchers.IO].
 * Entries are ordered alphabetically by application label, with [initialSelectedUids]
 * pinned first so currently allowed UIDs are immediately visible.
 */
internal suspend fun loadInstalledAppsForFsnotify(
    packageManager: PackageManager,
    initialSelectedUids: Set<Int>
): List<InstalledAppUidItem> = withContext(Dispatchers.IO) {
    val apps = try {
        packageManager.getInstalledApplications(0)
    } catch (_: Throwable) {
        emptyList()
    }

    apps.asSequence()
        .filter { it.uid >= 0 }
        .map { appInfo ->
            val label = try {
                packageManager.getApplicationLabel(appInfo).toString().ifBlank { appInfo.packageName }
            } catch (_: Throwable) {
                appInfo.packageName
            }
            val isSystem = (appInfo.flags and ApplicationInfo.FLAG_SYSTEM) != 0 &&
                (appInfo.flags and ApplicationInfo.FLAG_UPDATED_SYSTEM_APP) == 0
            InstalledAppUidItem(
                uid = appInfo.uid,
                packageName = appInfo.packageName,
                label = label,
                isSystemApp = isSystem
            )
        }
        .sortedWith(
            compareByDescending<InstalledAppUidItem> { it.uid in initialSelectedUids }
                .thenBy { it.label.lowercase() }
                .thenBy { it.packageName }
        )
        .toList()
}

/**
 * Resolves a human-readable application label for each numeric caller UID in [uids].
 */
internal suspend fun resolveUidLabels(
    packageManager: PackageManager,
    uids: List<Int>
): Map<Int, String> = withContext(Dispatchers.IO) {
    if (uids.isEmpty()) return@withContext emptyMap()
    val result = HashMap<Int, String>(uids.size)
    for (uid in uids) {
        if (uid == 0) continue
        val packages = try {
            packageManager.getPackagesForUid(uid)
        } catch (_: Throwable) {
            null
        }
        val firstPkg = packages?.firstOrNull() ?: continue
        val label = try {
            val appInfo = packageManager.getApplicationInfo(firstPkg, 0)
            packageManager.getApplicationLabel(appInfo).toString().ifBlank { firstPkg }
        } catch (_: Throwable) {
            firstPkg
        }
        result[uid] = label
    }
    result
}

@Composable
internal fun FsnotifyAppPickerDialog(
    initialSelectedUids: List<Int>,
    maxUids: Int = NativeBridge.FSNOTIFY_MAX_UIDS,
    onApply: (List<Int>) -> Unit,
    onDismiss: () -> Unit
) {
    val context = LocalContext.current
    val packageManager = remember(context) { context.packageManager }
    val initialUidSet = remember(initialSelectedUids) { initialSelectedUids.toSet() }
    val iconCache = remember { ConcurrentHashMap<String, Drawable>() }

    var allApps by remember { mutableStateOf<List<InstalledAppUidItem>>(emptyList()) }
    var isLoadingApps by remember { mutableStateOf(true) }
    var searchQuery by remember { mutableStateOf("") }
    var showSystemApps by remember { mutableStateOf(false) }
    var draftUids by remember(initialSelectedUids) { mutableStateOf(initialSelectedUids.toSet()) }

    LaunchedEffect(packageManager) {
        isLoadingApps = true
        allApps = loadInstalledAppsForFsnotify(packageManager, initialUidSet)
        isLoadingApps = false
    }

    val filteredApps = remember(allApps, searchQuery, showSystemApps) {
        val query = searchQuery.trim()
        allApps.filter { app ->
            val typeOk = showSystemApps || !app.isSystemApp
            if (!typeOk) return@filter false
            if (query.isEmpty()) return@filter true
            app.label.contains(query, ignoreCase = true) ||
                app.packageName.contains(query, ignoreCase = true) ||
                app.uid.toString().contains(query)
        }
    }

    val atLimit = draftUids.size >= maxUids
    val toggleUid: (Int) -> Unit = { uid ->
        draftUids = if (uid in draftUids) {
            draftUids - uid
        } else if (draftUids.size < maxUids) {
            draftUids + uid
        } else {
            draftUids
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.CenterVertically
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                    modifier = Modifier.weight(1f)
                ) {
                    Surface(
                        shape = RoundedCornerShape(8.dp),
                        color = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.5f),
                        modifier = Modifier.size(32.dp)
                    ) {
                        Box(contentAlignment = Alignment.Center) {
                            Icon(
                                imageVector = Icons.Default.Apps,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.primary,
                                modifier = Modifier.size(18.dp)
                            )
                        }
                    }
                    Column {
                        Text(
                            text = stringResource(id = R.string.hmkpm_fsnotify_picker_title),
                            style = MaterialTheme.typography.titleSmall,
                            fontWeight = FontWeight.Bold
                        )
                        Text(
                            text = stringResource(id = R.string.hmkpm_fsnotify_picker_subtitle),
                            style = MaterialTheme.typography.labelSmall,
                            fontSize = 10.sp,
                            color = MaterialTheme.colorScheme.onSurfaceVariant
                        )
                    }
                }

                val counterColor = if (atLimit) TertiaryAmber else SuccessEmerald
                Surface(
                    shape = RoundedCornerShape(6.dp),
                    color = counterColor.copy(alpha = 0.16f),
                    border = BorderStroke(0.5.dp, counterColor.copy(alpha = 0.5f))
                ) {
                    Text(
                        text = "${draftUids.size}/$maxUids",
                        style = MaterialTheme.typography.labelSmall.copy(
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.Bold
                        ),
                        fontSize = 10.sp,
                        color = counterColor,
                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 3.dp)
                    )
                }
            }
        },
        text = {
            Column(
                modifier = Modifier.fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                OutlinedTextField(
                    value = searchQuery,
                    onValueChange = { searchQuery = it },
                    modifier = Modifier.fillMaxWidth(),
                    singleLine = true,
                    placeholder = {
                        Text(
                            text = stringResource(id = R.string.hmkpm_fsnotify_picker_search_placeholder),
                            style = MaterialTheme.typography.bodySmall,
                            fontSize = 11.5.sp
                        )
                    },
                    leadingIcon = {
                        Icon(
                            imageVector = Icons.Default.Search,
                            contentDescription = null,
                            modifier = Modifier.size(16.dp)
                        )
                    },
                    trailingIcon = if (searchQuery.isNotEmpty()) {
                        {
                            IconButton(
                                onClick = { searchQuery = "" },
                                modifier = Modifier.size(28.dp)
                            ) {
                                Icon(
                                    imageVector = Icons.Default.Clear,
                                    contentDescription = stringResource(id = R.string.credits_clear_search_cd),
                                    modifier = Modifier.size(15.dp)
                                )
                            }
                        }
                    } else null,
                    textStyle = MaterialTheme.typography.bodySmall.copy(fontSize = 12.sp),
                    shape = RoundedCornerShape(8.dp),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = MaterialTheme.colorScheme.primary,
                        unfocusedBorderColor = MaterialTheme.colorScheme.outlineVariant
                    )
                )

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(6.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    val rootSelected = 0 in draftUids
                    PickerToggleChip(
                        label = stringResource(id = R.string.hmkpm_dialog_fsnotify_uid_root),
                        selected = rootSelected,
                        enabled = rootSelected || !atLimit,
                        onClick = { toggleUid(0) },
                        modifier = Modifier.weight(1f)
                    )
                    PickerToggleChip(
                        label = stringResource(id = R.string.hmkpm_fsnotify_picker_show_system),
                        selected = showSystemApps,
                        enabled = true,
                        onClick = { showSystemApps = !showSystemApps },
                        modifier = Modifier.weight(1f)
                    )
                }

                if (atLimit) {
                    Text(
                        text = stringResource(id = R.string.hmkpm_fsnotify_picker_limit_reached, maxUids),
                        style = MaterialTheme.typography.labelSmall,
                        fontSize = 10.sp,
                        color = TertiaryAmber
                    )
                }

                Surface(
                    shape = RoundedCornerShape(8.dp),
                    color = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.22f),
                    border = BorderStroke(0.5.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f)),
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(min = 180.dp, max = 320.dp)
                ) {
                    when {
                        isLoadingApps -> {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(180.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                CircularProgressIndicator(
                                    modifier = Modifier.size(24.dp),
                                    strokeWidth = 2.dp
                                )
                            }
                        }
                        filteredApps.isEmpty() -> {
                            Box(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .height(180.dp)
                                    .padding(16.dp),
                                contentAlignment = Alignment.Center
                            ) {
                                Text(
                                    text = stringResource(id = R.string.hmkpm_fsnotify_picker_empty),
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant
                                )
                            }
                        }
                        else -> {
                            LazyColumn(
                                modifier = Modifier
                                    .fillMaxWidth()
                                    .padding(vertical = 4.dp),
                                verticalArrangement = Arrangement.spacedBy(2.dp)
                            ) {
                                items(
                                    items = filteredApps,
                                    key = { it.packageName }
                                ) { app ->
                                    val isSelected = app.uid in draftUids
                                    val canToggle = isSelected || !atLimit
                                    FsnotifyAppPickerRow(
                                        app = app,
                                        packageManager = packageManager,
                                        iconCache = iconCache,
                                        isSelected = isSelected,
                                        enabled = canToggle,
                                        onToggle = { toggleUid(app.uid) }
                                    )
                                }
                            }
                        }
                    }
                }
            }
        },
        confirmButton = {
            Button(
                onClick = { onApply(draftUids.sorted()) },
                shape = RoundedCornerShape(6.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.primary,
                    contentColor = MaterialTheme.colorScheme.onPrimary
                )
            ) {
                Text(
                    text = stringResource(id = R.string.hmkpm_fsnotify_picker_apply, draftUids.size),
                    fontWeight = FontWeight.Bold
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(text = stringResource(id = R.string.overlay_ui_dialog_cancel_button))
            }
        }
    )
}

@Composable
private fun PickerToggleChip(
    label: String,
    selected: Boolean,
    enabled: Boolean,
    onClick: () -> Unit,
    modifier: Modifier = Modifier
) {
    Surface(
        shape = RoundedCornerShape(6.dp),
        color = if (selected) {
            MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.65f)
        } else {
            MaterialTheme.colorScheme.surface.copy(alpha = 0.5f)
        },
        border = BorderStroke(
            if (selected) 1.dp else 0.5.dp,
            if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f)
        ),
        modifier = modifier
            .height(28.dp)
            .clip(RoundedCornerShape(6.dp))
            .alpha(if (enabled) 1f else 0.45f)
            .clickable(enabled = enabled, onClick = onClick)
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 6.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center
        ) {
            if (selected) {
                Icon(
                    imageVector = Icons.Default.Check,
                    contentDescription = null,
                    tint = MaterialTheme.colorScheme.primary,
                    modifier = Modifier.size(12.dp)
                )
            }
            Text(
                text = label,
                style = MaterialTheme.typography.labelSmall,
                fontWeight = if (selected) FontWeight.Bold else FontWeight.Medium,
                fontSize = 10.sp,
                color = if (selected) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.onSurface,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = if (selected) Modifier.padding(start = 3.dp) else Modifier
            )
        }
    }
}

@Composable
private fun FsnotifyAppPickerRow(
    app: InstalledAppUidItem,
    packageManager: PackageManager,
    iconCache: ConcurrentHashMap<String, Drawable>,
    isSelected: Boolean,
    enabled: Boolean,
    onToggle: () -> Unit
) {
    val iconDrawable by produceState<Drawable?>(
        initialValue = iconCache[app.packageName],
        key1 = app.packageName
    ) {
        if (value == null) {
            val loaded = withContext(Dispatchers.IO) {
                try {
                    packageManager.getApplicationIcon(app.packageName)
                } catch (_: Throwable) {
                    null
                }
            }
            if (loaded != null) {
                iconCache[app.packageName] = loaded
                value = loaded
            }
        }
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .alpha(if (enabled) 1f else 0.45f)
            .clickable(enabled = enabled, onClick = onToggle)
            .padding(horizontal = 8.dp, vertical = 5.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(8.dp)
    ) {
        AsyncImage(
            model = iconDrawable,
            contentDescription = null,
            placeholder = painterResource(id = R.drawable.ic_app),
            error = painterResource(id = R.drawable.ic_app),
            modifier = Modifier.size(28.dp)
        )

        Column(
            modifier = Modifier.weight(1f),
            verticalArrangement = Arrangement.spacedBy(1.dp)
        ) {
            Row(
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(4.dp)
            ) {
                Text(
                    text = app.label,
                    style = MaterialTheme.typography.bodySmall,
                    fontWeight = if (isSelected) FontWeight.Bold else FontWeight.Medium,
                    fontSize = 11.5.sp,
                    color = MaterialTheme.colorScheme.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f, fill = false)
                )
                Surface(
                    shape = RoundedCornerShape(4.dp),
                    color = if (isSelected) {
                        SuccessEmerald.copy(alpha = 0.16f)
                    } else {
                        MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.6f)
                    }
                ) {
                    Text(
                        text = "UID ${app.uid}",
                        style = MaterialTheme.typography.labelSmall.copy(
                            fontFamily = FontFamily.Monospace,
                            fontWeight = FontWeight.SemiBold
                        ),
                        fontSize = 9.sp,
                        color = if (isSelected) SuccessEmerald else MaterialTheme.colorScheme.onSurfaceVariant,
                        modifier = Modifier.padding(horizontal = 4.dp, vertical = 1.dp)
                    )
                }
            }
            Text(
                text = app.packageName,
                style = MaterialTheme.typography.labelSmall,
                fontSize = 9.5.sp,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }

        Checkbox(
            checked = isSelected,
            onCheckedChange = if (enabled) { { onToggle() } } else null,
            enabled = enabled,
            modifier = Modifier.size(22.dp),
            colors = CheckboxDefaults.colors(
                checkedColor = SuccessEmerald,
                checkmarkColor = MaterialTheme.colorScheme.onPrimary
            )
        )
    }
}
