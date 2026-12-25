//! 服务与计划任务：通过 Windows 自带 sc.exe / schtasks.exe 操作。

use crate::util::{run_cmd, Ctx};
use std::path::Path;

fn ps_name(kind: &str) -> Option<&'static str> {
    match kind.to_ascii_lowercase().as_str() {
        "automatic" | "auto" => Some("auto"),
        "manual" | "demand" => Some("demand"),
        "disabled" | "disable" => Some("disabled"),
        "automaticdelayedstart" | "delayed" => Some("delayed-auto"),
        _ => None,
    }
}

fn kind_from_code(code: &str) -> Option<&'static str> {
    match code {
        "2" => Some("Automatic"),
        "3" => Some("Manual"),
        "4" => Some("Disabled"),
        _ => None,
    }
}

/// 读取服务启动类型（Automatic / Manual / Disabled …）。服务不存在时返回 None。
pub fn query_start_type(name: &str) -> Option<String> {
    let out = run_cmd("sc.exe", &["qc".into(), name.to_string()], 8000);
    if out.code != 0 && out.text.contains("1060") {
        return None;
    }
    for line in out.text.lines() {
        let t = line.trim();
        if t.starts_with("START_TYPE") {
            let rhs = t.split(':').nth(1).unwrap_or("").trim();
            let code: String = rhs.chars().take_while(|c| c.is_ascii_digit()).collect();
            return Some(kind_from_code(&code).unwrap_or("Unknown").to_string());
        }
        // 中文系统里 sc 的部分本地化版本仍使用 START_TYPE 字段，回退：有些环境输出本地化标签
        if t.contains("START_TYPE") || t.contains("启动类型") {
            let digits: String = t.chars().filter(|c| c.is_ascii_digit()).take(1).collect();
            if let Some(k) = kind_from_code(&digits) {
                return Some(k.to_string());
            }
        }
    }
    // 兜底：直接读注册表 Start 值
    let path = format!(r"HKLM:\SYSTEM\CurrentControlSet\Services\{name}");
    let start = crate::registry::get_dword(&path, "Start")?;
    match start {
        2 => Some("Automatic".into()),
        3 => Some("Manual".into()),
        4 => Some("Disabled".into()),
        _ => Some("Unknown".into()),
    }
}

pub fn state(name: &str) -> Option<String> {
    let out = run_cmd("sc.exe", &["query".into(), name.to_string()], 8000);
    for line in out.text.lines() {
        let t = line.trim();
        if t.starts_with("STATE") || t.contains("状态") {
            if t.contains("RUNNING") {
                return Some("Running".into());
            }
            return Some("Stopped".into());
        }
    }
    None
}

pub fn set_start_type(ctx: &Ctx, name: &str, kind: &str) -> Result<(), String> {
    let Some(v) = ps_name(kind) else {
        return Err(format!("未知的启动类型：{kind}"));
    };
    let out = run_cmd(
        "sc.exe",
        &["config".into(), name.to_string(), "start=".into(), v.to_string()],
        10000,
    );
    if out.code == 0 {
        ctx.info("Service", format!("服务 {name} 启动类型已设为 {kind}"));
        Ok(())
    } else {
        let msg = format!("设置服务 {name} 启动类型失败（退出码 {}）：{}", out.code, out.text.trim());
        ctx.warn("Service", &msg);
        Err(msg)
    }
}

pub fn stop(name: &str) {
    let _ = run_cmd("sc.exe", &["stop".into(), name.to_string()], 15000);
}

pub fn start(name: &str) {
    let _ = run_cmd("sc.exe", &["start".into(), name.to_string()], 15000);
}

pub fn delete(name: &str) {
    let _ = run_cmd("sc.exe", &["delete".into(), name.to_string()], 10000);
}

/// 启用 / 禁用 Windows 更新相关计划任务（对应 PowerShell 版 Get-ScheduledTask | Enable/Disable-ScheduledTask）。
pub fn enable_update_tasks(ctx: &Ctx) {
    set_update_tasks(ctx, true);
}

pub fn set_update_tasks(ctx: &Ctx, enable: bool) {
    let root = Path::new(r"C:\Windows\System32\Tasks");
    let folders = [
        r"Microsoft\Windows\InstallService",
        r"Microsoft\Windows\UpdateOrchestrator",
        r"Microsoft\Windows\UpdateAssistant",
        r"Microsoft\Windows\WaaSMedic",
        r"Microsoft\Windows\WindowsUpdate",
        r"Microsoft\WindowsUpdate",
    ];
    let flag = if enable { "/ENABLE" } else { "/DISABLE" };
    let mut count = 0;
    for folder in folders {
        let dir = root.join(folder);
        for entry in walkdir::WalkDir::new(&dir).into_iter().flatten() {
            if !entry.file_type().is_file() {
                continue;
            }
            if let Ok(rel) = entry.path().strip_prefix(root) {
                let tn = format!(r"\{}", rel.to_string_lossy().replace('/', r"\"));
                let _ = run_cmd(
                    "schtasks.exe",
                    &["/Change".into(), "/TN".into(), tn.clone(), flag.to_string()],
                    10000,
                );
                count += 1;
            }
        }
    }
    if count > 0 {
        let verb = if enable { "启用" } else { "禁用" };
        ctx.info("Updates", format!("已为 {count} 个更新相关计划任务下发{verb}指令。"));
    } else {
        ctx.warn("Updates", "未找到更新相关计划任务文件。");
    }
}