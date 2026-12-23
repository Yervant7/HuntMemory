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

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::kpm::{self, KpmError};
use crate::logger;
use crate::types::*;

/// Validates that both start and end pages of `[address, address + len)` are resident in RAM.
fn ensure_span_resident(pid: u32, address: u64, len: usize) -> Result<(), String> {
    if len == 0 {
        return Ok(());
    }
    if !crate::v2p::is_page_present(pid, address, crate::v2p::PAGE_FLAG_PRESENT)? {
        return Err(format!("Write aborted: Page not resident at 0x{address:x}"));
    }

    let page_size = crate::v2p::system_page_size();
    let end_addr = address.saturating_add(len as u64 - 1);
    if end_addr / page_size != address / page_size
        && !crate::v2p::is_page_present(pid, end_addr, crate::v2p::PAGE_FLAG_PRESENT)?
    {
        return Err(format!(
            "Write aborted: End page not resident at 0x{end_addr:x}"
        ));
    }
    Ok(())
}

/// Writes raw bytes into target process memory, validating that the page(s)
/// containing the address range are present in physical RAM via V2P before writing.
pub fn write_raw_bytes(pid: u32, address: u64, bytes: &[u8]) -> Result<(), String> {
    if bytes.is_empty() {
        return Ok(());
    }
    ensure_span_resident(pid, address, bytes.len())?;
    kpm::write_memory(pid, address, bytes)
        .map_err(|e| format!("KPM write failed for 0x{address:x}: {e}"))
}

/// Writes a typed value into a virtual memory address of the target process via KPM.
pub fn write_value(
    pid: u32,
    address: u64,
    value: &str,
    value_type: ValueType,
) -> Result<(), String> {
    let bytes = value_str_to_bytes(value, value_type)?;
    write_raw_bytes(pid, address, &bytes)
}

/// Helper to generate a pseudorandom 32-bit key
fn generate_random_key32() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0x12345678);
    nanos ^ 0xA5A55A5A
}

/// Helper to generate a pseudorandom 64-bit key
fn generate_random_key64() -> u64 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x123456789ABCDEF0);
    nanos ^ 0xA5A55A5A5A5AA5A5
}

/// Writes an XOR-encoded obscured value pair to memory.
pub fn write_obscured(
    pid: u32,
    address: u64,
    value_str: &str,
    obscured_type: ObscuredType,
) -> Result<(), String> {
    let pair_size = obscured_type.size();
    ensure_span_resident(pid, address, pair_size)?;

    let s = value_str.trim();
    match obscured_type {
        ObscuredType::ObscuredInt => {
            let target: i32 = parse_int_flexible::<i32>(s)
                .or_else(|_| parse_int_flexible::<u32>(s).map(|u| u as i32))
                .map_err(|e| format!("Invalid int '{s}': {e}"))?;

            // Attempt to preserve existing cryptoKey if readable, or generate a fresh key
            let mut buf = [0u8; 8];
            let key = if kpm::read_memory(pid, address, &mut buf).is_ok() {
                read_le_u32(&buf).unwrap_or_else(generate_random_key32)
            } else {
                generate_random_key32()
            };

            let hidden = (target as u32) ^ key;
            let mut out = [0u8; 8];
            out[..4].copy_from_slice(&key.to_le_bytes());
            out[4..8].copy_from_slice(&hidden.to_le_bytes());

            kpm::write_memory(pid, address, &out)
                .map_err(|e| format!("Write ObscuredInt failed at 0x{address:x}: {e}"))
        }
        ObscuredType::ObscuredFloat => {
            let target: f32 = s.parse().map_err(|e| format!("Invalid float '{s}': {e}"))?;
            let mut buf = [0u8; 8];
            let key = if kpm::read_memory(pid, address, &mut buf).is_ok() {
                read_le_u32(&buf).unwrap_or_else(generate_random_key32)
            } else {
                generate_random_key32()
            };

            let hidden = target.to_bits() ^ key;
            let mut out = [0u8; 8];
            out[..4].copy_from_slice(&key.to_le_bytes());
            out[4..8].copy_from_slice(&hidden.to_le_bytes());

            kpm::write_memory(pid, address, &out)
                .map_err(|e| format!("Write ObscuredFloat failed at 0x{address:x}: {e}"))
        }
        ObscuredType::ObscuredDouble => {
            let target: f64 = s
                .parse()
                .map_err(|e| format!("Invalid double '{s}': {e}"))?;
            let mut buf = [0u8; 16];
            let key = if kpm::read_memory(pid, address, &mut buf).is_ok() {
                read_le_u64(&buf).unwrap_or_else(generate_random_key64)
            } else {
                generate_random_key64()
            };

            let hidden = target.to_bits() ^ key;
            let mut out = [0u8; 16];
            out[..8].copy_from_slice(&key.to_le_bytes());
            out[8..16].copy_from_slice(&hidden.to_le_bytes());

            kpm::write_memory(pid, address, &out)
                .map_err(|e| format!("Write ObscuredDouble failed at 0x{address:x}: {e}"))
        }
        ObscuredType::ObscuredLong => {
            let target: i64 = parse_int_flexible::<i64>(s)
                .or_else(|_| parse_int_flexible::<u64>(s).map(|u| u as i64))
                .map_err(|e| format!("Invalid long '{s}': {e}"))?;

            let mut buf = [0u8; 16];
            let key = if kpm::read_memory(pid, address, &mut buf).is_ok() {
                read_le_u64(&buf).unwrap_or_else(generate_random_key64)
            } else {
                generate_random_key64()
            };

            let hidden = (target as u64) ^ key;
            let mut out = [0u8; 16];
            out[..8].copy_from_slice(&key.to_le_bytes());
            out[8..16].copy_from_slice(&hidden.to_le_bytes());

            kpm::write_memory(pid, address, &out)
                .map_err(|e| format!("Write ObscuredLong failed at 0x{address:x}: {e}"))
        }
    }
}

