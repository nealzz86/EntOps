//! 注册表读写（winreg）。支持配置里出现的 HKLM/HKCU/HKU/HKCR 路径形式。

use serde_json::Value as Json;
use winreg::enums::*;
use winreg::{RegKey, RegValue};

pub fn split_path(path: &str) -> Option<(winreg::HKEY, String)> {
    let p = path.trim();
    let p = p.strip_prefix("Registry::").unwrap_or(p);
    let p = p.strip_prefix("registry::").unwrap_or(p);
    let mut parts = p.splitn(2, ':');
    let head = parts.next()?.trim().to_ascii_uppercase();
    let rest = parts.next().unwrap_or("").trim_start_matches(['\\', '/']).to_string();
    let root = match head.as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        "HKU" | "HKEY_USERS" => HKEY_USERS,
        "HKCR" | "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
        "HKCC" | "HKEY_CURRENT_CONFIG" => HKEY_CURRENT_CONFIG,
        _ => {
            // 没有冒号时直接看整串是否匹配根名称
            let whole = p.to_ascii_uppercase();
            match whole.as_str() {
                "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
                "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
                "HKEY_USERS" => HKEY_USERS,
                "HKEY_CLASSES_ROOT" => HKEY_CLASSES_ROOT,
                _ => return None,
            }
        }
    };
    Some((root, rest))
}

pub const REMOVE_ENTRY: &str = "<RemoveEntry>";

fn json_to_string(v: &Json) -> String {
    match v {
        Json::String(s) => s.clone(),
        Json::Number(n) => n.to_string(),
        Json::Bool(b) => {
            if *b {
                "1".into()
            } else {
                "0".into()
            }
        }
        Json::Null => String::new(),
        other => other.to_string(),
    }
}

pub fn parse_dword(s: &str) -> Option<u32> {
    let t = s.trim();
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Ok(v) = t.parse::<i64>() {
        return Some(v as u32);
    }
    if t.eq_ignore_ascii_case("true") {
        return Some(1);
    }
    if t.eq_ignore_ascii_case("false") {
        return Some(0);
    }
    None
}

fn encode_utf16z(s: &str) -> Vec<u8> {
    let mut w: Vec<u16> = s.encode_utf16().collect();
    w.push(0);
    w.iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn encode_multiz(items: &[String]) -> Vec<u8> {
    let mut w: Vec<u16> = Vec::new();
    for it in items {
        w.extend(it.encode_utf16());
        w.push(0);
    }
    w.push(0);
    w.iter().flat_map(|u| u.to_le_bytes()).collect()
}

fn build_reg_value(kind: &str, raw: &str) -> Result<RegValue, String> {
    let k = kind.to_ascii_lowercase();
    match k.as_str() {
        "dword" | "reg_dword" => {
            let n = parse_dword(raw).ok_or_else(|| format!("无法把 {raw:?} 解析为 DWord"))?;
            Ok(RegValue { bytes: n.to_le_bytes().to_vec(), vtype: REG_DWORD })
        }
        "qword" | "reg_qword" => {
            let t = raw.trim();
            let n = if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
                u64::from_str_radix(hex, 16).ok()
            } else {
                t.parse::<i64>().ok().map(|v| v as u64)
            }
            .ok_or_else(|| format!("无法把 {raw:?} 解析为 QWord"))?;
            Ok(RegValue { bytes: n.to_le_bytes().to_vec(), vtype: REG_QWORD })
        }
        "string" | "reg_sz" => Ok(RegValue { bytes: encode_utf16z(raw), vtype: REG_SZ }),
        "expandstring" | "reg_expand_sz" => {
            Ok(RegValue { bytes: encode_utf16z(raw), vtype: REG_EXPAND_SZ })
        }
        "multistring" | "reg_multi_sz" => {
            let items: Vec<String> = raw.split('|').map(|s| s.to_string()).collect();
            Ok(RegValue { bytes: encode_multiz(&items), vtype: REG_MULTI_SZ })
        }
        "binary" | "reg_binary" => {
            let bytes: Vec<u8> = raw
                .split(',')
                .filter_map(|x| x.trim().trim_start_matches("0x").parse::<u8>().ok())
                .collect();
            Ok(RegValue { bytes, vtype: REG_BINARY })
        }
        other => Err(format!("不支持的注册表值类型：{other}")),
    }
}

/// 按 Set-ItemProperty 语义写入一个值；raw == "<RemoveEntry>" 时删除该值。
pub fn set_value(path: &str, name: &str, kind: &str, raw: &str) -> Result<(), String> {
    let (root, sub) = split_path(path).ok_or_else(|| format!("无法解析注册表路径：{path}"))?;
    if raw == REMOVE_ENTRY {
        let key = RegKey::predef(root)
            .open_subkey_with_flags(&sub, KEY_SET_VALUE)
            .map_err(|e| format!("打开 {path} 失败：{e}"))?;
        match key.delete_value(name) {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(format!("删除 {path}\\{name} 失败：{e}")),
        }
    }
    let value = build_reg_value(kind, raw)?;
    let (key, _) = RegKey::predef(root)
        .create_subkey_with_flags(&sub, KEY_READ | KEY_WRITE)
        .map_err(|e| format!("创建或打开 {path} 失败：{e}"))?;
    key.set_raw_value(name, &value)
        .map_err(|e| format!("写入 {path}\\{name} 失败：{e}"))
}

