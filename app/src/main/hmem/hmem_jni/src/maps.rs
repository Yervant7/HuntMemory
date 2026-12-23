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

use crate::logger;
use crate::types::MemoryRegion;
use crate::v2p::{PAGE_FLAG_PRESENT, V2pReader};
use std::fs::File;
use std::io::{BufRead, BufReader};

/// Formats POSIX/maps permission flags into a 4-character ASCII string without `format!`.
#[inline]
pub(crate) fn format_perms_ascii(read: bool, write: bool, exec: bool, shared: bool) -> String {
    let perms = [
        if read { b'r' } else { b'-' },
        if write { b'w' } else { b'-' },
        if exec { b'x' } else { b'-' },
        if shared { b's' } else { b'p' },
    ];
    String::from_utf8(perms.to_vec()).unwrap_or_else(|_| "----".to_string())
}

#[derive(Debug, Clone)]
pub struct MapsOptions {
    pub require_read: bool,

    /// Requires write permission ('w')
    pub require_write: bool,

    /// If true, considers swapped pages as valid.
    pub include_swapped: bool,

    /// Minimum region size in bytes.
    pub min_size: u64,

    /// When true, merges contiguous adjacent regions with identical permissions and paths.
    pub merge_adjacent: bool,
}

impl Default for MapsOptions {
    fn default() -> Self {
        Self {
            require_read: true,
            require_write: false,
            include_swapped: true,
            min_size: 0,
            merge_adjacent: true,
        }
    }
}

/// Converts hardware page-table region entries returned by `HMKPM_MAGIC_ENUM_REGIONS`
/// into `MemoryRegion` descriptors honoring `MapsOptions`.
pub fn enum_regions_to_memory_regions(
    entries: &[crate::kpm::HmkpmRegionEntry],
    opts: &MapsOptions,
) -> Vec<MemoryRegion> {
    let mut regions = Vec::with_capacity(entries.len());
    for entry in entries {
        if entry.size == 0 {
            continue;
        }
        let has_read = (entry.flags & crate::kpm::HMKPM_REGION_FLAG_READ) != 0;
        let has_write = (entry.flags & crate::kpm::HMKPM_REGION_FLAG_WRITE) != 0;
        let has_exec = (entry.flags & crate::kpm::HMKPM_REGION_FLAG_EXEC) != 0;

        if opts.require_read && !has_read {
            continue;
        }
        if opts.require_write && !has_write {
            continue;
        }
        if opts.min_size > 0 && entry.size < opts.min_size {
            continue;
        }

        let start = entry.start_va;
        let end = start.saturating_add(entry.size);
        if end <= start {
            continue;
        }

        let permissions = format_perms_ascii(has_read, has_write, has_exec, false);

        regions.push(MemoryRegion {
            start,
            end,
            permissions,
            offset: 0,
            path: String::new(),
            merged_count: 1,
        });
    }

    if opts.merge_adjacent {
        merge_adjacent_regions(regions)
    } else {
        regions
    }
}

/// Converts Layer 2 named VMA entries returned by `HMKPM_MAGIC_ENUM_VMAS`
/// into `MemoryRegion` descriptors honoring `MapsOptions` and optional V2P filtering.
pub fn enum_vmas_to_memory_regions(
    entries: &[crate::kpm::HmkpmVmaEntry],
    opts: &MapsOptions,
    mut v2p_scanner: Option<&mut V2pReader>,
) -> Vec<MemoryRegion> {
    let mut regions = Vec::with_capacity(entries.len());
    for entry in entries {
        let start = entry.start_va;
        let end = entry.end_va;
        if end <= start {
            continue;
        }

        let has_read = (entry.flags & crate::kpm::HMKPM_VMA_FLAG_READ) != 0;
        let has_write = (entry.flags & crate::kpm::HMKPM_VMA_FLAG_WRITE) != 0;
        let has_exec = (entry.flags & crate::kpm::HMKPM_VMA_FLAG_EXEC) != 0;
        let is_shared = (entry.flags & crate::kpm::HMKPM_VMA_FLAG_SHARED) != 0;

        if opts.require_read && !has_read {
            continue;
        }
        if opts.require_write && !has_write {
            continue;
        }

        let size = end - start;
        if opts.min_size > 0 && size < opts.min_size {
            continue;
        }

        let raw_name = entry.name_string();
        let path = normalize_path(&raw_name);
        if is_excluded_region(&path) {
            continue;
        }

        let is_file = is_file_backed(&path);
        let is_swappable = region_supports_swap(&path);
        if !is_file {
            let can_be_swapped = opts.include_swapped && is_swappable;
            if !can_be_swapped
                && let Some(scan) = v2p_scanner.as_deref_mut()
                && let Ok(false) = scan.has_candidate_pages(start, end, PAGE_FLAG_PRESENT)
            {
                continue;
            }
        }

        let permissions = format_perms_ascii(has_read, has_write, has_exec, is_shared);

        regions.push(MemoryRegion {
            start,
            end,
            permissions,
            offset: entry.file_offset,
            path,
            merged_count: 1,
        });
    }

    if opts.merge_adjacent {
        merge_adjacent_regions(regions)
    } else {
        regions
    }
}

