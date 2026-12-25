//! Windows 更新策略：禁用 / 恢复默认 / 推荐（安全）设置。
//! 对应原脚本 Invoke-WPFUpdatesdisable / Updatesdefault / Updatessecurity。

use crate::registry;
use crate::service;
use crate::util::Ctx;
use serde::Serialize;

const WU_POLICY: &str = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate";
const WU_AU_POLICY: &str = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
const UX_SETTINGS: &str = r"HKLM:\SOFTWARE\Microsoft\WindowsUpdate\UX\Settings";
const DEVICE_METADATA: &str = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\Device Metadata";
const DRIVER_SEARCHING: &str = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\DriverSearching";
const DELIVERY_OPT: &str = r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\DeliveryOptimization\Config";
const EXPLORER_POLICY: &str = r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer";

#[derive(Serialize)]
pub struct UpdateResult {
    pub action: String,
    pub ok: bool,
    pub message: String,
}

fn set_dw(ctx: &Ctx, path: &str, name: &str, val: u32) -> Result<(), String> {
    let r = registry::set_value(path, name, "DWord", &val.to_string());
    match &r {
        Ok(_) => ctx.info("Updates", format!("{path}\\{name} = {val}")),
        Err(e) => ctx.error("Updates", e.clone()),
    }
    r
}

fn del(ctx: &Ctx, path: &str, name: &str) {
    if registry::value_exists(path, name) {
        let _ = registry::delete_value(path, name);
        ctx.info("Updates", format!("已移除 {path}\\{name}"));
    }
}

fn remove_children(dir: &str, ctx: &Ctx) {
    let p = std::path::Path::new(dir);
    if let Ok(rd) = std::fs::read_dir(p) {
        for e in rd.flatten() {
            let path = e.path();
            let res = if path.is_dir() {
                std::fs::remove_dir_all(&path)
            } else {
                std::fs::remove_file(&path)
            };
            if let Err(err) = res {
                ctx.warn("Updates", format!("无法删除 {}：{err}", path.display()));
            }
        }
    }
}

pub fn apply(ctx: &Ctx, action: &str) -> UpdateResult {
    let result = match action {
        "disable" => disable(ctx),
        "security" => security(ctx),
        _ => default_settings(ctx),
    };
    let label = match action {
        "disable" => "禁用 Windows 更新",
        "security" => "推荐（安全）更新设置",
        _ => "恢复默认更新设置",
    };
    match result {
        Ok(msg) => {
            ctx.info("Updates", format!("{label}流程完成。{msg}"));
            UpdateResult { action: action.into(), ok: true, message: msg }
        }
        Err(e) => {
            ctx.error("Updates", format!("{label}流程出现错误：{e}"));
            UpdateResult { action: action.into(), ok: false, message: e }
        }
    }
}

fn disable(ctx: &Ctx) -> Result<String, String> {
    ctx.info("Updates", "开始应用禁用 Windows 更新设置。");
    let mut errs: Vec<String> = Vec::new();
    errs.extend(set_dw(ctx, WU_AU_POLICY, "NoAutoUpdate", 1).err());
    errs.extend(set_dw(ctx, WU_AU_POLICY, "AUOptions", 1).err());
    errs.extend(set_dw(ctx, DELIVERY_OPT, "DODownloadMode", 0).err());

    for svc in ["BITS", "wuauserv", "UsoSvc"] {
        ctx.info("Updates", format!("正在停止并禁用 {svc} 服务。"));
        service::stop(svc);
        let _ = service::set_start_type(ctx, svc, "Disabled");
    }

    ctx.info("Updates", "正在清空 SoftwareDistribution 目录。");
    remove_children(r"C:\Windows\SoftwareDistribution", ctx);

    ctx.info("Updates", "正在禁用更新相关计划任务。");
    service::set_update_tasks(ctx, false);

    Ok("需要重启计算机后全部生效。".into())
}

