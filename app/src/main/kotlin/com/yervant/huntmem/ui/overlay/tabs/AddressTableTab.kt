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
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AcUnit
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.PlayDisabled
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.yervant.huntmem.R
import com.yervant.huntmem.backend.AttachedProcessRepository
import com.yervant.huntmem.backend.HMemServiceConnection
import com.yervant.huntmem.backend.MemoryEditor
import com.yervant.huntmem.backend.MemoryEngine
import com.yervant.huntmem.backend.NativeBridge
import com.yervant.huntmem.ui.DialogCallback
import com.yervant.huntmem.ui.keyboard.KeyboardType
import com.yervant.huntmem.ui.theme.FrozenIceCyan
import com.yervant.huntmem.ui.theme.MonospaceAddressStyle
import com.yervant.huntmem.ui.theme.MonospaceValueStyle
import com.yervant.huntmem.ui.theme.TertiaryAmber
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.Locale
import java.util.UUID
import kotlin.time.Duration.Companion.milliseconds

typealias AddressInfo = com.yervant.huntmem.backend.AddressInfo

/**
 * Reactive state holder for the saved Address Table scoped to the active overlay session.
 */
object AddressTableRepository {
    val items = mutableStateListOf<AddressInfo>()

    fun addAddress(matchInfo: MatchInfo) {
        val existingIndex = items.indexOfFirst {
            it.matchInfo.address == matchInfo.address &&
                it.matchInfo.valueType.equals(matchInfo.valueType, ignoreCase = true)
        }
        if (existingIndex != -1) {
            val existing = items[existingIndex]
            items[existingIndex] = existing.copy(
                matchInfo = matchInfo,
                numType = matchInfo.valueType
            )
        } else {
            items.add(
                AddressInfo(
                    id = UUID.randomUUID().toString(),
                    matchInfo = matchInfo,
                    numType = matchInfo.valueType,
                    isFrozen = false
                )
            )
        }
    }

    fun removeById(id: String) {
        val idx = items.indexOfFirst { it.id == id }
        if (idx != -1) {
            items.removeAt(idx)
        }
    }

    fun updateFrozen(id: String, isFrozen: Boolean) {
        val idx = items.indexOfFirst { it.id == id }
        if (idx != -1) {
            items[idx] = items[idx].copy(isFrozen = isFrozen)
        }
    }

    fun setAllFrozen(isFrozen: Boolean) {
        for (i in items.indices) {
            items[i] = items[i].copy(isFrozen = isFrozen)
        }
    }

    fun applyRefreshedItems(newList: List<AddressInfo>) {
        val updatedMap = newList.associateBy { it.id }
        items.removeAll { it.id !in updatedMap }
        for (i in items.indices) {
            val currentItem = items[i]
            val updatedItem = updatedMap[currentItem.id]
            if (updatedItem != null &&
                (currentItem.matchInfo.prevValue != updatedItem.matchInfo.prevValue ||
                    currentItem.isFrozen != updatedItem.isFrozen)
            ) {
                items[i] = updatedItem
            }
        }
    }

    fun clear() {
        if (items.isNotEmpty()) {
            items.clear()
        }
    }

    fun onOverlayDestroyed() {
        val hadItems = items.isNotEmpty()
        clear()
        if (hadItems) {
            HMemServiceConnection.dispatchTeardown("unfreezeAllGlobal") {
                MemoryEditor().unfreezeAllGlobal()
            }
        }
    }
}

private val savedAddressList get() = AddressTableRepository.items

fun addAddressToTable(matchInfo: MatchInfo) {
    AddressTableRepository.addAddress(matchInfo)
}