/// Resolves a module base address from Layer 2 `HmkpmVmaEntry` records.
pub fn find_module_base_in_vmas(
    entries: &[crate::kpm::HmkpmVmaEntry],
    module_name: &str,
) -> Option<u64> {
    let module_name = module_name.trim();
    if module_name.is_empty() {
        return None;
    }

    let mut fallback_base: Option<u64> = None;
    for entry in entries {
        if entry.end_va <= entry.start_va {
            continue;
        }
        let raw_path = entry.name_string();
        if path_matches_module(&raw_path, module_name) {
            let calculated_base = entry.start_va.saturating_sub(entry.file_offset);
            if entry.file_offset == 0 {
                return Some(entry.start_va);
            } else if fallback_base.is_none() {
                fallback_base = Some(calculated_base);
            }
        }
    }

    fallback_base
}

/// Enumerates target process memory regions with layered kernel resolution:
/// 1. Prefers Layer 2 BTF-gated `HMKPM_MAGIC_ENUM_VMAS` (zero `/proc/<pid>/maps` FDs)
///    when named anonymous mappings are populated.
/// 2. Streams `/proc/<pid>/maps` with minimal heap allocations and V2P residency checks.
/// 3. Falls back to Layer 2 VMAs (if already fetched) or Layer 1 `HMKPM_MAGIC_ENUM_REGIONS`
///    when `/proc/<pid>/maps` is inaccessible.
pub fn parse_maps(pid: u32, opts: &MapsOptions) -> Result<Vec<MemoryRegion>, String> {
    if pid == 0 {
        return Err("PID cannot be 0".to_string());
    }

    let mut fallback_vmas: Option<Vec<crate::kpm::HmkpmVmaEntry>> = None;
    if crate::kpm::is_feature_supported(crate::kpm::HMKPM_FEATURE_ENUM_VMAS) {
        let vma_flags = if opts.require_write {
            crate::kpm::HMKPM_ENUM_VMA_FLAG_WRITABLE_ONLY
        } else {
            0
        };
        match crate::kpm::enum_vmas(pid, vma_flags, 0, 0) {
            Ok(entries) => {
                let has_anon_named = entries
                    .iter()
                    .any(|e| (e.flags & crate::kpm::HMKPM_VMA_FLAG_ANON_NAMED) != 0);
                if has_anon_named {
                    let mut v2p_scanner = match V2pReader::new(pid) {
                        Ok(reader) => Some(reader),
                        Err(e) => {
                            logger::debug(
                                "Maps",
                                &format!("V2pReader unavailable for pid={pid}: {e}"),
                            );
                            None
                        }
                    };
                    return Ok(enum_vmas_to_memory_regions(
                        &entries,
                        opts,
                        v2p_scanner.as_mut(),
                    ));
                }
                fallback_vmas = Some(entries);
            }
            Err(e) => {
                logger::debug("Maps", &format!("enum_vmas fallback for pid={pid}: {e}"));
            }
        }
    }

    let maps_path = format!("/proc/{pid}/maps");
    let file = match File::open(&maps_path) {
        Ok(f) => f,
        Err(open_err) => {
            if let Some(entries) = fallback_vmas {
                let mut v2p_scanner = match V2pReader::new(pid) {
                    Ok(reader) => Some(reader),
                    Err(e) => {
                        logger::debug("Maps", &format!("V2pReader unavailable for pid={pid}: {e}"));
                        None
                    }
                };
                return Ok(enum_vmas_to_memory_regions(
                    &entries,
                    opts,
                    v2p_scanner.as_mut(),
                ));
            }
            if crate::kpm::is_feature_supported(crate::kpm::HMKPM_FEATURE_ENUM_REGIONS) {
                let enum_flags = if opts.require_write {
                    crate::kpm::HMKPM_ENUM_FLAG_WRITABLE_ONLY
                } else {
                    0
                };
                match crate::kpm::enum_regions(pid, enum_flags, 0, 0) {
                    Ok(entries) => return Ok(enum_regions_to_memory_regions(&entries, opts)),
                    Err(e) => {
                        logger::debug(
                            "Maps",
                            &format!("enum_regions fallback failed for pid={pid}: {e}"),
                        );
                    }
                }
            }
            return Err(format!("Cannot read {maps_path}: {open_err}"));
        }
    };
    let mut reader = BufReader::with_capacity(64 * 1024, file);

    let mut regions = Vec::with_capacity(1024);

    // Initialize V2P reader to filter non-resident pages via direct kernel MMU translation.
    // Graceful fallback if V2P is not supported or fails to initialize.
    let mut scanner = match V2pReader::new(pid) {
        Ok(reader) => Some(reader),
        Err(e) => {
            logger::debug("Maps", &format!("V2pReader unavailable for pid={pid}: {e}"));
            None
        }
    };
    let mut raw_line = Vec::with_capacity(512);

    loop {
        raw_line.clear();
        let n = reader
            .read_until(b'\n', &mut raw_line)
            .map_err(|e| format!("Cannot read {maps_path}: {e}"))?;
        if n == 0 {
            break;
        }

        let line = String::from_utf8_lossy(&raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        // Format: address perms offset dev inode [path]
        let mut tokens = trimmed.split_ascii_whitespace();

        let Some(addr_range) = tokens.next() else {
            continue;
        };
        let Some((start_str, end_str)) = addr_range.split_once('-') else {
            continue;
        };

        let Ok(start) = u64::from_str_radix(start_str, 16) else {
            continue;
        };
        let Ok(end) = u64::from_str_radix(end_str, 16) else {
            continue;
        };

        if end <= start {
            continue;
        }

        let Some(permissions) = tokens.next() else {
            continue;
        };

        if opts.require_read && !permissions.contains('r') {
            continue;
        }

        if opts.require_write && !permissions.contains('w') {
            continue;
        }

        let offset = tokens
            .next()
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .unwrap_or(0);

        let _dev = tokens.next();
        let _inode = tokens.next();

        // Extract path as a direct slice from the original line
        let path_slice = extract_maps_path(trimmed);
        let path = normalize_path(path_slice);

        if is_excluded_region(&path) {
            continue;
        }

        let size = end - start;

        if opts.min_size > 0 && size < opts.min_size {
            continue;
        }

        // V2P check: apply to non-file-backed regions when swap is not preserved for this region
        let is_file = is_file_backed(&path);
        let is_swappable = region_supports_swap(&path);

        if !is_file {
            let can_be_swapped = opts.include_swapped && is_swappable;
            if !can_be_swapped
                && let Some(ref mut scan) = scanner
                && let Ok(false) = scan.has_candidate_pages(start, end, PAGE_FLAG_PRESENT)
            {
                continue;
            }
        }

        regions.push(MemoryRegion {
            start,
            end,
            permissions: permissions.to_string(),
            offset,
            path,
            merged_count: 1,
        });
    }

    if opts.merge_adjacent {
        Ok(merge_adjacent_regions(regions))
    } else {
        Ok(regions)
    }
}

/// Consolidates contiguous memory regions that have identical permissions,
/// identical paths, and contiguous file offsets (for file-backed regions).
pub fn merge_adjacent_regions(regions: Vec<MemoryRegion>) -> Vec<MemoryRegion> {
    if regions.len() <= 1 {
        return regions;
    }

    let mut merged = Vec::with_capacity(regions.len());
    let mut iter = regions.into_iter();
    let Some(mut current) = iter.next() else {
        return merged;
    };

    for next in iter {
        let is_adjacent = current.end == next.start;
        let same_perms = current.permissions == next.permissions;
        let same_path = current.path == next.path;
        let offset_ok = if is_file_backed(&current.path) {
            next.offset == current.offset.saturating_add(current.end - current.start)
        } else {
            true
        };

        if is_adjacent && same_perms && same_path && offset_ok {
            current.end = next.end;
            current.merged_count = current.merged_count.saturating_add(next.merged_count);
        } else {
            merged.push(current);
            current = next;
        }
    }

    merged.push(current);
    merged
}

/// Extracts the path slice from the maps line without heap allocations.
fn extract_maps_path(line: &str) -> &str {
    let mut spaces = 0;
    let mut in_whitespace = false;

    for (idx, b) in line.bytes().enumerate() {
        if b == b' ' || b == b'\t' {
            if !in_whitespace {
                spaces += 1;
                in_whitespace = true;
                if spaces == 5 {
                    return line[idx..].trim();
                }
            }
        } else {
            in_whitespace = false;
        }
    }

    ""
}

/// Checks whether a region supports swap.
pub fn region_supports_swap(path: &str) -> bool {
    if is_excluded_region(path) {
        return false;
    }

    if is_file_backed(path) {
        return false;
    }

    // Heap
    if path == "[heap]" || path.starts_with("[heap") {
        return true;
    }

    // Stack
    if path.contains("[stack]") || path.contains("[stack:") {
        return true;
    }

    // Allocators
    if path.contains("[anon:libc_malloc]")
        || path.contains("[anon:scudo:")
        || path.contains("[anon:GWP-ASan]")
        || path.contains("[anon:jemalloc]")
        || path.contains("[anon:malloc]")
    {
        return true;
    }

    // BSS
    if path.contains("[anon:.bss]") || path.contains("[anon:bss]") {
        return true;
    }

    // Java heap / ART
    if path.contains("/dev/ashmem/dalvik")
        || path.contains("[anon:dalvik-")
        || path.contains("[anon:art_")
        || path.contains("[anon:main space]")
        || path.contains("[anon:alloc space]")
        || path.contains("[anon:region space]")
        || path.contains("[anon:zygote")
        || path.contains("[anon:large object space]")
        || path.contains("[anon:non moving space]")
    {
        return true;
    }

    // Ashmem
    if path.contains("/dev/ashmem") || path.contains("[anon:ashmem]") {
        return true;
    }

    // memfd/shmem
    if path.starts_with("/memfd:") {
        return true;
    }

    // Anonymous
    if path.is_empty() || path.starts_with("[anon:") {
        return true;
    }

    false
}

#[inline]
fn is_data_region(path: &str) -> bool {
    (path.starts_with("/data/app/")
        || path.starts_with("/data/data/")
        || path.starts_with("/data/user/")
        || path.starts_with("/data/user_de/")
        || path.starts_with("/mnt/expand/"))
        && !is_native_libs_region(path)
}

#[inline]
fn is_native_libs_region(path: &str) -> bool {
    path.ends_with(".so")
}

/// Removes " (deleted)" suffix and extra whitespace.
fn normalize_path(raw: &str) -> String {
    let p = raw.trim();
    let p = p.strip_suffix(" (deleted)").unwrap_or(p);
    p.trim().to_string()
}

/// Excludes regions that should not be directly read or written.
fn is_excluded_region(path: &str) -> bool {
    let p = path.trim();

    if p.is_empty() {
        return false;
    }

    // Special kernel pages (including ARM64 sigpage).
    if matches!(
        p,
        "[vvar]" | "[vdso]" | "[vectors]" | "[vsyscall]" | "[uprobes]" | "[sigpage]"
    ) {
        return true;
    }

    // Special anonymous regions that are typically not relevant.
    if p.starts_with("[anon:tracefs") || p.starts_with("[anon:inotify") {
        return true;
    }

    // Pseudo filesystems.
    if p.starts_with("/proc/")
        || p.starts_with("/sys/")
        || p.starts_with("/debug/")
        || p.starts_with("/trace/")
    {
        return true;
    }

    // Devices: exclude all /dev/ device nodes except /dev/ashmem.
    if p.starts_with("/dev/") {
        if p.starts_with("/dev/ashmem") {
            return false;
        }
        return true;
    }

    false
}

/// Checks whether a mapped region corresponds to a filesystem file (file-backed).
///
/// File-backed regions (e.g., `.apk`, `.so`, `.dex`, `.odex`, `.art`, regular filesystem files)
/// are excluded from V2P resident page checks by default, whereas non-file regions
/// (anonymous memory, heap, stack, ashmem, memfd) are checked against V2P.
pub fn is_file_backed(path: &str) -> bool {
    let p = path.trim();
    if p.is_empty() || p.starts_with('[') {
        return false;
    }
    if p.starts_with("/dev/") || p.starts_with("/memfd:") {
        return false;
    }
    p.starts_with('/')
}

/// Returns the base address of a module or 0 if not found.
pub fn get_module_base(pid: u32, module_name: &str) -> Result<u64, String> {
    Ok(get_module_base_opt(pid, module_name)?.unwrap_or(0))
}

/// Searches for a module base address via Layer 2 `HMKPM_MAGIC_ENUM_VMAS` (`FILE_ONLY`)
/// when available, falling back to streaming `/proc/<pid>/maps`.
pub fn get_module_base_opt(pid: u32, module_name: &str) -> Result<Option<u64>, String> {
    if pid == 0 {
        return Err("PID cannot be 0".to_string());
    }

    let module_name = module_name.trim();
    if module_name.is_empty() {
        return Ok(None);
    }

    if crate::kpm::is_feature_supported(crate::kpm::HMKPM_FEATURE_ENUM_VMAS) {
        match crate::kpm::enum_vmas(pid, crate::kpm::HMKPM_ENUM_VMA_FLAG_FILE_ONLY, 0, 0) {
            Ok(entries) => return Ok(find_module_base_in_vmas(&entries, module_name)),
            Err(e) => {
                logger::debug(
                    "Maps",
                    &format!("enum_vmas module base fallback for pid={pid}: {e}"),
                );
            }
        }
    }

    let maps_path = format!("/proc/{pid}/maps");
    let file = File::open(&maps_path).map_err(|e| format!("Cannot read {maps_path}: {e}"))?;
    let mut reader = BufReader::with_capacity(32 * 1024, file);

    let mut fallback_base: Option<u64> = None;
    let mut raw_line = Vec::with_capacity(512);

    loop {
        raw_line.clear();
        let n = reader
            .read_until(b'\n', &mut raw_line)
            .map_err(|e| format!("Cannot read {maps_path}: {e}"))?;
        if n == 0 {
            break;
        }

        let line = String::from_utf8_lossy(&raw_line);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }

        let mut tokens = trimmed.split_ascii_whitespace();

        let Some(addr_range) = tokens.next() else {
            continue;
        };
        let Some((start_str, _)) = addr_range.split_once('-') else {
            continue;
        };
        let Ok(start) = u64::from_str_radix(start_str, 16) else {
            continue;
        };

        let _perms = tokens.next();
        let offset = tokens
            .next()
            .and_then(|s| u64::from_str_radix(s, 16).ok())
            .unwrap_or(0);

        let _dev = tokens.next();
        let _inode = tokens.next();

        let raw_path = extract_maps_path(trimmed);
        if path_matches_module(raw_path, module_name) {
            let calculated_base = start.saturating_sub(offset);
            if offset == 0 {
                return Ok(Some(start));
            } else if fallback_base.is_none() {
                fallback_base = Some(calculated_base);
            }
        }
    }

    Ok(fallback_base)
}

