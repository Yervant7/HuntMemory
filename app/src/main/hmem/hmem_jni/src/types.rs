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

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ValueType {
    Byte,
    Short,
    Int,
    Long,
    Float,
    Double,
    Float16,
}

impl ValueType {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_lowercase().as_str() {
            "byte" | "i8" | "u8" | "b" => Ok(ValueType::Byte),
            "short" | "i16" | "u16" | "w" | "word" => Ok(ValueType::Short),
            "int" | "i32" | "u32" | "d" | "dword" => Ok(ValueType::Int),
            "long" | "i64" | "u64" | "q" | "qword" => Ok(ValueType::Long),
            "float" | "f32" | "f" | "single" => Ok(ValueType::Float),
            "double" | "f64" | "d64" => Ok(ValueType::Double),
            "float16" | "f16" | "half" | "h" => Ok(ValueType::Float16),
            _ => Err(format!("Unsupported value type: {s}")),
        }
    }

    pub fn from_multi_str(s: &str) -> Result<Vec<Self>, String> {
        let clean = s.trim().to_lowercase();
        if clean == "all" || clean == "auto" || clean == "*" {
            return Ok(vec![
                ValueType::Byte,
                ValueType::Short,
                ValueType::Int,
                ValueType::Long,
                ValueType::Float,
                ValueType::Double,
                ValueType::Float16,
            ]);
        }
        let mut types = Vec::new();
        for part in clean.split([',', '|', ';']) {
            let p = part.trim();
            if !p.is_empty() {
                let vt = ValueType::from_str(p)?;
                if !types.contains(&vt) {
                    types.push(vt);
                }
            }
        }
        if types.is_empty() {
            Ok(vec![ValueType::Int])
        } else {
            Ok(types)
        }
    }

    #[inline(always)]
    pub fn size(&self) -> usize {
        match self {
            ValueType::Byte => 1,
            ValueType::Short | ValueType::Float16 => 2,
            ValueType::Int | ValueType::Float => 4,
            ValueType::Long | ValueType::Double => 8,
        }
    }

    #[inline]
    pub fn as_str(&self) -> &'static str {
        match self {
            ValueType::Byte => "byte",
            ValueType::Short => "short",
            ValueType::Int => "int",
            ValueType::Long => "long",
            ValueType::Float => "float",
            ValueType::Double => "double",
            ValueType::Float16 => "float16",
        }
    }
}

/// Software conversion between IEEE 754 half-precision (16-bit) and single-precision (32-bit) floats
#[inline]
pub fn f16_to_f32(h: u16) -> f32 {
    let sign = ((h >> 15) & 1) as u32;
    let exp = ((h >> 10) & 0x1F) as u32;
    let frac = (h & 0x3FF) as u32;

    if exp == 0 {
        if frac == 0 {
            // +/- 0
            f32::from_bits(sign << 31)
        } else {
            // Subnormal f16: branchless normalization using leading zeros (ARM64 CLZ)
            let lz = frac.leading_zeros();
            let f_exp = 134 - lz;
            let f_frac = (frac << (lz - 8)) & 0x007F_FFFF;
            f32::from_bits((sign << 31) | (f_exp << 23) | f_frac)
        }
    } else if exp == 0x1F {
        if frac == 0 {
            // Infinity
            f32::from_bits((sign << 31) | (0xFF << 23))
        } else {
            // NaN
            f32::from_bits((sign << 31) | (0xFF << 23) | (frac << 13) | 1)
        }
    } else {
        // Normal number: new exp = exp - 15 + 127
        let f_exp = exp + (127 - 15);
        let f_frac = frac << 13;
        f32::from_bits((sign << 31) | (f_exp << 23) | f_frac)
    }
}

/// Software conversion from 32-bit single-precision float to IEEE 754 16-bit half-precision
/// using round-to-nearest-even rounding.
#[inline]
pub fn f32_to_f16(f: f32) -> u16 {
    let bits = f.to_bits();
    let sign = (bits >> 31) & 1;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x007F_FFFF;

    if exp == 0xFF {
        // Infinity or NaN
        let h_frac = if frac != 0 { 0x200 } else { 0 };
        ((sign << 15) | (0x1F << 10) | h_frac) as u16
    } else {
        let mut new_exp = exp - 127 + 15;
        if new_exp >= 0x1F {
            // Overflow to infinity
            ((sign << 15) | (0x1F << 10)) as u16
        } else if new_exp <= 0 {
            if new_exp < -10 {
                // Underflow to zero
                (sign << 15) as u16
            } else {
                // Subnormal in f16 with round-to-nearest-even
                let full_frac = frac | 0x0080_0000;
                let shift = (14 - new_exp) as u32;
                let mut h_frac = full_frac >> shift;
                let rem = full_frac & ((1u32 << shift) - 1);
                let half = 1u32 << (shift - 1);
                if rem > half || (rem == half && (h_frac & 1) != 0) {
                    h_frac += 1;
                }
                ((sign << 15) | h_frac) as u16
            }
        } else {
            // Normal number with round-to-nearest-even
            let mut h_frac = frac >> 13;
            let rem = frac & 0x1FFF;
            if rem > 0x1000 || (rem == 0x1000 && (h_frac & 1) != 0) {
                h_frac += 1;
                if h_frac == 0x400 {
                    h_frac = 0;
                    new_exp += 1;
                    if new_exp >= 0x1F {
                        return ((sign << 15) | (0x1F << 10)) as u16;
                    }
                }
            }
            ((sign << 15) | ((new_exp as u32) << 10) | h_frac) as u16
        }
    }
}

#[allow(clippy::enum_variant_names)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObscuredType {
    ObscuredInt,    // 4 bytes cryptoKey ^ 4 bytes hiddenValue = i32
    ObscuredFloat,  // 4 bytes cryptoKey ^ 4 bytes hiddenValue = f32 bits
    ObscuredDouble, // 8 bytes cryptoKey ^ 8 bytes hiddenValue = f64 bits
    ObscuredLong,   // 8 bytes cryptoKey ^ 8 bytes hiddenValue = i64
}