@Composable
fun AddressTableTab(
    context: Context,
    dialogCallback: DialogCallback,
    onNavigateToProcesses: () -> Unit = {}
) {
    val coroutineScope = rememberCoroutineScope()
    val attachedPid by AttachedProcessRepository.attachedProcessPid.collectAsState()
    val hmkpmInfo by NativeBridge.hmkpmVersion.collectAsState()
    val isLockless = hmkpmInfo?.isLockless == true
    val hasItems by remember {
        derivedStateOf { savedAddressList.isNotEmpty() }
    }

    LaunchedEffect(hasItems, attachedPid) {
        if (!hasItems) return@LaunchedEffect
        while (isActive) {
            val pid = AttachedProcessRepository.getAttachedPid()
            if (pid != null) {
                refreshValue(context, dialogCallback, userInitiated = false)
            }
            delay(1500L.milliseconds)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(horizontal = 6.dp, vertical = 4.dp),
        verticalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        if (attachedPid == null) {
            NoProcessAttachedBanner(onSelectProcessClick = onNavigateToProcesses)
        }

        // Lockless Mode Alert Banner
        if (isLockless) {
            Card(
                modifier = Modifier
                    .fillMaxWidth()
                    .clickable {
                        val title = context.getString(R.string.lockless_mode_write_disabled_title)
                        val desc = context.getString(R.string.lockless_mode_write_disabled_desc)
                        dialogCallback.showInfoDialog(
                            title = title,
                            message = desc,
                            onConfirm = {},
                            onDismiss = {}
                        )
                    },
                shape = RoundedCornerShape(6.dp),
                colors = CardDefaults.cardColors(
                    containerColor = TertiaryAmber.copy(alpha = 0.15f)
                ),
                border = BorderStroke(1.dp, TertiaryAmber.copy(alpha = 0.5f))
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 8.dp, vertical = 5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(6.dp)
                ) {
                    Icon(
                        imageVector = Icons.Filled.Shield,
                        contentDescription = null,
                        tint = TertiaryAmber,
                        modifier = Modifier.size(16.dp)
                    )
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = stringResource(R.string.lockless_banner_title),
                            style = MaterialTheme.typography.labelSmall.copy(
                                fontWeight = FontWeight.Bold,
                                fontSize = 10.sp
                            ),
                            color = TertiaryAmber,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                        Text(
                            text = stringResource(R.string.lockless_banner_desc),
                            style = MaterialTheme.typography.bodySmall.copy(
                                fontSize = 9.sp,
                                lineHeight = 11.sp
                            ),
                            color = TertiaryAmber.copy(alpha = 0.9f),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis
                        )
                    }
                }
            }
        }

        // Single-Line Control Toolbar
        SingleLineControlToolbar(
            hasItems = hasItems,
            dialogCallback = dialogCallback,
            coroutineScope = coroutineScope,
            context = context,
            isLockless = isLockless
        )

        if (hasItems) {
            Text(
                text = stringResource(R.string.address_table_edit_hint),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                fontSize = 9.5.sp,
                modifier = Modifier.padding(horizontal = 4.dp)
            )
        }

        // Main Address Table Card
        Card(
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
            elevation = CardDefaults.cardElevation(2.dp),
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f)),
            border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
        ) {
            Column(modifier = Modifier.fillMaxSize()) {
                AddressTableHeader()
                HorizontalDivider(thickness = 0.5.dp, color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))

                if (!hasItems) {
                    Box(
                        modifier = Modifier.fillMaxSize(),
                        contentAlignment = Alignment.Center
                    ) {
                        Column(
                            horizontalAlignment = Alignment.CenterHorizontally,
                            verticalArrangement = Arrangement.spacedBy(6.dp)
                        ) {
                            Icon(
                                imageVector = Icons.Default.Info,
                                contentDescription = null,
                                tint = MaterialTheme.colorScheme.outline,
                                modifier = Modifier.size(28.dp)
                            )
                            Text(
                                text = stringResource(R.string.address_table_empty_placeholder),
                                style = MaterialTheme.typography.bodySmall,
                                color = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.5f),
                                textAlign = TextAlign.Center,
                                lineHeight = 16.sp
                            )
                        }
                    }
                } else {
                    LazyColumn(
                        modifier = Modifier
                            .weight(1f)
                            .fillMaxWidth()
                            .padding(horizontal = 4.dp, vertical = 2.dp),
                        verticalArrangement = Arrangement.spacedBy(3.dp)
                    ) {
                        itemsIndexed(
                            items = savedAddressList,
                            key = { _, item -> item.id }
                        ) { _, item ->
                            AddressTableRow(
                                item = item,
                                isLockless = isLockless,
                                context = context,
                                dialogCallback = dialogCallback,
                                onDeleteClick = {
                                    val da = context.getString(R.string.address_table_delete_address_dialog_title)
                                    val dtafl = context.getString(R.string.address_table_delete_address_dialog_message)
                                    dialogCallback.showInfoDialog(
                                        title = da,
                                        message = dtafl,
                                        onConfirm = {
                                            AddressTableRepository.removeById(item.id)
                                        },
                                        onDismiss = {}
                                    )
                                },
                                onValueClick = {
                                    if (isLockless) {
                                        dialogCallback.showInfoDialog(
                                            title = context.getString(R.string.lockless_mode_write_disabled_title),
                                            message = context.getString(R.string.lockless_mode_write_disabled_desc),
                                            onConfirm = {},
                                            onDismiss = {}
                                        )
                                    } else {
                                        val pid = AttachedProcessRepository.getAttachedPid()
                                        if (pid == null) {
                                            dialogCallback.showInfoDialog(
                                                title = context.getString(R.string.address_table_error_dialog_title),
                                                message = context.getString(R.string.address_table_no_process_attached_error),
                                                onConfirm = {},
                                                onDismiss = {}
                                            )
                                            return@AddressTableRow
                                        }
                                        val ev = context.getString(R.string.address_table_edit_value_dialog_title)
                                        val kbType = when (item.matchInfo.valueType.lowercase()) {
                                            "float", "double" -> KeyboardType.NUMERIC
                                            else -> KeyboardType.NUMERIC
                                        }
                                        dialogCallback.showInputDialog(
                                            title = ev,
                                            defaultValue = item.matchInfo.prevValue.toString(),
                                            keyboardType = kbType,
                                            onConfirm = { newValue ->
                                                coroutineScope.launch {
                                                    MemoryEngine.writeMem(
                                                        pid,
                                                        item.matchInfo.address,
                                                        item.matchInfo.valueType,
                                                        newValue
                                                    )
                                                    refreshValue(context, dialogCallback, userInitiated = false)
                                                }
                                            },
                                            onDismiss = {}
                                        )
                                    }
                                },
                                coroutineScope = coroutineScope
                            )
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun SingleLineControlToolbar(
    hasItems: Boolean,
    dialogCallback: DialogCallback,
    coroutineScope: CoroutineScope,
    context: Context,
    isLockless: Boolean
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        ToolbarActionButton(
            icon = Icons.Filled.Delete,
            text = stringResource(R.string.address_table_delete_all_button),
            containerColor = MaterialTheme.colorScheme.errorContainer.copy(alpha = 0.4f),
            contentColor = MaterialTheme.colorScheme.error,
            enabled = hasItems,
            onClick = {
                val daa = context.getString(R.string.address_table_delete_all_addresses_dialog_title)
                val awsa = context.getString(R.string.address_table_delete_all_warning_message)
                dialogCallback.showInfoDialog(
                    title = daa,
                    message = awsa,
                    onConfirm = { AddressTableRepository.clear() },
                    onDismiss = {}
                )
            },
            modifier = Modifier.weight(1f)
        )

        ToolbarActionButton(
            icon = Icons.Filled.Edit,
            text = stringResource(R.string.address_table_edit_all_button),
            containerColor = MaterialTheme.colorScheme.secondaryContainer.copy(alpha = 0.4f),
            contentColor = MaterialTheme.colorScheme.secondary,
            enabled = hasItems,
            onClick = {
                if (isLockless) {
                    val title = context.getString(R.string.lockless_mode_write_disabled_title)
                    val desc = context.getString(R.string.lockless_mode_write_disabled_desc)
                    dialogCallback.showInfoDialog(
                        title = title,
                        message = desc,
                        onConfirm = {},
                        onDismiss = {}
                    )
                    return@ToolbarActionButton
                }
                val pid = AttachedProcessRepository.getAttachedPid()
                if (pid == null) {
                    dialogCallback.showInfoDialog(
                        title = context.getString(R.string.address_table_error_dialog_title),
                        message = context.getString(R.string.address_table_no_process_attached_error),
                        onConfirm = {},
                        onDismiss = {}
                    )
                    return@ToolbarActionButton
                }
                val eav = context.getString(R.string.address_table_edit_all_values_dialog_title)
                dialogCallback.showInputDialog(
                    title = eav,
                    defaultValue = "999999",
                    keyboardType = KeyboardType.NUMERIC,
                    onConfirm = { input ->
                        coroutineScope.launch {
                            val snapshot = savedAddressList.toList()
                            withContext(Dispatchers.IO) {
                                MemoryEditor().writeAll(snapshot, input)
                            }
                        }
                    },
                    onDismiss = {}
                )
            },
            modifier = Modifier.weight(1f)
        )

        ToolbarActionButton(
            icon = Icons.Filled.AcUnit,
            text = stringResource(R.string.address_table_freeze_all_button),
            containerColor = MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.4f),
            contentColor = MaterialTheme.colorScheme.primary,
            enabled = hasItems,
            onClick = {
                if (isLockless) {
                    val title = context.getString(R.string.lockless_mode_write_disabled_title)
                    val desc = context.getString(R.string.lockless_mode_write_disabled_desc)
                    dialogCallback.showInfoDialog(
                        title = title,
                        message = desc,
                        onConfirm = {},
                        onDismiss = {}
                    )
                    return@ToolbarActionButton
                }
                val pid = AttachedProcessRepository.getAttachedPid()
                if (pid == null) {
                    dialogCallback.showInfoDialog(
                        title = context.getString(R.string.address_table_error_dialog_title),
                        message = context.getString(R.string.address_table_no_process_attached_error),
                        onConfirm = {},
                        onDismiss = {}
                    )
                    return@ToolbarActionButton
                }
                val fav = context.getString(R.string.address_table_freeze_all_values_dialog_title)
                dialogCallback.showInputDialog(
                    title = fav,
                    defaultValue = "999999",
                    keyboardType = KeyboardType.NUMERIC,
                    onConfirm = { input ->
                        coroutineScope.launch {
                            val snapshot = savedAddressList.toList()
                            withContext(Dispatchers.IO) {
                                MemoryEditor().freezeAll(snapshot, input)
                            }
                            AddressTableRepository.setAllFrozen(true)
                        }
                    },
                    onDismiss = {}
                )
            },
            modifier = Modifier.weight(1f)
        )

        ToolbarActionButton(
            icon = Icons.Filled.PlayDisabled,
            text = stringResource(R.string.address_table_unfreeze_all_button),
            containerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.6f),
            contentColor = MaterialTheme.colorScheme.onSurfaceVariant,
            enabled = hasItems,
            onClick = {
                val pid = AttachedProcessRepository.getAttachedPid()
                if (pid == null) {
                    dialogCallback.showInfoDialog(
                        title = context.getString(R.string.address_table_error_dialog_title),
                        message = context.getString(R.string.address_table_no_process_attached_error),
                        onConfirm = {},
                        onDismiss = {}
                    )
                    return@ToolbarActionButton
                }
                coroutineScope.launch {
                    val snapshot = savedAddressList.toList()
                    withContext(Dispatchers.IO) {
                        MemoryEditor().unfreezeAll(snapshot)
                    }
                    AddressTableRepository.setAllFrozen(false)
                }
            },
            modifier = Modifier.weight(1f)
        )
    }
}

