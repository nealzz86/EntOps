//! 安全软件彻底清理（entclean）：检测并清理 360 / 金山毒霸 / 腾讯电脑管家。
//! 数据来自 data/entclean.json。

use crate::config;
use crate::registry;
use crate::service;
use crate::util::{expand_env, run_cmd, split_args, with_script_vars, Ctx};
use regex::RegexBuilder;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone)]
pub struct UninstallEntry {
    pub key_path: String,
    pub display_name: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub install_location: String,
}

#[derive(Serialize, Clone)]
pub struct ProductStatus {
    pub key: String,
    pub name: String,
    pub found: bool,
    pub evidence: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uninstall: Option<UninstallEntry>,
}

const UNINSTALL_ROOTS: [&str; 3] = [
    r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
    r"HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    r"HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
];

const RUN_ROOTS: [&str; 6] = [
    r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
    r"HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
    r"HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
    r"HKCU:\Software\Microsoft\Windows\CurrentVersion\Run",
    r"HKCU:\Software\Microsoft\Windows\CurrentVersion\RunOnce",
];

pub fn resolve_path(s: &str) -> String {
    let v = with_script_vars(s);
    let e = expand_env(&v);
    // 去掉变量没被展开时残留的引号
    e.trim_matches('"').to_string()
}

fn products() -> Vec<Value> {
    config::entclean()
        .get("products")
        .and_then(|p| p.as_array())
        .cloned()
        .unwrap_or_default()
}

fn str_list(v: &Value, field: &str) -> Vec<String> {
    v.get(field)
        .and_then(|x| x.as_array())
        .map(|a| a.iter().filter_map(|i| i.as_str().map(|s| s.to_string())).collect())
        .unwrap_or_default()
}

fn product_dirs(p: &Value) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for f in ["installDirs", "programDataDirs"] {
        for s in str_list(p, f) {
            let r = resolve_path(&s);
            if !r.is_empty() {
                dirs.push(PathBuf::from(r));
            }
        }
    }
    dirs
}

fn dir_strings(p: &Value) -> Vec<String> {
    product_dirs(p)
        .iter()
        .map(|x| x.to_string_lossy().to_string())
        .collect()
}

pub fn list_processes() -> Vec<(String, u32)> {
    let out = run_cmd("tasklist.exe", &["/FO".into(), "CSV".into(), "/NH".into()], 15000);
    let mut list = Vec::new();
    for line in out.text.lines() {
        let cols: Vec<String> = line
            .split(',')
            .map(|c| c.trim().trim_matches('"').to_string())
            .collect();
        if cols.len() >= 2 {
            if let Ok(pid) = cols[1].parse::<u32>() {
                list.push((cols[0].clone(), pid));
            }
        }
    }
    list
}

fn scan_uninstall_entries() -> Vec<UninstallEntry> {
    let mut out = Vec::new();
    for root in UNINSTALL_ROOTS {
        for sub in registry::enum_subkeys(root) {
            let path = format!("{root}\\{sub}");
            let display = registry::get_string(&path, "DisplayName").unwrap_or_default();
            let uninstall = registry::get_string(&path, "UninstallString").unwrap_or_default();
            let quiet = registry::get_string(&path, "QuietUninstallString").unwrap_or_default();
            let loc = registry::get_string(&path, "InstallLocation").unwrap_or_default();
            if display.is_empty() && uninstall.is_empty() && loc.is_empty() {
                continue;
            }
            out.push(UninstallEntry {
                key_path: path,
                display_name: display,
                uninstall_string: uninstall,
                quiet_uninstall_string: quiet,
                install_location: loc,
            });
        }
    }
    out
}

fn matches_product(entry: &UninstallEntry, p: &Value, dirs: &[String]) -> bool {
    if let Some(re) = p.get("displayNameRegex").and_then(|v| v.as_str()) {
        if let Ok(rx) = RegexBuilder::new(re).case_insensitive(true).build() {
            if rx.is_match(&entry.display_name) {
                return true;
            }
        }
    }
    for d in dirs {
        if d.len() <= 3 {
            continue;
        }
        let lower = d.to_lowercase();
        if entry.uninstall_string.to_lowercase().contains(&lower)
            || entry.install_location.to_lowercase().contains(&lower)
            || entry.quiet_uninstall_string.to_lowercase().contains(&lower)
        {
            return true;
        }
    }
    false
}