/// Encodes a `BigDouble` into either 12-byte `{ f64, i32 }` or 16-byte `{ f64, i64 }` layout.
///
/// Negative exponents or values outside `i32` always use the 16-byte sign-extended representation
/// to avoid truncating `i64` or leaving stale zeroed upper bytes in 16-byte structs.
pub(crate) fn encode_big_double_bytes(
    target: BigDouble,
    existing_16: Option<&[u8; 16]>,
) -> ([u8; 16], usize) {
    let mut out = [0u8; 16];
    out[..8].copy_from_slice(&target.mantissa.to_le_bytes());

    let fits_i32 = i32::try_from(target.exponent).ok();
    let use_exp32 = match (existing_16, fits_i32) {
        (Some(buf), Some(exp_i32)) if exp_i32 >= 0 => {
            let existing_exp32 = read_le_i32(&buf[8..12]).unwrap_or(0);
            let upper = read_le_u32(&buf[12..16]).unwrap_or(0);
            upper == 0 && existing_exp32 != 0
        }
        _ => false,
    };

    if use_exp32 && let Some(exp_i32) = fits_i32 {
        out[8..12].copy_from_slice(&exp_i32.to_le_bytes());
        (out, 12)
    } else {
        out[8..16].copy_from_slice(&target.exponent.to_le_bytes());
        (out, 16)
    }
}

/// Writes a BigDouble scientific structure (mantissa & exponent) to memory.
pub fn write_big_double(pid: u32, address: u64, value_str: &str) -> Result<(), String> {
    ensure_span_resident(pid, address, 16)?;

    let target = BigDouble::parse(value_str)?;

    let mut buf = [0u8; 16];
    let existing = kpm::read_memory(pid, address, &mut buf).ok().map(|()| &buf);
    let (out, len) = encode_big_double_bytes(target, existing);

    kpm::write_memory(pid, address, &out[..len])
        .map_err(|e| format!("Write BigDouble ({len}-byte layout) failed at 0x{address:x}: {e}"))
}