pub fn set_json_value(path: &str, name: &str, kind: &str, v: &Json) -> Result<(), String> {
    set_value(path, name, kind, &json_to_string(v))
}

pub fn delete_value(path: &str, name: &str) -> Result<(), String> {
    let (root, sub) = split_path(path).ok_or_else(|| format!("无法解析注册表路径：{path}"))?;
    if let Ok(key) = RegKey::predef(root).open_subkey_with_flags(&sub, KEY_SET_VALUE) {
        let _ = key.delete_value(name);
    }
    Ok(())
}

pub fn key_exists(path: &str) -> bool {
    match split_path(path) {
        Some((root, sub)) => RegKey::predef(root).open_subkey(&sub).is_ok(),
        None => false,
    }
}

pub fn value_exists(path: &str, name: &str) -> bool {
    match split_path(path) {
        Some((root, sub)) => RegKey::predef(root)
            .open_subkey(&sub)
            .map(|k| k.get_raw_value(name).is_ok())
            .unwrap_or(false),
        None => false,
    }
}

pub fn get_raw(path: &str, name: &str) -> Option<RegValue> {
    let (root, sub) = split_path(path)?;
    let key = RegKey::predef(root).open_subkey(&sub).ok()?;
    key.get_raw_value(name).ok()
}

pub fn regvalue_to_string(v: &RegValue) -> Option<String> {
    match v.vtype {
        REG_DWORD => {
            if v.bytes.len() >= 4 {
                Some(u32::from_le_bytes([v.bytes[0], v.bytes[1], v.bytes[2], v.bytes[3]]).to_string())
            } else {
                None
            }
        }
        REG_QWORD => {
            if v.bytes.len() >= 8 {
                let mut b = [0u8; 8];
                b.copy_from_slice(&v.bytes[..8]);
                Some(u64::from_le_bytes(b).to_string())
            } else {
                None
            }
        }
        REG_SZ | REG_EXPAND_SZ => {
            let units: Vec<u16> = v
                .bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let end = units.iter().position(|&u| u == 0).unwrap_or(units.len());
            Some(String::from_utf16_lossy(&units[..end]))
        }
        REG_MULTI_SZ => {
            let units: Vec<u16> = v
                .bytes
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let s: Vec<String> = String::from_utf16_lossy(&units)
                .split('\0')
                .filter(|x| !x.is_empty())
                .map(|x| x.to_string())
                .collect();
            Some(s.join("|"))
        }
        REG_BINARY => Some(
            v.bytes
                .iter()
                .map(|b| b.to_string())
                .collect::<Vec<_>>()
                .join(","),
        ),
        _ => None,
    }
}

pub fn get_string(path: &str, name: &str) -> Option<String> {
    get_raw(path, name).and_then(|v| regvalue_to_string(&v))
}

pub fn get_dword(path: &str, name: &str) -> Option<u32> {
    get_raw(path, name).and_then(|v| {
        if v.vtype == REG_DWORD && v.bytes.len() >= 4 {
            Some(u32::from_le_bytes([v.bytes[0], v.bytes[1], v.bytes[2], v.bytes[3]]))
        } else {
            regvalue_to_string(&v).and_then(|s| s.trim().parse::<u32>().ok())
        }
    })
}

pub fn delete_key_tree(path: &str) -> Result<(), String> {
    let (root, sub) = split_path(path).ok_or_else(|| format!("无法解析注册表路径：{path}"))?;
    if sub.is_empty() {
        return Err("拒绝删除根键".into());
    }
    RegKey::predef(root)
        .delete_subkey_all(&sub)
        .map_err(|e| format!("删除注册表键 {path} 失败：{e}"))
}

pub fn enum_subkeys(path: &str) -> Vec<String> {
    let Some((root, sub)) = split_path(path) else { return Vec::new() };
    let mut out = Vec::new();
    if let Ok(key) = RegKey::predef(root).open_subkey(&sub) {
        for name in key.enum_keys().flatten() {
            out.push(name);
        }
    }
    out
}

pub fn enum_values(path: &str) -> Vec<(String, RegValue)> {
    let Some((root, sub)) = split_path(path) else { return Vec::new() };
    let mut out = Vec::new();
    if let Ok(key) = RegKey::predef(root).open_subkey(&sub) {
        for v in key.enum_values().flatten() {
            out.push(v);
        }
    }
    out
}