impl ObscuredType {
    pub fn from_str(s: &str) -> Result<Self, String> {
        match s.trim().to_lowercase().as_str() {
            "obscured_int" | "obscuredint" | "actk_int" | "xor_int" | "xor_i32" | "xori32"
            | "obscured" => Ok(ObscuredType::ObscuredInt),
            "obscured_float" | "obscuredfloat" | "actk_float" | "xor_float" | "xor_f32"
            | "xorf32" => Ok(ObscuredType::ObscuredFloat),
            "obscured_double" | "obscureddouble" | "actk_double" | "xor_double" | "xor_f64"
            | "xorf64" => Ok(ObscuredType::ObscuredDouble),
            "obscured_long" | "obscuredlong" | "actk_long" | "xor_long" | "xor_i64" | "xori64" => {
                Ok(ObscuredType::ObscuredLong)
            }
            _ => Err(format!("Unsupported obscured type: {s}")),
        }
    }

    #[inline(always)]
    pub fn size(&self) -> usize {
        match self {
            ObscuredType::ObscuredInt | ObscuredType::ObscuredFloat => 8,
            ObscuredType::ObscuredDouble | ObscuredType::ObscuredLong => 16,
        }
    }

    #[inline]
    #[allow(dead_code)]
    pub fn as_str(&self) -> &'static str {
        match self {
            ObscuredType::ObscuredInt => "obscured_int",
            ObscuredType::ObscuredFloat => "obscured_float",
            ObscuredType::ObscuredDouble => "obscured_double",
            ObscuredType::ObscuredLong => "obscured_long",
        }
    }
}

/// Representation of numbers stored as scientific notation structs:
/// - BreakInfinity / Decimal structs: `{ mantissa: f64, exponent: i64 }` (16 bytes)
/// - Alternates: `{ mantissa: f64, exponent: i32 }` (12 or 16 bytes)
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct BigDouble {
    pub mantissa: f64,
    pub exponent: i64,
}

impl BigDouble {
    pub fn parse(s: &str) -> Result<Self, String> {
        let clean = s.trim();
        let clean = clean.strip_prefix("bigdouble:").unwrap_or(clean).trim();
        let clean = clean.strip_prefix("mantissa:").unwrap_or(clean).trim();

        if clean.contains(',') || (clean.contains(':') && !clean.starts_with("0x")) {
            let parts: Vec<&str> = clean.split([',', ':']).collect();
            if parts.len() == 2 {
                let m = parts[0]
                    .trim()
                    .parse::<f64>()
                    .map_err(|e| format!("Invalid mantissa: {e}"))?;
                let exp = parts[1]
                    .trim()
                    .parse::<i64>()
                    .map_err(|e| format!("Invalid exponent: {e}"))?;
                return Ok(BigDouble {
                    mantissa: m,
                    exponent: exp,
                });
            }
        }

        if let Ok(v) = clean.parse::<f64>() {
            if !v.is_finite() {
                return Err(format!("Non-finite BigDouble value '{s}'"));
            }
            if v == 0.0 {
                return Ok(BigDouble {
                    mantissa: 0.0,
                    exponent: 0,
                });
            }
            let exp = v.abs().log10().floor() as i64;
            let mantissa = v / 10f64.powi(exp as i32);
            return Ok(BigDouble {
                mantissa,
                exponent: exp,
            });
        }

        Err(format!(
            "Invalid scientific / BigDouble format '{s}'. Use '1.5e6' or '1.5,6'"
        ))
    }
}

/// Target item for heterogeneous struct/group scanning
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupTargetItem {
    pub value_type: ValueType,
    pub target_bytes: Vec<u8>,
}