/// Writes multiple values in a batch. Returns the count of successful writes.
pub fn batch_write(pid: u32, writes: &[(u64, String, ValueType)]) -> Result<u32, String> {
    if writes.is_empty() {
        return Ok(0);
    }

    let mut parsed = Vec::with_capacity(writes.len());
    for (addr, val_str, vtype) in writes {
        if let Ok(bytes) = value_str_to_bytes(val_str, *vtype)
            && !bytes.is_empty()
        {
            parsed.push((*addr, bytes));
        }
    }

    if parsed.is_empty() {
        return Ok(0);
    }

    let spans: Vec<(u64, usize)> = parsed
        .iter()
        .map(|(addr, bytes)| (*addr, bytes.len()))
        .collect();
    let resident_pages =
        crate::v2p::query_resident_pages_batch(pid, &spans, crate::v2p::PAGE_FLAG_PRESENT)?;

    let batch_refs: Vec<(u64, &[u8])> = parsed
        .iter()
        .filter(|(addr, bytes)| crate::v2p::is_span_resident(&resident_pages, *addr, bytes.len()))
        .map(|(addr, bytes)| (*addr, bytes.as_slice()))
        .collect();

    if batch_refs.is_empty() {
        return Ok(0);
    }

    match kpm::write_batch_checked(pid, &batch_refs) {
        Ok(count) => Ok(count as u32),
        Err(KpmError::Lockless(msg)) | Err(KpmError::ProcessDead { message: msg, .. }) => Err(msg),
        Err(KpmError::Io(_)) => {
            // Fallback to individual writes for already V2P-verified entries
            let mut success_count = 0u32;
            for &(addr, bytes) in &batch_refs {
                match kpm::write_memory_checked(pid, addr, bytes) {
                    Ok(()) => success_count += 1,
                    Err(KpmError::Lockless(msg))
                    | Err(KpmError::ProcessDead { message: msg, .. }) => return Err(msg),
                    Err(KpmError::Io(_)) => {}
                }
            }
            Ok(success_count)
        }
    }
}

/// Writes multiple raw byte buffers from a packed binary buffer.
///
/// Format:
/// - `[0..4]`: u32 count (LE)
/// - for each item:
///   - `[0..8]`: u64 address (LE)
///   - `[8..10]`: u16 data_len (LE)
///   - `[10..10+data_len]`: raw bytes
///
/// Returns the number of successful writes.
pub fn batch_write_binary(pid: u32, payload: &[u8]) -> Result<u32, String> {
    let Some(count_u32) = read_le_u32(payload) else {
        return Ok(0);
    };
    let count = count_u32 as usize;
    let mut offset = 4;
    let mut writes: Vec<(u64, &[u8])> = Vec::with_capacity(count.min(4096));

    for _ in 0..count {
        if offset + 10 > payload.len() {
            break;
        }
        let Some(addr) = read_le_u64(&payload[offset..offset + 8]) else {
            break;
        };
        let Some(len_u16) = read_le_u16(&payload[offset + 8..offset + 10]) else {
            break;
        };
        let len = len_u16 as usize;
        offset += 10;
        if offset + len > payload.len() {
            break;
        }
        let data = &payload[offset..offset + len];
        offset += len;
        if !data.is_empty() {
            writes.push((addr, data));
        }
    }

    if writes.is_empty() {
        return Ok(0);
    }

    let spans: Vec<(u64, usize)> = writes
        .iter()
        .map(|&(addr, data)| (addr, data.len()))
        .collect();
    let resident_pages =
        crate::v2p::query_resident_pages_batch(pid, &spans, crate::v2p::PAGE_FLAG_PRESENT)?;

    let resident_writes: Vec<(u64, &[u8])> = writes
        .into_iter()
        .filter(|&(addr, data)| crate::v2p::is_span_resident(&resident_pages, addr, data.len()))
        .collect();

    if resident_writes.is_empty() {
        return Ok(0);
    }

    match kpm::write_batch_checked(pid, &resident_writes) {
        Ok(c) => Ok(c as u32),
        Err(KpmError::Lockless(msg)) | Err(KpmError::ProcessDead { message: msg, .. }) => Err(msg),
        Err(KpmError::Io(_)) => {
            let mut success_count = 0u32;
            for &(addr, bytes) in &resident_writes {
                match kpm::write_memory_checked(pid, addr, bytes) {
                    Ok(()) => success_count += 1,
                    Err(KpmError::Lockless(msg))
                    | Err(KpmError::ProcessDead { message: msg, .. }) => return Err(msg),
                    Err(KpmError::Io(_)) => {}
                }
            }
            Ok(success_count)
        }
    }
}

/// Number of consecutive freeze cycle failures (~5 seconds at 100 ms interval)
/// before a permanently unmapped/unwritable entry is automatically pruned.
const MAX_CONSECUTIVE_FREEZE_FAILURES: u32 = 50;

#[derive(Clone)]
struct FreezeItem {
    pid: u32,
    address: u64,
    bytes: Arc<[u8]>,
    consecutive_failures: u32,
}

struct FreezeState {
    items: HashMap<(u32, u64), FreezeItem>,
    running: bool,
    worker_alive: bool,
    interval_ms: u64,
}

pub struct FreezeEngine {
    state: Arc<(Mutex<FreezeState>, Condvar)>,
}