@Composable
private fun ToolbarActionButton(
    icon: ImageVector,
    text: String,
    containerColor: Color,
    contentColor: Color,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true
) {
    Button(
        onClick = onClick,
        enabled = enabled,
        colors = ButtonDefaults.buttonColors(
            containerColor = containerColor,
            contentColor = contentColor,
            disabledContainerColor = MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.25f),
            disabledContentColor = MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.35f)
        ),
        modifier = modifier.height(30.dp),
        shape = RoundedCornerShape(4.dp),
        contentPadding = PaddingValues(horizontal = 2.dp, vertical = 0.dp),
        border = BorderStroke(
            0.5.dp,
            if (enabled) contentColor.copy(alpha = 0.3f) else MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.2f)
        )
    ) {
        Row(
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(2.dp),
            modifier = Modifier.padding(horizontal = 2.dp)
        ) {
            Icon(
                imageVector = icon,
                contentDescription = text,
                modifier = Modifier.size(12.dp)
            )
            Text(
                text = text,
                fontSize = 9.sp,
                fontWeight = FontWeight.Bold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis
            )
        }
    }
}

@Composable
private fun AddressTableHeader() {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.4f))
            .padding(vertical = 6.dp, horizontal = 8.dp),
        verticalAlignment = Alignment.CenterVertically
    ) {
        TableCell(
            text = stringResource(R.string.address_table_header_address),
            weight = 0.32f,
            textStyle = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.primary
            )
        )
        TableCell(
            text = stringResource(R.string.address_table_header_type),
            weight = 0.15f,
            textStyle = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        )
        TableCell(
            text = stringResource(R.string.address_table_header_value),
            weight = 0.25f,
            textStyle = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurface
            )
        )
        TableCell(
            text = stringResource(R.string.address_table_header_freeze),
            weight = 0.16f,
            alignment = Alignment.Center,
            textStyle = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        )
        TableCell(
            text = stringResource(R.string.address_table_header_actions),
            weight = 0.12f,
            alignment = Alignment.Center,
            textStyle = MaterialTheme.typography.labelSmall.copy(
                fontWeight = FontWeight.Bold,
                color = MaterialTheme.colorScheme.onSurfaceVariant
            )
        )
    }
}