fn default_settings(ctx: &Ctx) -> Result<String, String> {
    ctx.info("Updates", "正在移除本工具管理的 Windows 更新设置。");
    for (path, names) in [
        (WU_AU_POLICY, &["NoAutoUpdate", "AUOptions", "NoAutoRebootWithLoggedOnUsers", "AUPowerManagement"][..]),
        (
            WU_POLICY,
            &[
                "ExcludeWUDriversInQualityUpdate",
                "DeferFeatureUpdates",
                "DeferFeatureUpdatesPeriodInDays",
                "DeferQualityUpdates",
                "DeferQualityUpdatesPeriodInDays",
            ][..],
        ),
        (UX_SETTINGS, &["BranchReadinessLevel", "DeferFeatureUpdatesPeriodInDays", "DeferQualityUpdatesPeriodInDays"][..]),
        (DEVICE_METADATA, &["PreventDeviceMetadataFromNetwork"][..]),
        (DRIVER_SEARCHING, &["DontPromptForWindowsUpdate", "DontSearchWindowsUpdate", "DriverUpdateWizardWuSearchEnabled"][..]),
        (DELIVERY_OPT, &["DODownloadMode"][..]),
    ] {
        for n in names {
            del(ctx, path, n);
        }
    }

    if registry::get_string(EXPLORER_POLICY, "SettingsPageVisibility")
        .map(|v| v.eq_ignore_ascii_case("hide:windowsupdate"))
        .unwrap_or(false)
    {
        ctx.info("Updates", "正在移除旧版对 Windows 更新设置页的隐藏限制。");
        let _ = registry::delete_value(EXPLORER_POLICY, "SettingsPageVisibility");
    }

    ctx.info("Updates", "正在恢复更新相关服务：BITS→手动，wuauserv→手动，UsoSvc→自动并启动。");
    let _ = service::set_start_type(ctx, "BITS", "Manual");
    let _ = service::set_start_type(ctx, "wuauserv", "Manual");
    let _ = service::set_start_type(ctx, "UsoSvc", "Automatic");
    service::start("UsoSvc");

    ctx.info("Updates", "正在启用更新相关的计划任务。");
    service::enable_update_tasks(ctx);

    Ok("需要重启计算机后全部生效。".into())
}

fn security(ctx: &Ctx) -> Result<String, String> {
    ctx.info("Updates", "开始应用推荐（安全）更新设置。");
    let mut errs: Vec<String> = Vec::new();

    ctx.info("Updates", "正在恢复 Windows 更新可用性（先清理旧的禁用策略）。");
    del(ctx, WU_AU_POLICY, "NoAutoUpdate");
    del(ctx, DELIVERY_OPT, "DODownloadMode");
    del(ctx, WU_POLICY, "DisableWindowsUpdateAccess");
    if registry::get_string(WU_POLICY, "WUServer")
        .map(|v| v.eq_ignore_ascii_case("http://localhost:8080"))
        .unwrap_or(false)
    {
        del(ctx, WU_POLICY, "WUServer");
        del(ctx, WU_POLICY, "WUStatusServer");
        del(ctx, WU_AU_POLICY, "UseWUServer");
    }

    let _ = service::set_start_type(ctx, "BITS", "Manual");
    let _ = service::set_start_type(ctx, "wuauserv", "Manual");
    let _ = service::set_start_type(ctx, "UsoSvc", "Automatic");
    service::start("UsoSvc");

    service::enable_update_tasks(ctx);

    // 驱动与设备元数据：不走 Windows 更新
    errs.extend(set_dw(ctx, DEVICE_METADATA, "PreventDeviceMetadataFromNetwork", 1).err());
    errs.extend(set_dw(ctx, DRIVER_SEARCHING, "DontPromptForWindowsUpdate", 1).err());
    errs.extend(set_dw(ctx, DRIVER_SEARCHING, "DontSearchWindowsUpdate", 1).err());
    errs.extend(set_dw(ctx, DRIVER_SEARCHING, "DriverUpdateWizardWuSearchEnabled", 0).err());
    errs.extend(set_dw(ctx, WU_POLICY, "ExcludeWUDriversInQualityUpdate", 1).err());

    ctx.info("Updates", "功能更新延后 365 天，质量更新延后 4 天。");
    errs.extend(set_dw(ctx, WU_POLICY, "DeferFeatureUpdates", 1).err());
    errs.extend(set_dw(ctx, WU_POLICY, "DeferFeatureUpdatesPeriodInDays", 365).err());
    errs.extend(set_dw(ctx, WU_POLICY, "DeferQualityUpdates", 1).err());
    errs.extend(set_dw(ctx, WU_POLICY, "DeferQualityUpdatesPeriodInDays", 4).err());
    for n in ["BranchReadinessLevel", "DeferFeatureUpdatesPeriodInDays", "DeferQualityUpdatesPeriodInDays"] {
        del(ctx, UX_SETTINGS, n);
    }

    ctx.info("Updates", "自动更新设为下载后通知（不自动重启）。");
    del(ctx, WU_AU_POLICY, "NoAutoRebootWithLoggedOnUsers");
    errs.extend(set_dw(ctx, WU_AU_POLICY, "AUOptions", 3).err());
    errs.extend(set_dw(ctx, WU_AU_POLICY, "AUPowerManagement", 0).err());

    if errs.is_empty() {
        Ok("推荐更新策略已应用。".into())
    } else {
        Err(errs.join("；"))
    }
}