impl FreezeEngine {
    fn new() -> Self {
        let state = Arc::new((
            Mutex::new(FreezeState {
                items: HashMap::new(),
                running: true,
                worker_alive: true,
                interval_ms: 100,
            }),
            Condvar::new(),
        ));

        let state_clone = state.clone();
        if let Err(e) = thread::Builder::new()
            .name("hmem-freeze".into())
            .spawn(move || {
                Self::worker_loop(state_clone);
            })
        {
            logger::error(
                "FreezeEngine",
                &format!("Failed to spawn hmem-freeze worker thread: {e}"),
            );
            let mut s = state.0.lock().unwrap_or_else(|err| err.into_inner());
            s.worker_alive = false;
            s.running = false;
        }

        Self { state }
    }

    #[allow(clippy::too_many_arguments)]
    fn dispatch_freeze_cycle(
        items_to_write: &[FreezeItem],
        by_pid: &mut HashMap<u32, Vec<usize>>,
        writes_buf: &mut Vec<(u64, Arc<[u8]>)>,
        batch_buf: &mut kpm::AlignedHeapBuf,
        dead_pids: &mut Vec<u32>,
        succeeded: &mut Vec<(u32, u64)>,
        failed: &mut Vec<(u32, u64)>,
    ) -> bool {
        for indices in by_pid.values_mut() {
            indices.clear();
        }
        dead_pids.clear();
        succeeded.clear();
        failed.clear();

        for (idx, item) in items_to_write.iter().enumerate() {
            by_pid.entry(item.pid).or_default().push(idx);
        }

        let mut clear_all_lockless = false;

        'pid_loop: for (&pid, indices) in by_pid.iter() {
            if indices.is_empty() {
                continue;
            }
            if indices.len() == 1 {
                let item = &items_to_write[indices[0]];
                match kpm::write_memory_checked(pid, item.address, &item.bytes) {
                    Ok(()) => succeeded.push((pid, item.address)),
                    Err(KpmError::Lockless(_)) => {
                        clear_all_lockless = true;
                        break 'pid_loop;
                    }
                    Err(KpmError::ProcessDead { .. }) => dead_pids.push(pid),
                    Err(KpmError::Io(_)) => failed.push((pid, item.address)),
                }
                continue;
            }

            writes_buf.clear();
            for &idx in indices {
                let item = &items_to_write[idx];
                writes_buf.push((item.address, Arc::clone(&item.bytes)));
            }

            match kpm::write_batch_checked_with_buf(pid, writes_buf, batch_buf) {
                Ok(written) if written == writes_buf.len() => {
                    for (addr, _) in writes_buf.iter() {
                        succeeded.push((pid, *addr));
                    }
                }
                Ok(_) | Err(KpmError::Io(_)) => {
                    // Isolate failing addresses individually so valid ones stay active
                    // while permanently unmapped addresses accrue failures and get pruned.
                    for (addr, data) in writes_buf.iter() {
                        match kpm::write_memory_checked(pid, *addr, data.as_ref()) {
                            Ok(()) => succeeded.push((pid, *addr)),
                            Err(KpmError::Lockless(_)) => {
                                clear_all_lockless = true;
                                break 'pid_loop;
                            }
                            Err(KpmError::ProcessDead { .. }) => {
                                dead_pids.push(pid);
                                continue 'pid_loop;
                            }
                            Err(KpmError::Io(_)) => failed.push((pid, *addr)),
                        }
                    }
                }
                Err(KpmError::Lockless(_)) => {
                    clear_all_lockless = true;
                    break 'pid_loop;
                }
                Err(KpmError::ProcessDead { .. }) => dead_pids.push(pid),
            }
        }

        // Release stale empty PID buckets so exited processes do not linger in the map.
        by_pid.retain(|_, indices| !indices.is_empty());