@Composable
private fun AddressTableRow(
    item: AddressInfo,
    isLockless: Boolean,
    context: Context,
    dialogCallback: DialogCallback,
    onDeleteClick: () -> Unit,
    onValueClick: () -> Unit,
    coroutineScope: CoroutineScope
) {
    val isFrozen = item.isFrozen
    val freezeBorder = if (isFrozen) BorderStroke(1.dp, FrozenIceCyan.copy(alpha = 0.8f)) else BorderStroke(0.5.dp, MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.4f))
    val containerColor = if (isFrozen) {
        MaterialTheme.colorScheme.primaryContainer.copy(alpha = 0.3f)
    } else {
        MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.35f)
    }

    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable { onValueClick() },
        elevation = CardDefaults.cardElevation(if (isFrozen) 2.dp else 1.dp),
        colors = CardDefaults.cardColors(containerColor = containerColor),
        border = freezeBorder,
        shape = RoundedCornerShape(4.dp)
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(vertical = 4.dp, horizontal = 8.dp),
            verticalAlignment = Alignment.CenterVertically
        ) {
            // Address
            TableCell(
                text = "0x${item.matchInfo.address.toString(16).uppercase(Locale.ROOT)}",
                weight = 0.32f,
                textStyle = MonospaceAddressStyle.copy(
                    color = if (isFrozen) FrozenIceCyan else MaterialTheme.colorScheme.primary,
                    fontSize = 11.sp
                )
            )

            // Type
            TableCell(
                text = item.matchInfo.valueType.uppercase(),
                weight = 0.15f,
                textStyle = MaterialTheme.typography.labelSmall.copy(
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    fontWeight = FontWeight.Bold,
                    fontSize = 9.sp
                )
            )

            // Value
            Box(
                modifier = Modifier.weight(0.25f),
                contentAlignment = Alignment.CenterStart
            ) {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(2.dp)
                ) {
                    if (isFrozen) {
                        Icon(
                            imageVector = Icons.Filled.AcUnit,
                            contentDescription = stringResource(R.string.address_table_frozen_cd),
                            tint = FrozenIceCyan,
                            modifier = Modifier.size(10.dp)
                        )
                    }
                    Text(
                        text = item.matchInfo.prevValue.toString(),
                        style = MonospaceValueStyle.copy(
                            color = if (isFrozen) FrozenIceCyan else MaterialTheme.colorScheme.tertiary,
                            fontWeight = if (isFrozen) FontWeight.Bold else FontWeight.Medium,
                            fontSize = 11.sp
                        ),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis
                    )
                }
            }

            // Freeze switch
            Box(
                modifier = Modifier.weight(0.16f),
                contentAlignment = Alignment.Center
            ) {
                Switch(
                    checked = item.isFrozen,
                    onCheckedChange = { newValue ->
                        if (isLockless && newValue) {
                            val title = context.getString(R.string.lockless_mode_write_disabled_title)
                            val desc = context.getString(R.string.lockless_mode_write_disabled_desc)
                            dialogCallback.showInfoDialog(
                                title = title,
                                message = desc,
                                onConfirm = {},
                                onDismiss = {}
                            )
                            return@Switch
                        }
                        val pid = AttachedProcessRepository.getAttachedPid()
                        if (pid == null) {
                            dialogCallback.showInfoDialog(
                                title = context.getString(R.string.address_table_error_dialog_title),
                                message = context.getString(R.string.address_table_no_process_attached_error),
                                onConfirm = {},
                                onDismiss = {}
                            )
                            return@Switch
                        }
                        coroutineScope.launch {
                            val success = if (newValue) {
                                withContext(Dispatchers.IO) {
                                    MemoryEditor().freezeAddress(item)
                                }
                            } else {
                                withContext(Dispatchers.IO) {
                                    MemoryEditor().unfreezeAddress(item)
                                }
                                true
                            }
                            if (success) {
                                AddressTableRepository.updateFrozen(item.id, newValue)
                            }
                        }
                    },
                    modifier = Modifier.size(20.dp),
                    colors = SwitchDefaults.colors(
                        checkedThumbColor = Color.White,
                        checkedTrackColor = FrozenIceCyan,
                        uncheckedThumbColor = MaterialTheme.colorScheme.outline,
                        uncheckedTrackColor = MaterialTheme.colorScheme.surfaceVariant
                    )
                )
            }

            // Dedicated delete action button
            Box(
                modifier = Modifier.weight(0.12f),
                contentAlignment = Alignment.Center
            ) {
                IconButton(
                    onClick = onDeleteClick,
                    modifier = Modifier.size(26.dp)
                ) {
                    Icon(
                        imageVector = Icons.Filled.Delete,
                        contentDescription = stringResource(R.string.address_table_delete_item_cd),
                        tint = MaterialTheme.colorScheme.error,
                        modifier = Modifier.size(15.dp)
                    )
                }
            }
        }
    }
}