pub fn detect(ctx: &Ctx, keys: &[String]) -> Vec<ProductStatus> {
    let procs = list_processes();
    let entries = scan_uninstall_entries();
    let mut out = Vec::new();
    for p in products() {
        let key = p.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
        if !keys.is_empty() && !keys.contains(&key) {
            continue;
        }
        let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let dirs = dir_strings(&p);
        let procs_names = str_list(&p, "processNames");
        let mut evidence: Vec<String> = Vec::new();
        for d in &dirs {
            if Path::new(d).exists() {
                evidence.push(format!("目录：{d}"));
            }
        }
        let uninstall = entries.iter().find(|e| matches_product(e, &p, &dirs)).cloned();
        if let Some(u) = &uninstall {
            evidence.push(format!("卸载注册表：{}", if u.display_name.is_empty() { &u.key_path } else { &u.display_name }));
        }
        let mut hit_procs: Vec<String> = Vec::new();
        for (pn, pid) in &procs {
            if procs_names.iter().any(|x| x.eq_ignore_ascii_case(pn)) {
                let item = format!("{pn}（PID {pid}）");
                if !hit_procs.contains(&item) {
                    hit_procs.push(item);
                    evidence.push(format!("进程：{pn}（PID {pid}）"));
                }
            }
        }
        for rk in str_list(&p, "registryKeys") {
            if registry::key_exists(&rk) {
                evidence.push(format!("注册表键：{rk}"));
            }
        }
        let found = !evidence.is_empty();
        ctx.info(
            "EntClean",
            if found {
                format!("检测到 {}：{} 项痕迹", name, evidence.len())
            } else {
                format!("未检测到 {name}")
            },
        );
        out.push(ProductStatus { key, name, found, evidence, uninstall });
    }
    out
}

// ---------------------------------------------------------------------------
// 清理动作
// ---------------------------------------------------------------------------