        clear_all_lockless
    }

    fn worker_loop(state: Arc<(Mutex<FreezeState>, Condvar)>) {
        let (lock, cvar) = &*state;
        let mut items_to_write: Vec<FreezeItem> = Vec::new();
        let mut by_pid: HashMap<u32, Vec<usize>> = HashMap::new();
        let mut writes_buf: Vec<(u64, Arc<[u8]>)> = Vec::new();
        let mut batch_buf = kpm::AlignedHeapBuf::new(0);
        let mut dead_pids: Vec<u32> = Vec::new();
        let mut succeeded: Vec<(u32, u64)> = Vec::new();
        let mut failed: Vec<(u32, u64)> = Vec::new();

        loop {
            let interval = {
                let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
                while s.running && s.items.is_empty() {
                    s = cvar.wait(s).unwrap_or_else(|e| e.into_inner());
                }
                if !s.running {
                    break;
                }
                items_to_write.clear();
                items_to_write.extend(s.items.values().cloned());
                s.interval_ms
            };

            if items_to_write.is_empty() {
                continue;
            }

            let clear_all_lockless = Self::dispatch_freeze_cycle(
                &items_to_write,
                &mut by_pid,
                &mut writes_buf,
                &mut batch_buf,
                &mut dead_pids,
                &mut succeeded,
                &mut failed,
            );

            let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
            if !s.running {
                break;
            }

            if clear_all_lockless {
                let cleared = s.items.len();
                s.items.clear();
                logger::warn(
                    "FreezeEngine",
                    &format!(
                        "HMKPM Lockless Mode detected during freeze cycle; cleared {cleared} frozen item(s)"
                    ),
                );
                continue;
            }

            for &dead_pid in &dead_pids {
                let before = s.items.len();
                s.items.retain(|&(p, _), _| p != dead_pid);
                let removed = before.saturating_sub(s.items.len());
                if removed > 0 {
                    logger::info(
                        "FreezeEngine",
                        &format!(
                            "Target process pid={dead_pid} exited; pruned {removed} frozen item(s)"
                        ),
                    );
                }
            }

            for &key in &succeeded {
                if let Some(item) = s.items.get_mut(&key) {
                    item.consecutive_failures = 0;
                }
            }

            for &key in &failed {
                let should_prune = if let Some(item) = s.items.get_mut(&key) {
                    item.consecutive_failures = item.consecutive_failures.saturating_add(1);
                    item.consecutive_failures >= MAX_CONSECUTIVE_FREEZE_FAILURES
                } else {
                    false
                };
                if should_prune {
                    s.items.remove(&key);
                    logger::info(
                        "FreezeEngine",
                        &format!(
                            "Pruned permanently unwritable frozen entry pid={} addr=0x{:x} after {} failures",
                            key.0, key.1, MAX_CONSECUTIVE_FREEZE_FAILURES
                        ),
                    );
                }
            }

            if s.items.is_empty() {
                continue;
            }

            // If new items were added while unlocked, loop immediately without waiting
            if s.items.len() > items_to_write.len() {
                continue;
            }
            let (guard, _) = cvar
                .wait_timeout(s, Duration::from_millis(interval))
                .unwrap_or_else(|e| e.into_inner());
            if !guard.running {
                break;
            }
        }
    }

    pub fn freeze(
        &self,
        pid: u32,
        address: u64,
        value: &str,
        value_type: ValueType,
    ) -> Result<(), String> {
        let (lock, cvar) = &*self.state;
        {
            let s = lock.lock().unwrap_or_else(|e| e.into_inner());
            if !s.worker_alive {
                return Err("Freeze worker thread unavailable".to_string());
            }
        }
        let bytes = value_str_to_bytes(value, value_type)?;
        write_raw_bytes(pid, address, &bytes)?;

        let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
        s.items.insert(
            (pid, address),
            FreezeItem {
                pid,
                address,
                bytes: Arc::from(bytes),
                consecutive_failures: 0,
            },
        );
        cvar.notify_one();
        Ok(())
    }

    pub fn unfreeze(&self, pid: u32, address: u64) -> bool {
        let (lock, _) = &*self.state;
        let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
        s.items.remove(&(pid, address)).is_some()
    }

    pub fn unfreeze_all(&self) -> usize {
        let (lock, _) = &*self.state;
        let mut s = lock.lock().unwrap_or_else(|e| e.into_inner());
        let count = s.items.len();
        s.items.clear();
        count
    }

    pub fn is_frozen(&self, pid: u32, address: u64) -> bool {
        let (lock, _) = &*self.state;
        let s = lock.lock().unwrap_or_else(|e| e.into_inner());
        s.items.contains_key(&(pid, address))
    }

    /// Queries frozen state for a batch of addresses under a single mutex acquisition.
    pub fn frozen_flags_batch(&self, pid: u32, addresses: &[u64]) -> Vec<bool> {
        if addresses.is_empty() {
            return Vec::new();
        }
        let (lock, _) = &*self.state;
        let s = lock.lock().unwrap_or_else(|e| e.into_inner());
        addresses
            .iter()
            .map(|&addr| s.items.contains_key(&(pid, addr)))
            .collect()
    }
}

