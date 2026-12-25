//! 打印与共享：站点配置（entprinters）的读取/覆盖保存、打印机枚举与默认打印机、共享目录映射。

use crate::config;
use crate::registry;
use crate::util::{run_cmd, Ctx};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::PathBuf;

fn user_config_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| std::env::temp_dir().to_string_lossy().to_string());
    PathBuf::from(base).join("winutil").join("entprinters.user.json")
}

/// 合并规则与构建脚本一致：对象逐成员合并，数组整体替换，标量替换。
fn merge_json(base: &Value, overlay: &Value) -> Value {
    match (base, overlay) {
        (Value::Object(b), Value::Object(o)) => {
            let mut out = b.clone();
            for (k, v) in o {
                let merged = match out.get(k) {
                    Some(existing) => merge_json(existing, v),
                    None => v.clone(),
                };
                out.insert(k.clone(), merged);
            }
            Value::Object(out)
        }
        _ => overlay.clone(),
    }
}

pub fn load_config() -> Value {
    let base = config::entprinters();
    let path = user_config_path();
    if let Ok(text) = std::fs::read_to_string(&path) {
        if let Ok(overlay) = serde_json::from_str::<Value>(&text) {
            return merge_json(&base, &overlay);
        }
    }
    base
}

pub fn save_user_config(ctx: &Ctx, value: &Value) -> Result<Value, String> {
    let path = user_config_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建配置目录失败：{e}"))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(&path, text).map_err(|e| format!("写入配置失败：{e}"))?;
    ctx.info("Printer", format!("本机打印配置已保存到 {}", path.display()));
    Ok(load_config())
}

pub fn reset_user_config(ctx: &Ctx) -> Value {
    let path = user_config_path();
    let _ = std::fs::remove_file(&path);
    ctx.info("Printer", "已删除本机覆盖配置，恢复内置站点配置。");
    config::entprinters()
}

#[derive(Serialize, Clone)]
pub struct PrinterItem {
    pub name: String,
    pub is_default: bool,
    pub port: String,
    pub driver: String,
}

fn default_printer_name() -> String {
    registry::get_string(r"HKCU:\Software\Microsoft\Windows NT\CurrentVersion\Windows", "Device")
        .map(|s| s.split(',').next().unwrap_or("").trim().to_string())
        .unwrap_or_default()
}

pub fn list_printers() -> Vec<PrinterItem> {
    let root = r"HKLM:\SYSTEM\CurrentControlSet\Control\Print\Printers";
    let default = default_printer_name();
    let mut out = Vec::new();
    for name in registry::enum_subkeys(root) {
        // 跳过每用户连接按 SID 命名的内部子键
        if name.starts_with("S-1-5-") {
            continue;
        }
        let path = format!("{root}\\{name}");
        let port = registry::get_string(&path, "Port").unwrap_or_default();
        let driver = registry::get_string(&path, "Printer Driver").unwrap_or_default();
        out.push(PrinterItem {
            is_default: name.eq_ignore_ascii_case(&default),
            name,
            port,
            driver,
        });
    }
    out
}

pub fn set_default(ctx: &Ctx, name: &str) -> Result<(), String> {
    use windows::Win32::Graphics::Printing::SetDefaultPrinterW;
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let ok = unsafe { SetDefaultPrinterW(windows::core::PCWSTR(wide.as_ptr())) };
    if ok.as_bool() {
        ctx.info("Printer", format!("已把默认打印机设为：{name}"));
        Ok(())
    } else {
        let msg = format!("设置默认打印机失败：{name}");
        ctx.warn("Printer", &msg);
        Err(msg)
    }
}

#[derive(Serialize, Clone)]
pub struct ShareStatus {
    pub name: String,
    pub paths: Vec<String>,
    pub reachable: bool,
    pub error: String,
}

pub fn share_statuses() -> Vec<ShareStatus> {
    let cfg = load_config();
    let mut out = Vec::new();
    if let Some(shares) = cfg.get("shares").and_then(|s| s.as_array()) {
        for s in shares {
            let name = s.get("Name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let paths: Vec<String> = s
                .get("Paths")
                .and_then(|p| p.as_array())
                .map(|a| a.iter().filter_map(|x| x.as_str().map(|s| s.to_string())).collect())
                .unwrap_or_default();
            let mut ok = true;
            let mut error = String::new();
            for p in &paths {
                if !std::path::Path::new(p).exists() {
                    ok = false;
                    error = format!("路径不可访问：{p}");
                    break;
                }
            }
            out.push(ShareStatus { name, paths, reachable: ok, error });
        }
    }
    out
}

#[derive(Deserialize)]
pub struct MapShareReq {
    pub path: String,
    pub drive: String,
    pub user: String,
    pub pass: String,
}

pub fn map_share(ctx: &Ctx, req: MapShareReq) -> Result<String, String> {
    let mut args: Vec<String> = vec!["use".into(), req.drive.clone(), req.path.clone()];
    if !req.pass.is_empty() {
        args.push(req.pass.clone());
    }
    if !req.user.is_empty() {
        args.push(format!("/user:{}", req.user));
    }
    args.push("/persistent:no".into());
    ctx.info("Printer", format!("映射共享目录：net {}", args.join(" ")));
    let out = run_cmd("net.exe", &args, 60000);
    if out.code == 0 {
        ctx.info("Printer", format!("共享目录已映射到 {}", req.drive));
        Ok(out.text)
    } else {
        let msg = format!("映射失败（退出码 {}）：{}", out.code, out.text.trim());
        ctx.warn("Printer", &msg);
        Err(msg)
    }
}

#[derive(Deserialize)]
pub struct UnmapShareReq {
    pub drive: String,
}

pub fn unmap_share(ctx: &Ctx, req: UnmapShareReq) -> Result<String, String> {
    let args: Vec<String> = vec![req.drive.clone(), "/delete".into(), "/y".into()];
    let out = run_cmd("net.exe", &args, 30000);
    ctx.info("Printer", format!("取消映射 {}（退出码 {}）", req.drive, out.code));
    if out.code == 0 {
        Ok(out.text)
    } else {
        Err(format!("取消失败：{}", out.text.trim()))
    }
}