#[inline]
fn ends_with_ignore_ascii_case(s: &str, suffix: &str) -> bool {
    if s.len() < suffix.len() {
        return false;
    }
    s[s.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
}

pub fn path_matches_module(path: &str, module_name: &str) -> bool {
    let mod_clean = module_name.trim();
    if mod_clean.is_empty() {
        return false;
    }

    let p = path.trim();
    let p = p.strip_suffix(" (deleted)").unwrap_or(p).trim();

    // Complete or partial path match without allocating strings
    if mod_clean.contains('/') {
        return p.ends_with(mod_clean) || ends_with_ignore_ascii_case(p, mod_clean);
    }

    // Basename comparison handling '/' and Android APK split separator '!'
    let basename = p.rsplit(['/', '!']).next().unwrap_or("");
    let basename = basename.strip_prefix("memfd:").unwrap_or(basename);

    if basename.eq_ignore_ascii_case(mod_clean) {
        return true;
    }

    // Match with or without .so suffix in either direction
    if let Some(without_ext) = basename.strip_suffix(".so")
        && without_ext.eq_ignore_ascii_case(mod_clean)
    {
        return true;
    }
    if let Some(without_ext) = mod_clean.strip_suffix(".so")
        && basename.eq_ignore_ascii_case(without_ext)
    {
        return true;
    }

    false
}

/// Filters memory regions by known types and/or custom filters.
pub fn filter_regions<S: AsRef<str>>(
    regions: &[MemoryRegion],
    filter_types: &[S],
    custom_filter: Option<&str>,
) -> Vec<MemoryRegion> {
    let custom = custom_filter.map(str::trim).filter(|s| !s.is_empty());

    if filter_types.is_empty() {
        return match custom {
            None => regions.to_vec(),
            Some(cf) => regions
                .iter()
                .filter(|r| r.path.contains(cf))
                .cloned()
                .collect(),
        };
    }

    // Pre-uppercase filter types once to eliminate allocations in the inner loop
    let upper_types: Vec<String> = filter_types
        .iter()
        .map(|s| s.as_ref().trim().to_ascii_uppercase())
        .collect();

    let has_custom_type = upper_types.iter().any(|t| t == "CUSTOM");

    regions
        .iter()
        .filter(|r| {
            let path = r.path.as_str();

            let type_ok = upper_types
                .iter()
                .any(|t| match_filter_type_upper(t.as_str(), path, custom));

            let custom_ok = match custom {
                Some(cf) if !has_custom_type => path.contains(cf),
                _ => true,
            };

            type_ok && custom_ok
        })
        .cloned()
        .collect()
}

#[allow(dead_code)]
pub fn match_filter_type(ft: &str, path: &str, custom: Option<&str>) -> bool {
    let ft_upper = ft.trim().to_ascii_uppercase();
    match_filter_type_upper(&ft_upper, path, custom)
}

fn match_filter_type_upper(ft_upper: &str, path: &str, custom: Option<&str>) -> bool {
    match ft_upper {
        "ALLOC" | "CA" => {
            path.contains("[anon:libc_malloc]")
                || path.contains("[anon:scudo:")
                || path.contains("[anon:GWP-ASan]")
                || path.contains("[anon:jemalloc]")
                || path.contains("[anon:malloc]")
        }

        "BSS" | "CB" => path.contains("[anon:.bss]") || path.contains("[anon:bss]"),

        "DATA" | "CD" => is_data_region(path),

        "HEAP" | "CH" => path == "[heap]" || path.starts_with("[heap"),

        "JAVA_HEAP" | "JH" => {
            path.contains("/dev/ashmem/dalvik")
                || path.contains("[anon:dalvik-")
                || path.contains("[anon:art_")
                || path.contains("[anon:main space]")
                || path.contains("[anon:alloc space]")
                || path.contains("[anon:region space]")
                || path.contains("[anon:zygote")
                || path.contains("[anon:large object space]")
                || path.contains("[anon:non moving space]")
        }

        "ANONYMOUS" | "A" => {
            path.is_empty()
                || (path.starts_with("[anon:")
                    && !path.contains("libc_malloc")
                    && !path.contains("scudo")
                    && !path.contains("jemalloc")
                    && !path.contains("GWP-ASan")
                    && !path.contains(".bss")
                    && !path.contains("dalvik")
                    && !path.contains("art_")
                    && !path.contains("ashmem"))
        }

        "STACK" | "S" => path.contains("[stack]") || path.contains("[stack:"),

        "ASHMEM" | "AS" => path.contains("/dev/ashmem") || path.contains("[anon:ashmem]"),

        "NATIVE_LIBS" | "NL" => is_native_libs_region(path),

        "FILES" | "F" => is_file_backed(path),

        "CUSTOM" => custom.is_some_and(|cf| path.contains(cf)),

        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_file_backed() {
        // Non-file regions: must return false
        assert!(!is_file_backed(""));
        assert!(!is_file_backed("   "));
        assert!(!is_file_backed("[heap]"));
        assert!(!is_file_backed("[stack]"));
        assert!(!is_file_backed("[stack:1234]"));
        assert!(!is_file_backed("[anon:libc_malloc]"));
        assert!(!is_file_backed("[anon:scudo:primary]"));
        assert!(!is_file_backed("[anon:dalvik-main space]"));
        assert!(!is_file_backed("[anon:.bss]"));
        assert!(!is_file_backed("/dev/ashmem"));
        assert!(!is_file_backed("/dev/ashmem/dalvik-LinearAlloc"));
        assert!(!is_file_backed("/dev/dma_heap/system"));
        assert!(!is_file_backed("/memfd:jit-cache"));

        // File-backed regions: must return true
        assert!(is_file_backed("/data/app/~~xyz==/base.apk"));
        assert!(is_file_backed("/data/data/com.example/databases/app.db"));
        assert!(is_file_backed("/system/lib64/libc.so"));
        assert!(is_file_backed(
            "/apex/com.android.runtime/lib64/bionic/libc.so"
        ));
        assert!(is_file_backed("/vendor/lib64/egl/libGLES.so"));
        assert!(is_file_backed("/storage/emulated/0/file.txt"));
    }

    #[test]
    fn test_is_excluded_region() {
        assert!(is_excluded_region("[vvar]"));
        assert!(is_excluded_region("[vdso]"));
        assert!(is_excluded_region("[sigpage]"));
        assert!(is_excluded_region("[vectors]"));
        assert!(is_excluded_region("/dev/null"));
        assert!(is_excluded_region("/dev/binder"));
        assert!(!is_excluded_region("/dev/ashmem"));
        assert!(!is_excluded_region("[heap]"));
        assert!(!is_excluded_region(""));
    }

    #[test]
    fn test_region_supports_swap() {
        assert!(region_supports_swap("[heap]"));
        assert!(region_supports_swap("[stack]"));
        assert!(region_supports_swap("[anon:scudo:primary]"));
        assert!(region_supports_swap("[anon:dalvik-main space]"));
        assert!(region_supports_swap("/dev/ashmem"));
        assert!(region_supports_swap(""));
        assert!(!region_supports_swap("/system/lib64/libc.so"));
        assert!(!region_supports_swap("[vdso]"));
    }

    #[test]
    fn test_maps_options_default() {
        let opts = MapsOptions::default();
        assert!(opts.require_read);
        assert!(!opts.require_write);
        assert!(opts.include_swapped);
        assert_eq!(opts.min_size, 0);
        assert!(opts.merge_adjacent);
    }

    #[test]
    fn test_path_matches_module() {
        assert!(path_matches_module(
            "/system/lib64/libcore.so",
            "libcore.so"
        ));
        assert!(path_matches_module("/system/lib64/libcore.so", "libcore"));
        assert!(path_matches_module(
            "/system/lib64/libcore.so (deleted)",
            "libcore"
        ));
        assert!(path_matches_module("/data/app/base.apk", "base.apk"));
        assert!(!path_matches_module(
            "/system/lib64/libcore_extra.so",
            "libcore"
        ));
        // Android Split APK '!'-separated paths
        assert!(path_matches_module(
            "/data/app/~~pkg/base.apk!libnative.so",
            "libnative.so"
        ));
        assert!(path_matches_module(
            "/data/app/~~pkg/split_config.arm64_v8a.apk!/lib/arm64-v8a/libnative.so",
            "libnative"
        ));
        // Bidirectional .so matching
        assert!(path_matches_module("/data/app/libnative", "libnative.so"));
    }

    #[test]
    fn test_match_filter_type_java_heap() {
        assert!(match_filter_type(
            "JAVA_HEAP",
            "[anon:dalvik-main space]",
            None
        ));
        assert!(match_filter_type("JAVA_HEAP", "[anon:region space]", None));
        assert!(match_filter_type(
            "JH",
            "/dev/ashmem/dalvik-LinearAlloc",
            None
        ));
    }

    #[test]
    fn test_merge_adjacent_regions_anon() {
        let regions = vec![
            MemoryRegion {
                start: 0x1000,
                end: 0x2000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[anon:scudo:primary]".to_string(),
                merged_count: 1,
            },
            MemoryRegion {
                start: 0x2000,
                end: 0x5000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[anon:scudo:primary]".to_string(),
                merged_count: 1,
            },
            MemoryRegion {
                start: 0x5000,
                end: 0x8000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[anon:scudo:primary]".to_string(),
                merged_count: 1,
            },
        ];

        let merged = merge_adjacent_regions(regions);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].start, 0x1000);
        assert_eq!(merged[0].end, 0x8000);
        assert_eq!(merged[0].merged_count, 3);
        assert_eq!(merged[0].permissions, "rw-p");
        assert_eq!(merged[0].path, "[anon:scudo:primary]");
    }

    #[test]
    fn test_merge_adjacent_regions_different_perms_not_merged() {
        let regions = vec![
            MemoryRegion {
                start: 0x1000,
                end: 0x2000,
                permissions: "r--p".to_string(),
                offset: 0,
                path: "/system/lib64/libc.so".to_string(),
                merged_count: 1,
            },
            MemoryRegion {
                start: 0x2000,
                end: 0x3000,
                permissions: "r-xp".to_string(),
                offset: 0x1000,
                path: "/system/lib64/libc.so".to_string(),
                merged_count: 1,
            },
        ];

        let merged = merge_adjacent_regions(regions);
        assert_eq!(merged.len(), 2);
        assert_eq!(merged[0].merged_count, 1);
        assert_eq!(merged[1].merged_count, 1);
    }

    #[test]
    fn test_merge_adjacent_regions_non_contiguous_not_merged() {
        let regions = vec![
            MemoryRegion {
                start: 0x1000,
                end: 0x2000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[heap]".to_string(),
                merged_count: 1,
            },
            MemoryRegion {
                start: 0x3000, // Gap of 0x1000
                end: 0x4000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[heap]".to_string(),
                merged_count: 1,
            },
        ];

        let merged = merge_adjacent_regions(regions);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn test_merge_adjacent_regions_file_backed_offset_mismatch() {
        let regions = vec![
            MemoryRegion {
                start: 0x1000,
                end: 0x2000,
                permissions: "r--p".to_string(),
                offset: 0,
                path: "/data/app/base.apk".to_string(),
                merged_count: 1,
            },
            MemoryRegion {
                start: 0x2000,
                end: 0x3000,
                permissions: "r--p".to_string(),
                offset: 0x5000, // Offset does not match 0x1000 (0 + 0x1000)
                path: "/data/app/base.apk".to_string(),
                merged_count: 1,
            },
        ];

        let merged = merge_adjacent_regions(regions);
        assert_eq!(merged.len(), 2);
    }

    #[test]
    fn test_parse_maps_zero_pid() {
        let opts = MapsOptions::default();
        assert!(parse_maps(0, &opts).is_err());
        assert!(get_module_base_opt(0, "libc.so").is_err());
    }

    #[test]
    fn test_enum_regions_to_memory_regions_conversion() {
        let entries = vec![
            crate::kpm::HmkpmRegionEntry {
                start_va: 0x1000,
                size: 0x2000,
                flags: crate::kpm::HMKPM_REGION_FLAG_READ | crate::kpm::HMKPM_REGION_FLAG_WRITE,
                _pad: 0,
            },
            crate::kpm::HmkpmRegionEntry {
                start_va: 0x3000,
                size: 0x1000,
                flags: crate::kpm::HMKPM_REGION_FLAG_READ | crate::kpm::HMKPM_REGION_FLAG_EXEC,
                _pad: 0,
            },
        ];

        let all_opts = MapsOptions::default();
        let all = enum_regions_to_memory_regions(&entries, &all_opts);
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].permissions, "rw-p");
        assert_eq!(all[1].permissions, "r-xp");

        let write_opts = MapsOptions {
            require_write: true,
            ..MapsOptions::default()
        };
        let writable = enum_regions_to_memory_regions(&entries, &write_opts);
        assert_eq!(writable.len(), 1);
        assert_eq!(writable[0].start, 0x1000);
        assert_eq!(writable[0].end, 0x3000);
    }

    fn mk_vma(
        start_va: u64,
        end_va: u64,
        file_offset: u64,
        flags: u32,
        name: &str,
    ) -> crate::kpm::HmkpmVmaEntry {
        let mut entry = crate::kpm::HmkpmVmaEntry {
            start_va,
            end_va,
            file_offset,
            flags,
            ..Default::default()
        };
        let bytes = name.as_bytes();
        let len = bytes.len().min(crate::kpm::HMKPM_VMA_NAME_MAX - 1);
        entry.name[..len].copy_from_slice(&bytes[..len]);
        entry.name_len = len as u16;
        entry
    }

    #[test]
    fn test_enum_vmas_to_memory_regions_and_module_base() {
        let entries = vec![
            mk_vma(
                0x7000_0000,
                0x7000_4000,
                0,
                crate::kpm::HMKPM_VMA_FLAG_READ | crate::kpm::HMKPM_VMA_FLAG_FILE_BACKED,
                "/data/app/libnative.so",
            ),
            mk_vma(
                0x7000_4000,
                0x7000_8000,
                0x4000,
                crate::kpm::HMKPM_VMA_FLAG_READ
                    | crate::kpm::HMKPM_VMA_FLAG_EXEC
                    | crate::kpm::HMKPM_VMA_FLAG_FILE_BACKED,
                "/data/app/libnative.so",
            ),
            mk_vma(
                0x7100_0000,
                0x7101_0000,
                0,
                crate::kpm::HMKPM_VMA_FLAG_READ
                    | crate::kpm::HMKPM_VMA_FLAG_WRITE
                    | crate::kpm::HMKPM_VMA_FLAG_SHARED
                    | crate::kpm::HMKPM_VMA_FLAG_ANON_NAMED,
                "[anon:scudo:primary]",
            ),
            mk_vma(
                0x7200_0000,
                0x7200_1000,
                0,
                crate::kpm::HMKPM_VMA_FLAG_READ | crate::kpm::HMKPM_VMA_FLAG_SPECIAL,
                "[vdso]",
            ),
        ];

        let all = enum_vmas_to_memory_regions(&entries, &MapsOptions::default(), None);
        // [vdso] is excluded
        assert_eq!(all.len(), 3);
        assert_eq!(all[0].permissions, "r--p");
        assert_eq!(all[0].path, "/data/app/libnative.so");
        assert_eq!(all[1].permissions, "r-xp");
        assert_eq!(all[1].offset, 0x4000);
        assert_eq!(all[2].permissions, "rw-s");
        assert_eq!(all[2].path, "[anon:scudo:primary]");

        assert_eq!(
            find_module_base_in_vmas(&entries, "libnative.so"),
            Some(0x7000_0000)
        );
        assert_eq!(
            find_module_base_in_vmas(&entries[1..], "libnative"),
            Some(0x7000_0000)
        );
        assert_eq!(find_module_base_in_vmas(&entries, "missing.so"), None);
    }
}