static FREEZE_ENGINE: OnceLock<FreezeEngine> = OnceLock::new();

pub fn get_freeze_engine() -> &'static FreezeEngine {
    FREEZE_ENGINE.get_or_init(FreezeEngine::new)
}

/// Strips ARM64 Top-Byte Ignore (TBI / MTE) tag bits `[63:56]` from userspace
/// virtual addresses (bit 55 == 0), leaving kernel virtual addresses unchanged.
#[inline]
pub(crate) fn normalize_arm64_user_va(addr: u64) -> u64 {
    if (addr & (1u64 << 55)) == 0 {
        addr & 0x00FF_FFFF_FFFF_FFFF
    } else {
        addr
    }
}

/// Prepends a `0` offset so `HMKPM_MAGIC_READ_CHAIN` (which adds `offsets[h]` before
/// dereferencing) matches HuntMemory's dereference-first pointer chain semantics.
#[inline]
pub(crate) fn build_kernel_chain_offsets(offsets: &[i64]) -> Vec<i64> {
    let mut chain_offsets = Vec::with_capacity(offsets.len() + 1);
    chain_offsets.push(0i64);
    chain_offsets.extend_from_slice(offsets);
    chain_offsets
}

/// Resolves a multi-level pointer chain in target process memory.
///
/// Follows the standard multi-level pointer dereference contract:
/// - Step 1: Read 64-bit pointer (`u64`) from `base_addr`.
/// - Step 2: Strip ARM64 TBI/MTE userspace tags and add `offsets[0]` to get next address.
/// - Step 3: Repeat for each subsequent offset in `offsets[1..]`.
/// - Returns the final resolved 64-bit virtual memory address.
///
/// Uses `HMKPM_MAGIC_READ_CHAIN` in a single syscall when `HMKPM_FEATURE_READ_CHAIN` is
/// supported and `offsets.len() + 1 <= HMKPM_MAX_CHAIN_DEPTH`.
pub fn resolve_pointer_chain(pid: u32, base_addr: u64, offsets: &[i64]) -> Result<u64, String> {
    let normalized_base = normalize_arm64_user_va(base_addr);
    if normalized_base == 0 {
        return Err("Base address cannot be 0x0".to_string());
    }

    if offsets.is_empty() {
        return Ok(normalized_base);
    }

    if offsets.len() < kpm::HMKPM_MAX_CHAIN_DEPTH
        && kpm::is_feature_supported(kpm::HMKPM_FEATURE_READ_CHAIN)
    {
        let chain_offsets = build_kernel_chain_offsets(offsets);
        let req = [kpm::ChainRequest {
            base_va: normalized_base,
            offsets: &chain_offsets,
            read_size: 0,
            flags: 0,
        }];
        let results = kpm::read_chain(pid, &req)?;
        let res = results
            .first()
            .ok_or_else(|| "Empty HMKPM read_chain response".to_string())?;
        return match res.status {
            kpm::HMKPM_CHAIN_STATUS_OK => Ok(res.resolved_va),
            kpm::HMKPM_CHAIN_STATUS_FAULT_HOP => Err(format!(
                "Pointer chain fault at hop {} (address: 0x{:x})",
                res.hops_done, res.resolved_va
            )),
            kpm::HMKPM_CHAIN_STATUS_BAD_REQ => {
                Err("Invalid pointer chain request flags".to_string())
            }
            other => Err(format!(
                "Pointer chain failed with status {other} at hop {} (address: 0x{:x})",
                res.hops_done, res.resolved_va
            )),
        };
    }

    let mut current_addr = normalized_base;

    for (idx, &offset) in offsets.iter().enumerate() {
        if current_addr < 0x1000 {
            return Err(format!(
                "Null or invalid pointer at level {idx} (address: 0x{current_addr:x})"
            ));
        }

        if !crate::v2p::is_page_present(pid, current_addr, crate::v2p::PAGE_FLAG_PRESENT)? {
            return Err(format!(
                "Page not resident at level {idx} (address: 0x{current_addr:x})"
            ));
        }

        let mut buf = [0u8; 8];
        kpm::read_memory(pid, current_addr, &mut buf).map_err(|e| {
            format!("Failed to dereference pointer at 0x{current_addr:x} (level {idx}): {e}")
        })?;

        let ptr = normalize_arm64_user_va(u64::from_le_bytes(buf));
        if ptr == 0 {
            return Err(format!(
                "Null pointer encountered at level {idx} (0x{current_addr:x} -> 0x0)"
            ));
        }

        // Apply signed offset safely
        current_addr = if offset >= 0 {
            ptr.checked_add(offset as u64).ok_or_else(|| {
                format!("Address overflow at level {idx}: 0x{ptr:x} + 0x{offset:x}")
            })?
        } else {
            ptr.checked_sub(offset.unsigned_abs()).ok_or_else(|| {
                format!(
                    "Address underflow at level {idx}: 0x{ptr:x} - 0x{:x}",
                    offset.unsigned_abs()
                )
            })?
        };
    }

    Ok(current_addr)
}

