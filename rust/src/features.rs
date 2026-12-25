//! Windows 功能组件启用/关闭（DISM）与 AppX 应用包管理。

use crate::config;
use crate::util::{run_cmd, Ctx};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone)]
pub struct FeatureOutcome {
    pub feature: String,
    pub ok: bool,
    pub message: String,
}

/// 启用（enable=true）或关闭一组 Windows 可选功能（dism.exe）。
pub fn set_features(ctx: &Ctx, features: &[String], enable: bool) -> Vec<FeatureOutcome> {
    let verb = if enable { "启用" } else { "关闭" };
    let mut out = Vec::new();
    let total = features.len().max(1);
    for (i, f) in features.iter().enumerate() {
        ctx.progress(((i as f64 / total as f64) * 100.0) as u32, &format!("{verb}功能 {f}"));
        ctx.info("Feature", format!("{verb} Windows 功能：{f}"));
        let args = vec![
            "/Online".to_string(),
            if enable { "/Enable-Feature".to_string() } else { "/Disable-Feature".to_string() },
            format!("/FeatureName:{f}"),
            "/All".to_string(),
            "/NoRestart".to_string(),
        ];
        let res = run_cmd("dism.exe", &args, 600_000);
        let ok = res.code == 0 || res.code == 3010;
        if !ok {
            for line in res.text.lines().filter(|l| !l.trim().is_empty()).rev().take(5) {
                ctx.detail("Feature", line);
            }
        }
        let msg = if ok {
            if res.code == 3010 {
                format!("{f}：{verb}成功，需重启生效")
            } else {
                format!("{f}：{verb}成功")
            }
        } else {
            format!("{f}：{verb}失败（退出码 {}）", res.code)
        };
        if ok {
            ctx.info("Feature", msg.clone());
        } else {
            ctx.error("Feature", msg.clone());
        }
        out.push(FeatureOutcome { feature: f.clone(), ok, message: msg });
    }
    out
}

// ---------------------------------------------------------------------------
// AppX
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
pub struct AppxInstalled {
    pub name: String,
    pub package_full_name: String,
    pub version: String,
}

fn ps(script: &str, timeout_ms: u64) -> crate::util::CmdOut {
    run_cmd(
        "powershell.exe",
        &[
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-ExecutionPolicy".to_string(),
            "Bypass".to_string(),
            "-Command".to_string(),
            script.to_string(),
        ],
        timeout_ms,
    )
}

pub fn appx_list(ctx: &Ctx) -> Vec<AppxInstalled> {
    ctx.info("AppX", "正在枚举已安装的 AppX 应用包（Windows PowerShell Get-AppxPackage）…");
    let script = "[Console]::OutputEncoding=[System.Text.Encoding]::UTF8; Get-AppxPackage -AllUsers | Select-Object Name,PackageFullName,Version | ConvertTo-Json -Compress";
    let out = ps(script, 60_000);
    let text = out.text.trim();
    let mut list = Vec::new();
    if let Ok(v) = serde_json::from_str::<Value>(text) {
        let arr = match v {
            Value::Array(a) => a,
            other => vec![other],
        };
        for it in arr {
            let name = it.get("Name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            list.push(AppxInstalled {
                name,
                package_full_name: it.get("PackageFullName").and_then(|x| x.as_str()).unwrap_or("").to_string(),
                version: it.get("Version").and_then(|x| x.as_str()).unwrap_or("").to_string(),
            });
        }
    } else {
        ctx.warn("AppX", format!("解析 AppX 列表失败：{}", text.chars().take(200).collect::<String>()));
    }
    ctx.info("AppX", format!("已读取 {} 个 AppX 应用包", list.len()));
    list
}

pub fn appx_remove(ctx: &Ctx, package_ids: &[String]) -> Vec<FeatureOutcome> {
    let mut out = Vec::new();
    for id in package_ids {
        if id.trim().is_empty() {
            continue;
        }
        ctx.info("AppX", format!("移除 AppX 应用包：{id}"));
        let script = format!(
            "$ProgressPreference='SilentlyContinue'; Get-AppxPackage -AllUsers -Name '{id}' | Remove-AppxPackage -AllUsers -ErrorAction SilentlyContinue; Get-AppxProvisionedPackage -Online | Where-Object {{ $_.DisplayName -eq '{id}' }} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue"
        );
        let res = ps(&script, 120_000);
        let ok = res.code == 0;
        if !ok {
            for line in res.text.lines().filter(|l| !l.trim().is_empty()).rev().take(5) {
                ctx.detail("AppX", line);
            }
        }
        out.push(FeatureOutcome {
            feature: id.clone(),
            ok,
            message: if ok { "已移除".into() } else { format!("移除失败（退出码 {}）", res.code) },
        });
    }
    out
}

#[allow(dead_code)]
fn _keep() -> usize {
    config::appx().as_object().map(|o| o.len()).unwrap_or(0)
}