fn kill_processes(ctx: &Ctx, p: &Value) {
    for pn in str_list(p, "processNames") {
        let out = run_cmd(
            "taskkill.exe",
            &["/F".into(), "/T".into(), "/IM".into(), pn.clone()],
            10000,
        );
        if out.code == 0 {
            ctx.info("EntClean", format!("已结束进程 {pn}"));
        }
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
}

fn remove_dir_tree(ctx: &Ctx, path: &Path) -> bool {
    if !path.exists() {
        return true;
    }
    let ps = path.to_string_lossy().to_string();
    let _ = run_cmd("takeown.exe", &["/f".into(), ps.clone(), "/r".into(), "/d".into(), "y".into()], 180_000);
    let _ = run_cmd(
        "icacls.exe",
        &[ps.clone(), "/grant".into(), "*S-1-5-32-544:F".into(), "/T".into(), "/C".into(), "/Q".into()],
        180_000,
    );
    let _ = run_cmd("cmd.exe", &["/c".into(), "rd".into(), "/s".into(), "/q".into(), ps.clone()], 180_000);
    if path.exists() {
        let _ = std::fs::remove_dir_all(path);
    }
    let gone = !path.exists();
    if gone {
        ctx.info("EntClean", format!("已删除目录 {ps}"));
    } else {
        ctx.warn("EntClean", format!("目录仍被占用，留待重启后删除：{ps}"));
    }
    gone
}

fn run_vendor_uninstall(ctx: &Ctx, p: &Value, entry: &UninstallEntry) {
    let mut cmd = if !entry.quiet_uninstall_string.trim().is_empty() {
        entry.quiet_uninstall_string.trim().to_string()
    } else {
        entry.uninstall_string.trim().to_string()
    };
    if cmd.is_empty() {
        return;
    }
    // 只有裸 exe（没有参数）时补上静默开关
    let lower = cmd.to_lowercase();
    if lower.ends_with(".exe") || lower.ends_with(".exe\"") {
        if let Some(arg) = str_list(p, "silentUninstallArgs").first().cloned() {
            cmd = format!("{cmd} {arg}");
        }
    }
    let args = split_args(&cmd);
    if args.is_empty() {
        return;
    }
    ctx.info("EntClean", format!("尝试官方卸载程序：{cmd}"));
    let out = run_cmd(&args[0], &args[1..], 180_000);
    if !out.text.trim().is_empty() {
        ctx.info("EntClean", format!("卸载程序输出：{}", out.text.trim().chars().take(300).collect::<String>()));
    }
}

fn remove_services_under(ctx: &Ctx, dirs: &[String]) {
    let root = r"HKLM:\SYSTEM\CurrentControlSet\Services";
    for sub in registry::enum_subkeys(root) {
        let path = format!("{root}\\{sub}");
        let Some(image) = registry::get_string(&path, "ImagePath") else { continue };
        let mut img = image.trim().trim_matches('"').to_string();
        if let Some(stripped) = img.strip_prefix(r"\??\") {
            img = stripped.to_string();
        }
        let img = expand_env(&img);
        let lower = img.to_lowercase();
        let hit = dirs
            .iter()
            .any(|d| d.len() > 3 && lower.starts_with(&d.to_lowercase()));
        if !hit {
            continue;
        }
        ctx.info("EntClean", format!("移除服务：{sub}（{img}）"));
        let _ = registry::set_value(&path, "Start", "DWord", "4");
        if service::state(&sub).as_deref() == Some("Running") {
            service::stop(&sub);
        }
        service::delete(&sub);
    }
}

fn remove_all_user_data(ctx: &Ctx, p: &Value, pending: &mut Vec<String>) {
    let rels = str_list(p, "userDataDirs");
    if rels.is_empty() {
        return;
    }
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    let Some(root) = Path::new(&profile).parent() else { return };
    let skip = ["Public", "Default", "Default User", "All Users", "defaultuser0", "WDAGUtilityAccount"];
    let Ok(rd) = std::fs::read_dir(root) else { return };
    for ent in rd.flatten() {
        if !ent.file_type().map(|t| t.is_dir()).unwrap_or(false) {
            continue;
        }
        let pname = ent.file_name().to_string_lossy().to_string();
        if skip.contains(&pname.as_str()) || pname.starts_with("Default.") {
            continue;
        }
        for rel in &rels {
            let target = ent.path().join(rel);
            if target.exists() {
                if !remove_dir_tree(ctx, &target) {
                    pending.push(target.to_string_lossy().to_string());
                }
                ctx.info("EntClean", format!("已清理用户数据目录 {}", target.display()));
            }
        }
    }
}

fn remove_registry_traces(ctx: &Ctx, p: &Value, dirs: &[String], pending_keys: &mut Vec<String>) {
    for rk in str_list(p, "registryKeys") {
        let norm = resolve_path(&rk);
        let norm = if norm.starts_with("HK") { norm } else { rk.clone() };
        if registry::key_exists(&norm) {
            if let Err(e) = registry::delete_key_tree(&norm) {
                ctx.warn("EntClean", format!("删除注册表键失败：{e}"));
                pending_keys.push(norm);
            } else {
                ctx.info("EntClean", format!("已删除注册表键 {norm}"));
            }
        }
    }

    // 自启动项
    for root in RUN_ROOTS {
        for (name, rv) in registry::enum_values(root) {
            let Some(data) = registry::regvalue_to_string(&rv) else { continue };
            let lower = data.to_lowercase();
            if dirs.iter().any(|d| d.len() > 3 && lower.contains(&d.to_lowercase())) {
                let _ = registry::delete_value(root, &name);
                ctx.info("EntClean", format!("已删除自启动项 {root}\\{name}"));
            }
        }
    }

    // 卸载表项
    let regex = p.get("displayNameRegex").and_then(|v| v.as_str()).unwrap_or("");
    let rx = RegexBuilder::new(regex).case_insensitive(true).build().ok();
    for root in UNINSTALL_ROOTS {
        for sub in registry::enum_subkeys(root) {
            let path = format!("{root}\\{sub}");
            let display = registry::get_string(&path, "DisplayName").unwrap_or_default();
            let by_name = rx.as_ref().map(|r| r.is_match(&display)).unwrap_or(false);
            let mut by_path = false;
            for field in ["UninstallString", "InstallLocation", "QuietUninstallString"] {
                if let Some(v) = registry::get_string(&path, field) {
                    let lower = v.to_lowercase();
                    if dirs.iter().any(|d| d.len() > 3 && lower.contains(&d.to_lowercase())) {
                        by_path = true;
                        break;
                    }
                }
            }
            if by_name || by_path {
                if registry::delete_key_tree(&path).is_ok() {
                    ctx.info("EntClean", format!("已删除卸载表项 {sub}（{display}）"));
                }
            }
        }
    }
}

fn bytes_contain_utf16(haystack: &[u8], needle: &str) -> bool {
    let pat: Vec<u8> = needle.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    haystack.windows(pat.len()).any(|w| w.eq_ignore_ascii_case(&pat))
}

fn remove_tasks_under(ctx: &Ctx, dirs: &[String]) {
    let root = Path::new(r"C:\Windows\System32\Tasks");
    if !root.exists() {
        return;
    }
    for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(root) else { continue };
        let rel_s = rel.to_string_lossy().to_string();
        if rel_s.to_lowercase().starts_with("microsoft\\") {
            continue; // 与 PowerShell 版一致：微软自带任务一律不动
        }
        let Ok(bytes) = std::fs::read(entry.path()) else { continue };
        let text_lossy = String::from_utf8_lossy(&bytes).to_lowercase();
        let mut hit = false;
        for d in dirs {
            if d.len() <= 3 {
                continue;
            }
            let lower = d.to_lowercase();
            if text_lossy.contains(&lower) || bytes_contain_utf16(&bytes, &lower) {
                hit = true;
                break;
            }
        }
        if hit {
            let tn = format!(r"\{}", rel_s.replace('/', r"\"));
            let _ = run_cmd("schtasks.exe", &["/Delete".into(), "/TN".into(), tn.clone(), "/F".into()], 10000);
            ctx.info("EntClean", format!("已删除计划任务 {tn}"));
        }
    }
}

fn set_run_once(ctx: &Ctx, pending: &[String]) -> bool {
    if pending.is_empty() {
        return false;
    }
    let win = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
    let stamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let bat = Path::new(&win).join("Temp").join(format!("EntOpsAVClean_{stamp}.cmd"));
    let log = Path::new(&win).join("Temp").join("EntOpsAVClean.log");
    let mut lines = vec![
        "@echo off".to_string(),
        "@chcp 65001 >nul".to_string(),
        format!("@echo cleanup started %date% %time% > \"{}\"", log.display()),
    ];
    let mut seen: Vec<&String> = Vec::new();
    for p in pending {
        if seen.contains(&p) {
            continue;
        }
        seen.push(p);
        lines.push(format!("@takeown /f \"{p}\" /r /d y >> \"{}\" 2>&1", log.display()));
        lines.push(format!("@icacls \"{p}\" /grant *S-1-5-32-544:F /T /C /Q >> \"{}\" 2>&1", log.display()));
        lines.push(format!("@rd /s /q \"{p}\""));
        lines.push(format!("@echo removed: {p} %errorlevel% >> \"{}\"", log.display()));
    }
    lines.push(format!("@del /q \"{}\"", bat.display()));
    let content = lines.join("\r\n");
    // 批处理需要 ANSI/GBK 或另存 UTF-8 + chcp；Windows 10+ 的 cmd 对 UTF-8 无 BOM + chcp 65001 基本可用
    if std::fs::write(&bat, content.as_bytes()).is_err() {
        return false;
    }
    let cmd_value = format!("cmd.exe /c \"{}\"", bat.display());
    let _ = registry::set_value(
        r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
        "EntOpsAVClean",
        "String",
        &cmd_value,
    );
    ctx.warn("EntClean", format!("已登记重启后清理脚本：{}", bat.display()));
    true
}

pub fn clean(ctx: &Ctx, keys: &[String], force: bool) -> Vec<ProductStatus> {
    ctx.info("EntClean", "========== 安全软件彻底清理 ==========");
    ctx.info(
        "EntClean",
        if force {
            "模式：强制清理（不运行官方卸载程序）"
        } else {
            "模式：先官方卸载，再清理残留"
        },
    );
    let statuses = detect(ctx, keys);
    let targets: Vec<(Value, ProductStatus)> = products()
        .into_iter()
        .filter_map(|p| {
            let key = p.get("key").and_then(|v| v.as_str()).unwrap_or("").to_string();
            statuses.iter().find(|s| s.key == key).map(|s| (p, s.clone()))
        })
        .filter(|(_, s)| s.found)
        .collect();

    if targets.is_empty() {
        ctx.info("EntClean", "勾选的产品均未安装，无需清理。");
        return statuses;
    }

    let mut pending: Vec<String> = Vec::new();
    let mut pending_keys: Vec<String> = Vec::new();
    let count = targets.len();
    for (idx, (p, st)) in targets.iter().enumerate() {
        let name = p.get("name").and_then(|v| v.as_str()).unwrap_or("");
        ctx.progress(10 + ((idx as f64 / count as f64) * 60.0) as u32, &format!("正在清理 {name}"));
        ctx.info("EntClean", format!("---------- {name} ----------"));

        kill_processes(ctx, p);
        if !force {
            if let Some(entry) = &st.uninstall {
                run_vendor_uninstall(ctx, p, entry);
                kill_processes(ctx, p);
            }
        }
        let dirs = dir_strings(p);
        remove_services_under(ctx, &dirs);
        kill_processes(ctx, p);

        for d in product_dirs(p) {
            if !d.exists() {
                continue;
            }
            if !remove_dir_tree(ctx, &d) {
                pending.push(d.to_string_lossy().to_string());
            }
        }
        remove_all_user_data(ctx, p, &mut pending);
        remove_registry_traces(ctx, p, &dirs, &mut pending_keys);
        remove_tasks_under(ctx, &dirs);
    }

    ctx.progress(85, "收尾");
    pending.extend(pending_keys);
    if set_run_once(ctx, &pending) {
        ctx.warn("EntClean", "部分文件正被占用，已安排在下次开机时自动删除，请尽快重启计算机。");
    }
    ctx.info("EntClean", "========== 清理完成 ==========");
    if pending.is_empty() {
        ctx.info("EntClean", "清理完成。若刚卸载了第三方杀软，Windows 安全中心会自动恢复 Microsoft Defender 防护。");
    }
    detect(ctx, keys)
}