/// Reads a typed value by dereferencing a multi-level pointer chain.
///
/// Uses `HMKPM_MAGIC_READ_CHAIN` to resolve all hops and read the terminal value in a single
/// kernel syscall whenever supported.
pub fn read_pointer_value(
    pid: u32,
    base_addr: u64,
    offsets: &[i64],
    vtype: ValueType,
) -> Result<String, String> {
    let normalized_base = normalize_arm64_user_va(base_addr);
    if normalized_base == 0 {
        return Err("Base address cannot be 0x0".to_string());
    }

    let read_size = vtype.size();
    if !offsets.is_empty()
        && offsets.len() < kpm::HMKPM_MAX_CHAIN_DEPTH
        && read_size <= kpm::HMKPM_MAX_CHAIN_READ_SIZE
        && kpm::is_feature_supported(kpm::HMKPM_FEATURE_READ_CHAIN)
    {
        let chain_offsets = build_kernel_chain_offsets(offsets);
        let req = [kpm::ChainRequest {
            base_va: normalized_base,
            offsets: &chain_offsets,
            read_size: read_size as u32,
            flags: 0,
        }];
        let results = kpm::read_chain(pid, &req)?;
        let res = results
            .first()
            .ok_or_else(|| "Empty HMKPM read_chain response".to_string())?;
        return match res.status {
            kpm::HMKPM_CHAIN_STATUS_OK if res.data.len() == read_size => {
                Ok(bytes_to_value_str(&res.data, vtype))
            }
            kpm::HMKPM_CHAIN_STATUS_FAULT_HOP => Err(format!(
                "Pointer chain fault at hop {} (address: 0x{:x})",
                res.hops_done, res.resolved_va
            )),
            kpm::HMKPM_CHAIN_STATUS_FAULT_DATA => Err(format!(
                "Read pointer target at 0x{:x} failed (page not resident or truncated)",
                res.resolved_va
            )),
            other => Err(format!(
                "Read pointer chain failed with status {other} at 0x{:x}",
                res.resolved_va
            )),
        };
    }

    let target_addr = resolve_pointer_chain(pid, normalized_base, offsets)?;
    if !crate::v2p::is_page_present(pid, target_addr, crate::v2p::PAGE_FLAG_PRESENT)? {
        return Err(format!("Page not resident at 0x{target_addr:x}"));
    }
    let mut buf = vec![0u8; read_size];
    kpm::read_memory(pid, target_addr, &mut buf)
        .map_err(|e| format!("Read pointer target at 0x{target_addr:x} failed: {e}"))?;
    Ok(bytes_to_value_str(&buf, vtype))
}

/// Writes a typed value by dereferencing a multi-level pointer chain.
pub fn write_pointer_value(
    pid: u32,
    base_addr: u64,
    offsets: &[i64],
    value_str: &str,
    vtype: ValueType,
) -> Result<(), String> {
    let target_addr = resolve_pointer_chain(pid, base_addr, offsets)?;
    write_value(pid, target_addr, value_str, vtype)
}

/// Reads a value encoded with a custom static XOR mask.
pub fn read_xor_value(
    pid: u32,
    address: u64,
    xor_key: u64,
    vtype: ValueType,
) -> Result<String, String> {
    if !crate::v2p::is_page_present(pid, address, crate::v2p::PAGE_FLAG_PRESENT)? {
        return Err(format!("Page not resident at 0x{address:x}"));
    }
    let mut buf = vec![0u8; vtype.size()];
    kpm::read_memory(pid, address, &mut buf)
        .map_err(|e| format!("Read XOR memory at 0x{address:x} failed: {e}"))?;

    let key_bytes = xor_key.to_le_bytes();
    for (i, b) in buf.iter_mut().enumerate() {
        *b ^= key_bytes[i % key_bytes.len()];
    }

    Ok(bytes_to_value_str(&buf, vtype))
}