@Composable
private fun RowScope.TableCell(
    text: String,
    weight: Float,
    textStyle: TextStyle = MaterialTheme.typography.bodyMedium,
    alignment: Alignment = Alignment.CenterStart,
    onClick: (() -> Unit)? = null
) {
    Box(
        modifier = Modifier
            .weight(weight)
            .then(if (onClick != null) Modifier.clickable { onClick() } else Modifier),
        contentAlignment = alignment
    ) {
        Text(
            text = text,
            style = textStyle,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis
        )
    }
}

private fun parseBatchValue(valueStr: String, datatype: String): Any =
    when (datatype.lowercase()) {
        "byte" -> valueStr.toByteOrNull() ?: valueStr
        "short" -> valueStr.toShortOrNull() ?: valueStr
        "float16" -> valueStr.toFloatOrNull() ?: valueStr
        "int" -> valueStr.toIntOrNull() ?: valueStr
        "long" -> valueStr.toLongOrNull() ?: valueStr
        "float" -> valueStr.toFloatOrNull() ?: valueStr
        "double" -> valueStr.toDoubleOrNull() ?: valueStr
        else -> valueStr.toLongOrNull() ?: valueStr
    }

private suspend fun refreshValue(
    context: Context,
    dialogCallback: DialogCallback,
    userInitiated: Boolean = false
) {
    val pid = AttachedProcessRepository.getAttachedPid()

    val err = context.getString(R.string.address_table_error_dialog_title)
    if (pid == null) {
        if (userInitiated) {
            val npa = context.getString(R.string.address_table_no_process_attached_error)
            dialogCallback.showInfoDialog(
                title = err,
                message = npa,
                onConfirm = {},
                onDismiss = {}
            )
        }
        return
    }

    if (savedAddressList.isNotEmpty() && savedAddressList.first().matchInfo.pid != pid) {
        val info = context.getString(R.string.address_table_info_dialog_title)
        val processchanged = context.getString(R.string.address_table_process_changed_info)
        dialogCallback.showInfoDialog(
            title = info,
            message = processchanged,
            onConfirm = {},
            onDismiss = {}
        )
        AddressTableRepository.clear()
        return
    }

    val snapshot = savedAddressList.toList()
    if (snapshot.isEmpty()) {
        val alive = withContext(Dispatchers.IO) { NativeBridge.isProcessAlive(pid) }
        if (!alive && userInitiated) {
            val pnr = context.getString(R.string.address_table_process_not_running_error)
            dialogCallback.showInfoDialog(title = err, message = pnr, onConfirm = {}, onDismiss = {})
        }
        return
    }

    val batchResult = withContext(Dispatchers.IO) {
        val request = NativeBridge.encodeBatchReadRequest(
            snapshot.map { it.matchInfo.address to it.matchInfo.valueType }
        )
        val responseBytes = NativeBridge.batchReadWithFreezeBinary(pid, request)
        val decoded = NativeBridge.decodeBatchReadWithFreeze(responseBytes)
            ?: return@withContext null
        if (decoded.processDead) {
            return@withContext decoded
        }

        val editor = MemoryEditor()
        for (i in snapshot.indices) {
            val entry = decoded.entries.getOrNull(i) ?: continue
            if (entry.valueStr == null && entry.isFrozen) {
                editor.unfreezeAddress(snapshot[i])
            }
        }
        decoded
    } ?: return

    if (batchResult.processDead) {
        if (userInitiated) {
            val pnr = context.getString(R.string.address_table_process_not_running_error)
            dialogCallback.showInfoDialog(
                title = err,
                message = pnr,
                onConfirm = {},
                onDismiss = {}
            )
        }
        AddressTableRepository.clear()
        return
    }

    val newList = ArrayList<AddressInfo>(snapshot.size)
    for (i in snapshot.indices) {
        val addrInfo = snapshot[i]
        val entry = batchResult.entries.getOrNull(i) ?: continue
        val valStr = entry.valueStr ?: continue
        val parsedValue = parseBatchValue(valStr, addrInfo.matchInfo.valueType)
        newList.add(
            addrInfo.copy(
                matchInfo = addrInfo.matchInfo.copy(prevValue = parsedValue),
                isFrozen = entry.isFrozen
            )
        )
    }

    AddressTableRepository.applyRefreshedItems(newList)
}