/// Parse a group specification string which can contain uniform values (`100;200:512`)
/// or heterogeneous typed values (`f64:1.5; i64:6 : 16`).
pub fn parse_group_spec(
    spec: &str,
    default_vtype: ValueType,
) -> Result<(Vec<GroupTargetItem>, usize), String> {
    let trimmed = spec.trim();
    let Some(last_semi_idx) = trimmed.rfind(';') else {
        return Err("Group spec requires at least two values separated by ';'".into());
    };

    let after_semi = trimmed[last_semi_idx + 1..].trim_start();
    let tail_start = trimmed.len() - after_semi.len();
    let colon_count = after_semi.matches(':').count();

    let mut distance: usize = 512;
    let vals_str = if colon_count > 0
        && let Some((dist_colon_idx, _)) = after_semi.rmatch_indices(':').next()
    {
        let before_dist = after_semi[..dist_colon_idx].trim();
        let maybe_dist = after_semi[dist_colon_idx + 1..].trim();
        if let Ok(dist) = maybe_dist.parse::<usize>()
            && (colon_count >= 2 || ValueType::from_str(before_dist).is_err())
        {
            distance = dist;
            trimmed[..tail_start + dist_colon_idx].trim_end()
        } else {
            trimmed
        }
    } else {
        trimmed
    };

    let raw_items: Vec<&str> = vals_str.split(';').collect();
    if raw_items.len() < 2 {
        return Err("Group spec requires at least two values separated by ';'".into());
    }

    let mut target_items = Vec::with_capacity(raw_items.len());
    for item in raw_items {
        let item = item.trim();
        if item.is_empty() {
            continue;
        }

        if let Some((type_part, val_part)) = item.split_once(':') {
            let vt = ValueType::from_str(type_part)?;
            let b = value_str_to_bytes(val_part.trim(), vt)?;
            target_items.push(GroupTargetItem {
                value_type: vt,
                target_bytes: b,
            });
        } else {
            let b = value_str_to_bytes(item, default_vtype)?;
            target_items.push(GroupTargetItem {
                value_type: default_vtype,
                target_bytes: b,
            });
        }
    }

    if target_items.len() < 2 {
        return Err("Group spec requires at least two valid target elements".into());
    }

    Ok((target_items, distance))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanOperator {
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterEqual,
    LessEqual,
    Update,
    Increased,
    Decreased,
    Changed,
    Unchanged,
    IncreasedBy,
    DecreasedBy,
    Unknown,
}

impl ScanOperator {
    pub fn from_str(s: &str) -> Result<Self, String> {
        let clean = s.trim().to_lowercase();
        if clean == "?" || clean == "unknown" || clean.contains("unknown") {
            return Ok(ScanOperator::Unknown);
        }
        if clean.contains("increased by")
            || clean == "+val"
            || clean == "+x"
            || clean == "increasedby"
        {
            return Ok(ScanOperator::IncreasedBy);
        }
        if clean.contains("decreased by")
            || clean == "-val"
            || clean == "-x"
            || clean == "decreasedby"
        {
            return Ok(ScanOperator::DecreasedBy);
        }
        if clean.contains("increased")
            || clean == "+prev"
            || clean == ">prev"
            || clean == "▲ increased"
        {
            return Ok(ScanOperator::Increased);
        }
        if clean.contains("decreased")
            || clean == "-prev"
            || clean == "<prev"
            || clean == "▼ decreased"
        {
            return Ok(ScanOperator::Decreased);
        }
        if clean.contains("unchanged") || clean == "==prev" || clean == "= unchanged" {
            return Ok(ScanOperator::Unchanged);
        }
        if clean.contains("changed") || clean == "!=prev" || clean == "~ changed" || clean == "~" {
            return Ok(ScanOperator::Changed);
        }

        match clean.as_str() {
            "equal" | "=" | "==" => Ok(ScanOperator::Equal),
            "notequal" | "!=" => Ok(ScanOperator::NotEqual),
            "greater" | ">" => Ok(ScanOperator::Greater),
            "less" | "<" => Ok(ScanOperator::Less),
            "greaterequal" | ">=" => Ok(ScanOperator::GreaterEqual),
            "lessequal" | "<=" => Ok(ScanOperator::LessEqual),
            "update" => Ok(ScanOperator::Update),
            _ => Err(format!("Unsupported scan operator: {s}")),
        }
    }

    #[inline(always)]
    pub fn is_relative(&self) -> bool {
        matches!(
            self,
            ScanOperator::Increased
                | ScanOperator::Decreased
                | ScanOperator::Changed
                | ScanOperator::Unchanged
                | ScanOperator::IncreasedBy
                | ScanOperator::DecreasedBy
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryRegion {
    pub start: u64,
    pub end: u64,
    pub permissions: String,
    #[serde(default)]
    pub offset: u64,
    #[serde(default)]
    pub path: String,
    #[serde(
        default = "default_merged_count",
        skip_serializing_if = "is_single_region"
    )]
    pub merged_count: u32,
}

#[inline]
fn default_merged_count() -> u32 {
    1
}

#[inline]
fn is_single_region(count: &u32) -> bool {
    *count <= 1
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanMatch {
    pub address: u64,
    pub value: String,
    pub region_start: u64,
    pub region_end: u64,
    pub permissions: String,
    pub path: String,
    #[serde(default)]
    pub value_type: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactMatch {
    pub address: u64,
    pub raw_value: u64,
    pub region_idx: u32,
    pub value_type: ValueType,
}

#[derive(Debug, Clone)]
pub struct ScanSession {
    pub regions: Vec<MemoryRegion>,
    pub matches: Vec<CompactMatch>,
    pub active_types: Vec<ValueType>,
}

impl ScanSession {
    pub fn to_scan_matches(&self, max_count: usize) -> Vec<ScanMatch> {
        self.get_page(0, max_count)
    }

    pub fn get_page(&self, offset: usize, limit: usize) -> Vec<ScanMatch> {
        let total = self.matches.len();
        if offset >= total {
            return Vec::new();
        }
        let end = (offset + limit).min(total);
        let mut result = Vec::with_capacity(end - offset);

        for m in &self.matches[offset..end] {
            let region = self.regions.get(m.region_idx as usize);
            let val_bytes = m.raw_value.to_le_bytes();
            let vtype = m.value_type;
            let val_str = bytes_to_value_str(&val_bytes[..vtype.size()], vtype);

            result.push(ScanMatch {
                address: m.address,
                value: val_str,
                region_start: region.map(|r| r.start).unwrap_or(0),
                region_end: region.map(|r| r.end).unwrap_or(0),
                permissions: region.map(|r| r.permissions.clone()).unwrap_or_default(),
                path: region.map(|r| r.path.clone()).unwrap_or_default(),
                value_type: vtype.as_str().to_string(),
            });
        }

        result
    }

    /// Reads live process memory for the requested page window `[offset..offset + limit)`
    /// via batched kernel read without mutating the baseline `raw_value` stored in the session.
    pub fn get_page_live(&self, pid: u32, offset: usize, limit: usize) -> Vec<ScanMatch> {
        let total = self.matches.len();
        if offset >= total {
            return Vec::new();
        }
        let end = (offset + limit).min(total);
        let slice = &self.matches[offset..end];
        let mut result = Vec::with_capacity(slice.len());

        let mut batch_buf = crate::kpm::AlignedHeapBuf::new(0);
        let mut batch_spans: Vec<Option<(usize, usize)>> = Vec::new();
        let batch_ok = if pid > 0 {
            let reqs: Vec<(u64, usize)> = slice
                .iter()
                .map(|m| (m.address, m.value_type.size()))
                .collect();
            crate::kpm::read_batch_into(pid, &reqs, &mut batch_buf, &mut batch_spans).is_ok()
        } else {
            false
        };

        for (i, m) in slice.iter().enumerate() {
            let region = self.regions.get(m.region_idx as usize);
            let vtype = m.value_type;
            let size = vtype.size();
            let mut val_bytes = m.raw_value.to_le_bytes();

            if batch_ok {
                if let Some(Some((off, len))) = batch_spans.get(i).copied()
                    && len == size
                {
                    val_bytes[..size].copy_from_slice(&batch_buf[off..off + size]);
                }
            } else if pid > 0 {
                let _ = crate::kpm::read_memory(pid, m.address, &mut val_bytes[..size]);
            }

            let val_str = bytes_to_value_str(&val_bytes[..size], vtype);

            result.push(ScanMatch {
                address: m.address,
                value: val_str,
                region_start: region.map(|r| r.start).unwrap_or(0),
                region_end: region.map(|r| r.end).unwrap_or(0),
                permissions: region.map(|r| r.permissions.clone()).unwrap_or_default(),
                path: region.map(|r| r.path.clone()).unwrap_or_default(),
                value_type: vtype.as_str().to_string(),
            });
        }

        result
    }
}

/// Binary serializer for MemoryRegion lists:
/// [4 bytes: count (u32 LE)]
/// For each region:
///   - start: u64 LE (8 bytes)
///   - end: u64 LE (8 bytes)
///   - offset: u64 LE (8 bytes)
///   - merged_count: u32 LE (4 bytes)
///   - permissions: 4 bytes ASCII
///   - path_len: u16 LE (2 bytes)
///   - path: UTF-8 bytes (path_len bytes)
pub fn encode_regions_binary(regions: &[MemoryRegion]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(4 + regions.len() * 40);
    let count = u32::try_from(regions.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&count.to_le_bytes());
    for r in regions {
        buf.extend_from_slice(&r.start.to_le_bytes());
        buf.extend_from_slice(&r.end.to_le_bytes());
        buf.extend_from_slice(&r.offset.to_le_bytes());
        buf.extend_from_slice(&r.merged_count.to_le_bytes());
        let mut perm_bytes = [b' '; 4];
        let p_bytes = r.permissions.as_bytes();
        let copy_len = p_bytes.len().min(4);
        perm_bytes[..copy_len].copy_from_slice(&p_bytes[..copy_len]);
        buf.extend_from_slice(&perm_bytes);
        let path_bytes = r.path.as_bytes();
        let path_len = path_bytes.len().min(u16::MAX as usize) as u16;
        buf.extend_from_slice(&path_len.to_le_bytes());
        buf.extend_from_slice(&path_bytes[..path_len as usize]);
    }
    buf
}

/// Binary serializer for a page of ScanMatches:
/// [4 bytes: total_count_in_session (u32 LE)]
/// [4 bytes: page_offset (u32 LE)]
/// [4 bytes: page_items_count (u32 LE)]
/// For each match:
///   - address: u64 LE (8 bytes)
///   - region_start: u64 LE (8 bytes)
///   - region_end: u64 LE (8 bytes)
///   - value_type: u8 (1 byte: 0=byte, 1=short, 2=int, 3=long, 4=float, 5=double, 6=float16)
///   - permissions: 4 bytes ASCII
///   - value_len: u8 (1 byte)
///   - value: UTF-8 bytes
///   - path_len: u16 LE (2 bytes)
///   - path: UTF-8 bytes
pub fn encode_matches_page_binary(
    total_count: usize,
    offset: usize,
    matches: &[ScanMatch],
) -> Vec<u8> {
    let mut buf = Vec::with_capacity(12 + matches.len() * 48);
    let total_u32 = u32::try_from(total_count).unwrap_or(u32::MAX);
    let offset_u32 = u32::try_from(offset).unwrap_or(u32::MAX);
    let len_u32 = u32::try_from(matches.len()).unwrap_or(u32::MAX);
    buf.extend_from_slice(&total_u32.to_le_bytes());
    buf.extend_from_slice(&offset_u32.to_le_bytes());
    buf.extend_from_slice(&len_u32.to_le_bytes());
    for m in matches {
        buf.extend_from_slice(&m.address.to_le_bytes());
        buf.extend_from_slice(&m.region_start.to_le_bytes());
        buf.extend_from_slice(&m.region_end.to_le_bytes());
        let vt_code: u8 = match m.value_type.as_str() {
            "byte" => 0,
            "short" => 1,
            "int" => 2,
            "long" => 3,
            "float" => 4,
            "double" => 5,
            "float16" => 6,
            _ => 2,
        };
        buf.push(vt_code);
        let mut perm_bytes = [b' '; 4];
        let p_bytes = m.permissions.as_bytes();
        let copy_len = p_bytes.len().min(4);
        perm_bytes[..copy_len].copy_from_slice(&p_bytes[..copy_len]);
        buf.extend_from_slice(&perm_bytes);

        let val_bytes = m.value.as_bytes();
        let val_len = val_bytes.len().min(255) as u8;
        buf.push(val_len);
        buf.extend_from_slice(&val_bytes[..val_len as usize]);

        let path_bytes = m.path.as_bytes();
        let path_len = path_bytes.len().min(u16::MAX as usize) as u16;
        buf.extend_from_slice(&path_len.to_le_bytes());
        buf.extend_from_slice(&path_bytes[..path_len as usize]);
    }
    buf
}

pub fn parse_int_flexible<T>(value: &str) -> Result<T, String>
where
    T: TryFrom<i64> + TryFrom<u64>,
    <T as TryFrom<i64>>::Error: std::fmt::Display,
    <T as TryFrom<u64>>::Error: std::fmt::Display,
{
    let s = value.trim();
    if s.is_empty() {
        return Err("Empty input string".into());
    }

    if let Some(hex_str) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        let unsigned =
            u64::from_str_radix(hex_str, 16).map_err(|e| format!("Invalid hex '{s}': {e}"))?;
        T::try_from(unsigned)
            .or_else(|_| T::try_from(unsigned as i64))
            .map_err(|e| format!("Hex '{s}' out of range: {e}"))
    } else if let Some(hex_str) = s.strip_prefix("-0x").or_else(|| s.strip_prefix("-0X")) {
        let unsigned =
            u64::from_str_radix(hex_str, 16).map_err(|e| format!("Invalid hex '{s}': {e}"))?;
        let signed = if unsigned == 0x8000_0000_0000_0000 {
            i64::MIN
        } else if unsigned < 0x8000_0000_0000_0000 {
            -(unsigned as i64)
        } else {
            return Err(format!(
                "Hex '{s}' out of range: magnitude exceeds 64-bit signed integer"
            ));
        };
        T::try_from(signed).map_err(|e| format!("Hex '{s}' out of range: {e}"))
    } else {
        match s.parse::<i64>() {
            Ok(signed) => T::try_from(signed).map_err(|e| format!("Value '{s}' out of range: {e}")),
            Err(_) => match s.parse::<u64>() {
                Ok(unsigned) => {
                    T::try_from(unsigned).map_err(|e| format!("Value '{s}' out of range: {e}"))
                }
                Err(e) => Err(format!("Invalid integer '{s}': {e}")),
            },
        }
    }
}

pub fn value_str_to_bytes(value: &str, vtype: ValueType) -> Result<Vec<u8>, String> {
    let s = value.trim();
    match vtype {
        ValueType::Byte => {
            if let Ok(v) = parse_int_flexible::<i8>(s) {
                Ok(v.to_le_bytes().to_vec())
            } else if let Ok(u) = parse_int_flexible::<u8>(s) {
                Ok(vec![u])
            } else {
                Err(format!("Invalid byte '{s}' (range: -128..=127 or 0..=255)"))
            }
        }
        ValueType::Short => {
            if let Ok(v) = parse_int_flexible::<i16>(s) {
                Ok(v.to_le_bytes().to_vec())
            } else if let Ok(u) = parse_int_flexible::<u16>(s) {
                Ok(u.to_le_bytes().to_vec())
            } else {
                Err(format!(
                    "Invalid short '{s}' (range: -32768..=32767 or 0..=65535)"
                ))
            }
        }
        ValueType::Int => {
            if let Ok(v) = parse_int_flexible::<i32>(s) {
                Ok(v.to_le_bytes().to_vec())
            } else if let Ok(u) = parse_int_flexible::<u32>(s) {
                Ok(u.to_le_bytes().to_vec())
            } else {
                Err(format!(
                    "Invalid int '{s}' (must fit in 32-bit signed or unsigned)"
                ))
            }
        }
        ValueType::Long => {
            if let Ok(v) = parse_int_flexible::<i64>(s) {
                Ok(v.to_le_bytes().to_vec())
            } else if let Ok(u) = parse_int_flexible::<u64>(s) {
                Ok(u.to_le_bytes().to_vec())
            } else {
                Err(format!(
                    "Invalid long '{s}' (must fit in 64-bit signed or unsigned)"
                ))
            }
        }
        ValueType::Float16 => {
            if s.starts_with("0x") || s.starts_with("0X") {
                let u: u16 = parse_int_flexible(s)?;
                Ok(u.to_le_bytes().to_vec())
            } else {
                let v = s
                    .parse::<f32>()
                    .map_err(|e| format!("Invalid float16 '{s}': {e}"))?;
                let h = f32_to_f16(v);
                Ok(h.to_le_bytes().to_vec())
            }
        }
        ValueType::Float => {
            if s.starts_with("0x") || s.starts_with("0X") {
                let u: u32 = parse_int_flexible(s)?;
                Ok(u.to_le_bytes().to_vec())
            } else {
                let v = s
                    .parse::<f32>()
                    .map_err(|e| format!("Invalid float '{s}': {e}"))?;
                Ok(v.to_le_bytes().to_vec())
            }
        }
        ValueType::Double => {
            if s.starts_with("0x") || s.starts_with("0X") {
                let u: u64 = parse_int_flexible(s)?;
                Ok(u.to_le_bytes().to_vec())
            } else {
                let v = s
                    .parse::<f64>()
                    .map_err(|e| format!("Invalid double '{s}': {e}"))?;
                Ok(v.to_le_bytes().to_vec())
            }
        }
    }
}

#[inline(always)]
pub(crate) fn read_le_i16(bytes: &[u8]) -> Option<i16> {
    bytes.first_chunk::<2>().copied().map(i16::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_u16(bytes: &[u8]) -> Option<u16> {
    bytes.first_chunk::<2>().copied().map(u16::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_i32(bytes: &[u8]) -> Option<i32> {
    bytes.first_chunk::<4>().copied().map(i32::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_u32(bytes: &[u8]) -> Option<u32> {
    bytes.first_chunk::<4>().copied().map(u32::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_i64(bytes: &[u8]) -> Option<i64> {
    bytes.first_chunk::<8>().copied().map(i64::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_u64(bytes: &[u8]) -> Option<u64> {
    bytes.first_chunk::<8>().copied().map(u64::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_f32(bytes: &[u8]) -> Option<f32> {
    bytes.first_chunk::<4>().copied().map(f32::from_le_bytes)
}

#[inline(always)]
pub(crate) fn read_le_f64(bytes: &[u8]) -> Option<f64> {
    bytes.first_chunk::<8>().copied().map(f64::from_le_bytes)
}

#[inline]
pub fn bytes_to_value_str(bytes: &[u8], vtype: ValueType) -> String {
    match vtype {
        ValueType::Byte => bytes
            .first()
            .map(|&b| (b as i8).to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Short => read_le_i16(bytes)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Int => read_le_i32(bytes)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Long => read_le_i64(bytes)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Float16 => read_le_u16(bytes)
            .map(|u| f16_to_f32(u).to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Float => read_le_f32(bytes)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string()),
        ValueType::Double => read_le_f64(bytes)
            .map(|v| v.to_string())
            .unwrap_or_else(|| "0".to_string()),
    }
}

#[inline(always)]
pub fn bytes_to_raw_u64(bytes: &[u8], vtype: ValueType) -> u64 {
    match vtype {
        ValueType::Byte => bytes.first().copied().unwrap_or(0) as u64,
        ValueType::Short | ValueType::Float16 => read_le_u16(bytes).unwrap_or(0) as u64,
        ValueType::Int | ValueType::Float => read_le_u32(bytes).unwrap_or(0) as u64,
        ValueType::Long | ValueType::Double => read_le_u64(bytes).unwrap_or(0),
    }
}

#[inline(always)]
pub fn compare_values(current: &[u8], target: &[u8], vtype: ValueType, op: ScanOperator) -> bool {
    if op == ScanOperator::Update {
        return current.len() >= vtype.size();
    }
    match vtype {
        ValueType::Byte => {
            let (Some(&c_raw), Some(&t_raw)) = (current.first(), target.first()) else {
                return false;
            };
            let (c, t) = (c_raw as i8, t_raw as i8);
            match op {
                ScanOperator::Equal => c == t,
                ScanOperator::NotEqual => c != t,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Short => {
            let (Some(c), Some(t)) = (read_le_i16(current), read_le_i16(target)) else {
                return false;
            };
            match op {
                ScanOperator::Equal => c == t,
                ScanOperator::NotEqual => c != t,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Int => {
            let (Some(c), Some(t)) = (read_le_i32(current), read_le_i32(target)) else {
                return false;
            };
            match op {
                ScanOperator::Equal => c == t,
                ScanOperator::NotEqual => c != t,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Long => {
            let (Some(c), Some(t)) = (read_le_i64(current), read_le_i64(target)) else {
                return false;
            };
            match op {
                ScanOperator::Equal => c == t,
                ScanOperator::NotEqual => c != t,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Float16 => {
            let (Some(cu), Some(tu)) = (read_le_u16(current), read_le_u16(target)) else {
                return false;
            };
            let (c, t) = (f16_to_f32(cu), f16_to_f32(tu));
            let is_eq = cu == tu || (!c.is_nan() && !t.is_nan() && (c - t).abs() < 1e-4);
            match op {
                ScanOperator::Equal => is_eq,
                ScanOperator::NotEqual => !is_eq,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Float => {
            let (Some(c), Some(t)) = (read_le_f32(current), read_le_f32(target)) else {
                return false;
            };
            let is_eq =
                c.to_bits() == t.to_bits() || (!c.is_nan() && !t.is_nan() && (c - t).abs() < 1e-5);
            match op {
                ScanOperator::Equal => is_eq,
                ScanOperator::NotEqual => !is_eq,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
        ValueType::Double => {
            let (Some(c), Some(t)) = (read_le_f64(current), read_le_f64(target)) else {
                return false;
            };
            let is_eq =
                c.to_bits() == t.to_bits() || (!c.is_nan() && !t.is_nan() && (c - t).abs() < 1e-9);
            match op {
                ScanOperator::Equal => is_eq,
                ScanOperator::NotEqual => !is_eq,
                ScanOperator::Greater => c > t,
                ScanOperator::Less => c < t,
                ScanOperator::GreaterEqual => c >= t,
                ScanOperator::LessEqual => c <= t,
                _ => false,
            }
        }
    }
}

#[inline(always)]
pub fn compare_relative_values(
    current: &[u8],
    prev_raw: u64,
    target: &[u8],
    vtype: ValueType,
    op: ScanOperator,
) -> bool {
    let prev_bytes = prev_raw.to_le_bytes();

    match vtype {
        ValueType::Byte => {
            let Some(&c_raw) = current.first() else {
                return false;
            };
            let c = c_raw as i8;
            let p = prev_bytes[0] as i8;
            let delta = target.first().copied().unwrap_or(0) as i8;
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c != p,
                ScanOperator::Unchanged => c == p,
                ScanOperator::IncreasedBy => c == p.wrapping_add(delta),
                ScanOperator::DecreasedBy => c == p.wrapping_sub(delta),
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Short => {
            let Some(c) = read_le_i16(current) else {
                return false;
            };
            let p = i16::from_le_bytes([prev_bytes[0], prev_bytes[1]]);
            let delta = read_le_i16(target).unwrap_or(0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c != p,
                ScanOperator::Unchanged => c == p,
                ScanOperator::IncreasedBy => c == p.wrapping_add(delta),
                ScanOperator::DecreasedBy => c == p.wrapping_sub(delta),
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Int => {
            let Some(c) = read_le_i32(current) else {
                return false;
            };
            let p =
                i32::from_le_bytes([prev_bytes[0], prev_bytes[1], prev_bytes[2], prev_bytes[3]]);
            let delta = read_le_i32(target).unwrap_or(0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c != p,
                ScanOperator::Unchanged => c == p,
                ScanOperator::IncreasedBy => c == p.wrapping_add(delta),
                ScanOperator::DecreasedBy => c == p.wrapping_sub(delta),
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Long => {
            let Some(c) = read_le_i64(current) else {
                return false;
            };
            let p = i64::from_le_bytes(prev_bytes);
            let delta = read_le_i64(target).unwrap_or(0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c != p,
                ScanOperator::Unchanged => c == p,
                ScanOperator::IncreasedBy => c == p.wrapping_add(delta),
                ScanOperator::DecreasedBy => c == p.wrapping_sub(delta),
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Float16 => {
            let Some(cu) = read_le_u16(current) else {
                return false;
            };
            let pu = u16::from_le_bytes([prev_bytes[0], prev_bytes[1]]);
            let c = f16_to_f32(cu);
            let p = f16_to_f32(pu);
            let delta = read_le_u16(target).map(f16_to_f32).unwrap_or(0.0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => cu != pu,
                ScanOperator::Unchanged => cu == pu,
                ScanOperator::IncreasedBy => (c - (p + delta)).abs() < 1e-3,
                ScanOperator::DecreasedBy => (c - (p - delta)).abs() < 1e-3,
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Float => {
            let Some(c) = read_le_f32(current) else {
                return false;
            };
            let p =
                f32::from_le_bytes([prev_bytes[0], prev_bytes[1], prev_bytes[2], prev_bytes[3]]);
            let delta = read_le_f32(target).unwrap_or(0.0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c.to_bits() != p.to_bits(),
                ScanOperator::Unchanged => c.to_bits() == p.to_bits(),
                ScanOperator::IncreasedBy => (c - (p + delta)).abs() < 1e-5,
                ScanOperator::DecreasedBy => (c - (p - delta)).abs() < 1e-5,
                _ => compare_values(current, target, vtype, op),
            }
        }
        ValueType::Double => {
            let Some(c) = read_le_f64(current) else {
                return false;
            };
            let p = f64::from_le_bytes(prev_bytes);
            let delta = read_le_f64(target).unwrap_or(0.0);
            match op {
                ScanOperator::Increased => c > p,
                ScanOperator::Decreased => c < p,
                ScanOperator::Changed => c.to_bits() != p.to_bits(),
                ScanOperator::Unchanged => c.to_bits() == p.to_bits(),
                ScanOperator::IncreasedBy => (c - (p + delta)).abs() < 1e-9,
                ScanOperator::DecreasedBy => (c - (p - delta)).abs() < 1e-9,
                _ => compare_values(current, target, vtype, op),
            }
        }
    }
}

#[inline(always)]
pub fn value_in_range(current: &[u8], min: &[u8], max: &[u8], vtype: ValueType) -> bool {
    match vtype {
        ValueType::Byte => {
            let (Some(&c), Some(&mn), Some(&mx)) = (current.first(), min.first(), max.first())
            else {
                return false;
            };
            let (c, mn, mx) = (c as i8, mn as i8, mx as i8);
            c >= mn && c <= mx
        }
        ValueType::Short => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_i16(current), read_le_i16(min), read_le_i16(max))
            else {
                return false;
            };
            c >= mn && c <= mx
        }
        ValueType::Int => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_i32(current), read_le_i32(min), read_le_i32(max))
            else {
                return false;
            };
            c >= mn && c <= mx
        }
        ValueType::Long => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_i64(current), read_le_i64(min), read_le_i64(max))
            else {
                return false;
            };
            c >= mn && c <= mx
        }
        ValueType::Float16 => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_u16(current), read_le_u16(min), read_le_u16(max))
            else {
                return false;
            };
            let (c, mn, mx) = (f16_to_f32(c), f16_to_f32(mn), f16_to_f32(mx));
            c >= mn && c <= mx
        }
        ValueType::Float => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_f32(current), read_le_f32(min), read_le_f32(max))
            else {
                return false;
            };
            c >= mn && c <= mx
        }
        ValueType::Double => {
            let (Some(c), Some(mn), Some(mx)) =
                (read_le_f64(current), read_le_f64(min), read_le_f64(max))
            else {
                return false;
            };
            c >= mn && c <= mx
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn test_value_types_parsing_and_sizes() {
        assert_eq!(ValueType::from_str("byte").unwrap(), ValueType::Byte);
        assert_eq!(ValueType::from_str("short").unwrap(), ValueType::Short);
        assert_eq!(ValueType::from_str("int").unwrap(), ValueType::Int);
        assert_eq!(ValueType::from_str("long").unwrap(), ValueType::Long);
        assert_eq!(ValueType::from_str("float").unwrap(), ValueType::Float);
        assert_eq!(ValueType::from_str("double").unwrap(), ValueType::Double);
        assert_eq!(ValueType::from_str("float16").unwrap(), ValueType::Float16);
        assert_eq!(ValueType::from_str("f16").unwrap(), ValueType::Float16);
        assert_eq!(ValueType::from_str("half").unwrap(), ValueType::Float16);

        assert_eq!(ValueType::Byte.size(), 1);
        assert_eq!(ValueType::Short.size(), 2);
        assert_eq!(ValueType::Float16.size(), 2);
        assert_eq!(ValueType::Int.size(), 4);
        assert_eq!(ValueType::Float.size(), 4);
        assert_eq!(ValueType::Long.size(), 8);
        assert_eq!(ValueType::Double.size(), 8);
    }

    #[test]
    fn test_float16_conversions() {
        // 0.0
        let h0 = f32_to_f16(0.0);
        assert_eq!(f16_to_f32(h0), 0.0);

        // 1.0
        let h1 = f32_to_f16(1.0);
        assert_eq!(f16_to_f32(h1), 1.0);

        // -1.0
        let hm1 = f32_to_f16(-1.0);
        assert_eq!(f16_to_f32(hm1), -1.0);

        // 0.5
        let hhalf = f32_to_f16(0.5);
        assert_eq!(f16_to_f32(hhalf), 0.5);

        // 123.5
        let h123 = f32_to_f16(123.5);
        assert!((f16_to_f32(h123) - 123.5).abs() < 0.1);
    }

    #[test]
    fn test_obscured_types_parsing() {
        assert_eq!(
            ObscuredType::from_str("obscured_int").unwrap(),
            ObscuredType::ObscuredInt
        );
        assert_eq!(
            ObscuredType::from_str("obscured_float").unwrap(),
            ObscuredType::ObscuredFloat
        );
        assert_eq!(
            ObscuredType::from_str("obscured_double").unwrap(),
            ObscuredType::ObscuredDouble
        );
        assert_eq!(
            ObscuredType::from_str("obscured_long").unwrap(),
            ObscuredType::ObscuredLong
        );

        assert_eq!(ObscuredType::ObscuredInt.size(), 8);
        assert_eq!(ObscuredType::ObscuredFloat.size(), 8);
        assert_eq!(ObscuredType::ObscuredDouble.size(), 16);
        assert_eq!(ObscuredType::ObscuredLong.size(), 16);
    }

    #[test]
    fn test_big_double_parsing() {
        let bd1 = BigDouble::parse("1.5e6").unwrap();
        assert_eq!(bd1.exponent, 6);
        assert!((bd1.mantissa - 1.5).abs() < 1e-5);

        let bd2 = BigDouble::parse("1.5,12").unwrap();
        assert_eq!(bd2.exponent, 12);
        assert!((bd2.mantissa - 1.5).abs() < 1e-5);

        let bd3 = BigDouble::parse("bigdouble:2.75:20").unwrap();
        assert_eq!(bd3.exponent, 20);
        assert!((bd3.mantissa - 2.75).abs() < 1e-5);
    }

    #[test]
    fn test_group_spec_parsing() {
        let (items, dist) = parse_group_spec("f64:1.5; i64:6 : 16", ValueType::Int).unwrap();
        assert_eq!(dist, 16);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].value_type, ValueType::Double);
        assert_eq!(items[1].value_type, ValueType::Long);

        let (items_simple, dist_simple) =
            parse_group_spec("100; 200; 300", ValueType::Int).unwrap();
        assert_eq!(dist_simple, 512);
        assert_eq!(items_simple.len(), 3);
        assert_eq!(items_simple[0].value_type, ValueType::Int);
    }

    #[test]
    fn test_hex_value_parsing() {
        let b = value_str_to_bytes("0xFF", ValueType::Byte).unwrap();
        assert_eq!(b, vec![255]);

        let s = value_str_to_bytes("0x1234", ValueType::Short).unwrap();
        assert_eq!(s, 0x1234i16.to_le_bytes().to_vec());

        let i = value_str_to_bytes("0xDEADBEEF", ValueType::Int).unwrap();
        assert_eq!(i, 0xDEADBEEFu32.to_le_bytes().to_vec());
    }

    #[test]
    fn test_relative_comparisons() {
        let prev = 100i32 as u64;
        let current_increased = 105i32.to_le_bytes();
        let current_decreased = 95i32.to_le_bytes();
        let current_same = 100i32.to_le_bytes();

        assert!(compare_relative_values(
            &current_increased,
            prev,
            &[],
            ValueType::Int,
            ScanOperator::Increased
        ));
        assert!(!compare_relative_values(
            &current_decreased,
            prev,
            &[],
            ValueType::Int,
            ScanOperator::Increased
        ));

        assert!(compare_relative_values(
            &current_decreased,
            prev,
            &[],
            ValueType::Int,
            ScanOperator::Decreased
        ));
        assert!(compare_relative_values(
            &current_same,
            prev,
            &[],
            ValueType::Int,
            ScanOperator::Unchanged
        ));
        assert!(compare_relative_values(
            &current_increased,
            prev,
            &[],
            ValueType::Int,
            ScanOperator::Changed
        ));

        let delta = 5i32.to_le_bytes();
        assert!(compare_relative_values(
            &current_increased,
            prev,
            &delta,
            ValueType::Int,
            ScanOperator::IncreasedBy
        ));
        assert!(compare_relative_values(
            &current_decreased,
            prev,
            &delta,
            ValueType::Int,
            ScanOperator::DecreasedBy
        ));
    }

    #[test]
    fn test_range_comparisons() {
        let min = 10i32.to_le_bytes();
        let max = 20i32.to_le_bytes();
        assert!(value_in_range(
            &15i32.to_le_bytes(),
            &min,
            &max,
            ValueType::Int
        ));
        assert!(value_in_range(
            &10i32.to_le_bytes(),
            &min,
            &max,
            ValueType::Int
        ));
        assert!(value_in_range(
            &20i32.to_le_bytes(),
            &min,
            &max,
            ValueType::Int
        ));
        assert!(!value_in_range(
            &9i32.to_le_bytes(),
            &min,
            &max,
            ValueType::Int
        ));
    }

    #[test]
    fn test_decimal_unsigned_value_parsing() {
        let b = value_str_to_bytes("200", ValueType::Byte).unwrap();
        assert_eq!(b, vec![200]);

        let s = value_str_to_bytes("40000", ValueType::Short).unwrap();
        assert_eq!(s, 40000u16.to_le_bytes().to_vec());

        let i = value_str_to_bytes("3000000000", ValueType::Int).unwrap();
        assert_eq!(i, 3000000000u32.to_le_bytes().to_vec());

        let signed_b = value_str_to_bytes("-50", ValueType::Byte).unwrap();
        assert_eq!(signed_b, (-50i8 as u8).to_le_bytes().to_vec());

        let neg_hex_b = value_str_to_bytes("-0x80", ValueType::Byte).unwrap();
        assert_eq!(neg_hex_b, (-128i8 as u8).to_le_bytes().to_vec());

        let neg_hex_min = value_str_to_bytes("-0x8000000000000000", ValueType::Long).unwrap();
        assert_eq!(neg_hex_min, i64::MIN.to_le_bytes().to_vec());
    }

    #[test]
    fn test_nan_comparison_consistency() {
        let nan_bytes = f32::NAN.to_le_bytes();
        let zero_bytes = 0.0f32.to_le_bytes();

        let eq = compare_values(
            &nan_bytes,
            &zero_bytes,
            ValueType::Float,
            ScanOperator::Equal,
        );
        let ne = compare_values(
            &nan_bytes,
            &zero_bytes,
            ValueType::Float,
            ScanOperator::NotEqual,
        );

        assert!(!eq);
        assert!(ne);

        let double_nan = f64::NAN.to_le_bytes();
        let double_zero = 0.0f64.to_le_bytes();

        let d_eq = compare_values(
            &double_nan,
            &double_zero,
            ValueType::Double,
            ScanOperator::Equal,
        );
        let d_ne = compare_values(
            &double_nan,
            &double_zero,
            ValueType::Double,
            ScanOperator::NotEqual,
        );

        assert!(!d_eq);
        assert!(d_ne);
    }

    #[test]
    fn test_scan_operator_parsing_english_only() {
        assert_eq!(
            ScanOperator::from_str("equal").unwrap(),
            ScanOperator::Equal
        );
        assert_eq!(
            ScanOperator::from_str("==prev").unwrap(),
            ScanOperator::Unchanged
        );
        assert_eq!(
            ScanOperator::from_str("= unchanged").unwrap(),
            ScanOperator::Unchanged
        );
        assert_eq!(
            ScanOperator::from_str("unchanged").unwrap(),
            ScanOperator::Unchanged
        );
        assert_eq!(
            ScanOperator::from_str("changed").unwrap(),
            ScanOperator::Changed
        );
        assert_eq!(
            ScanOperator::from_str("!=prev").unwrap(),
            ScanOperator::Changed
        );
        assert_eq!(
            ScanOperator::from_str("unknown").unwrap(),
            ScanOperator::Unknown
        );
        assert!(ScanOperator::from_str("grater").is_err());
    }

    #[test]
    fn test_group_spec_typed_without_distance() {
        let (items, dist) = parse_group_spec("f64:1.5; i64:6", ValueType::Int).unwrap();
        assert_eq!(dist, 512);
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].value_type, ValueType::Double);
        assert_eq!(items[1].value_type, ValueType::Long);

        let (items_uni, dist_uni) = parse_group_spec("100;200:256", ValueType::Int).unwrap();
        assert_eq!(dist_uni, 256);
        assert_eq!(items_uni.len(), 2);
        assert_eq!(items_uni[0].value_type, ValueType::Int);
        assert_eq!(items_uni[1].value_type, ValueType::Int);

        let (items_no_dist, dist_default) = parse_group_spec("100;200", ValueType::Int).unwrap();
        assert_eq!(dist_default, 512);
        assert_eq!(items_no_dist.len(), 2);
    }

    #[test]
    fn test_big_double_rejects_non_finite() {
        assert!(BigDouble::parse("NaN").is_err());
        assert!(BigDouble::parse("inf").is_err());
        assert!(BigDouble::parse("-inf").is_err());
    }

    #[test]
    fn test_f32_to_f16_round_to_nearest_even() {
        // 0.1f32 rounds to 0x2E66 in IEEE 754 binary16 (truncation gave 0x2E65)
        assert_eq!(f32_to_f16(0.1), 0x2E66);
        assert_eq!(f32_to_f16(1.0 + 1.0 / 2048.0), 0x3C00); // exact tie rounds to even
        assert_eq!(f32_to_f16(1.0 + 3.0 / 2048.0), 0x3C02); // exact tie rounds to even
        assert_eq!(f32_to_f16(65504.0), 0x7BFF); // max finite f16
        assert_eq!(f32_to_f16(65520.0), 0x7C00); // overflows to +inf
    }

    #[test]
    fn test_scan_session_get_page_live_fallback() {
        let session = ScanSession {
            regions: vec![MemoryRegion {
                start: 0x1000,
                end: 0x2000,
                permissions: "rw-p".to_string(),
                offset: 0,
                path: "[heap]".to_string(),
                merged_count: 1,
            }],
            matches: vec![
                CompactMatch {
                    address: 0x1000,
                    raw_value: 256,
                    region_idx: 0,
                    value_type: ValueType::Int,
                },
                CompactMatch {
                    address: 0x1004,
                    raw_value: 512,
                    region_idx: 0,
                    value_type: ValueType::Int,
                },
            ],
            active_types: vec![ValueType::Int],
        };

        let page = session.get_page_live(0, 0, 10);
        assert_eq!(page.len(), 2);
        assert_eq!(page[0].address, 0x1000);
        assert_eq!(page[0].value, "256");
        assert_eq!(page[1].address, 0x1004);
        assert_eq!(page[1].value, "512");
    }
}