/// Writes a value encoded with a custom static XOR mask.
pub fn write_xor_value(
    pid: u32,
    address: u64,
    value_str: &str,
    xor_key: u64,
    vtype: ValueType,
) -> Result<(), String> {
    let mut bytes = value_str_to_bytes(value_str, vtype)?;
    let key_bytes = xor_key.to_le_bytes();
    for (i, b) in bytes.iter_mut().enumerate() {
        *b ^= key_bytes[i % key_bytes.len()];
    }

    write_raw_bytes(pid, address, &bytes)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn test_encode_big_double_bytes_avoids_negative_or_overflow_truncation() {
        let mut existing = [0u8; 16];
        existing[8..12].copy_from_slice(&6i32.to_le_bytes());

        let pos = BigDouble {
            mantissa: 2.5,
            exponent: 8,
        };
        let (_, len_pos) = encode_big_double_bytes(pos, Some(&existing));
        assert_eq!(len_pos, 12);

        let neg = BigDouble {
            mantissa: 2.5,
            exponent: -5,
        };
        let (out_neg, len_neg) = encode_big_double_bytes(neg, Some(&existing));
        assert_eq!(len_neg, 16);
        assert_eq!(i64::from_le_bytes(out_neg[8..16].try_into().unwrap()), -5);

        let huge = BigDouble {
            mantissa: 1.0,
            exponent: (i32::MAX as i64) + 10,
        };
        let (out_huge, len_huge) = encode_big_double_bytes(huge, Some(&existing));
        assert_eq!(len_huge, 16);
        assert_eq!(
            i64::from_le_bytes(out_huge[8..16].try_into().unwrap()),
            (i32::MAX as i64) + 10
        );
    }

    #[test]
    fn test_normalize_arm64_user_va_strips_tbi_mte_tag() {
        // Android Scudo/MTE tagged heap pointer (top byte 0xb4, bit 55 == 0)
        assert_eq!(
            normalize_arm64_user_va(0xb400_007a_1234_5678),
            0x0000_007a_1234_5678
        );
        // Tagged null pointer becomes canonical 0
        assert_eq!(normalize_arm64_user_va(0xb400_0000_0000_0000), 0);
        // Already canonical userspace VA stays unchanged
        assert_eq!(
            normalize_arm64_user_va(0x0000_007a_1234_5678),
            0x0000_007a_1234_5678
        );
        // Kernel VA (bit 55 == 1) is preserved verbatim
        assert_eq!(
            normalize_arm64_user_va(0xffff_8000_0000_1000),
            0xffff_8000_0000_1000
        );
    }

    #[test]
    fn test_resolve_pointer_chain_empty_offsets_normalizes_base() {
        let resolved = resolve_pointer_chain(1234, 0xb400_007a_1234_5678, &[]).unwrap();
        assert_eq!(resolved, 0x0000_007a_1234_5678);
        assert!(resolve_pointer_chain(1234, 0xb400_0000_0000_0000, &[]).is_err());
    }

    #[test]
    fn test_build_kernel_chain_offsets_prepends_zero() {
        assert_eq!(
            build_kernel_chain_offsets(&[0x10, 0x20]),
            vec![0, 0x10, 0x20]
        );
        assert_eq!(build_kernel_chain_offsets(&[-0x8]), vec![0, -0x8]);
    }

    #[test]
    fn test_freeze_engine_frozen_flags_batch() {
        let mut items = HashMap::new();
        items.insert(
            (42, 0x1000),
            FreezeItem {
                pid: 42,
                address: 0x1000,
                bytes: Arc::from([1u8, 0, 0, 0].as_slice()),
                consecutive_failures: 0,
            },
        );
        items.insert(
            (99, 0x2000),
            FreezeItem {
                pid: 99,
                address: 0x2000,
                bytes: Arc::from([2u8, 0, 0, 0].as_slice()),
                consecutive_failures: 0,
            },
        );
        let engine = FreezeEngine {
            state: Arc::new((
                Mutex::new(FreezeState {
                    items,
                    running: false,
                    worker_alive: false,
                    interval_ms: 100,
                }),
                Condvar::new(),
            )),
        };

        assert_eq!(
            engine.frozen_flags_batch(42, &[0x1000, 0x2000, 0x3000]),
            vec![true, false, false]
        );
        assert!(engine.frozen_flags_batch(42, &[]).is_empty());
    }
}
