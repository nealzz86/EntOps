//! 软件安装 / 卸载 / 升级：优先调用 WinGet（或 Chocolatey，取决于界面选择）。

use crate::config;
use crate::util::{run_cmd, Ctx};
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone)]
pub struct AppOutcome {
    pub key: String,
    pub package: String,
    pub manager: String,
    pub action: String,
    pub exit_code: i32,
    pub outcome: String, // Succeeded / Skipped / Failed / Missing
    pub detail: String,
}

fn is_na(s: &str) -> bool {
    s.is_empty() || s.eq_ignore_ascii_case("na")
}

fn classify_winget(action: &str, code: i32) -> (&'static str, String) {
    match code {
        0 => ("Succeeded", "exit code 0".to_string()),
        3010 | 1641 => ("Succeeded", "安装完成，需要重启电脑收尾".to_string()),
        -1978334967 => ("Succeeded", "安装完成，需要重启电脑收尾".to_string()),
        -1978334965 => ("Succeeded", "安装完成，安装程序已发起重启".to_string()),
        -1978335135 => ("Skipped", "已经安装过了".to_string()),
        -1978335189 => ("Skipped", "没有可用更新".to_string()),
        -1978335107 => {
            let d = match action {
                "Install" => "已为当前用户安装；提权进程不能改动用户范围的安装",
                "Upgrade" => "未升级：该应用安装于当前用户范围，提权进程无法修改",
                _ => "当前用户范围的安装保持不变；提权进程无法卸载",
            };
            ("Skipped", d.to_string())
        }
        c => ("Failed", format!("WinGet 返回 0x{:08X}", c as u32)),
    }
}

fn classify_choco(code: i32) -> (&'static str, String) {
    match code {
        0 => ("Succeeded", "exit code 0".to_string()),
        1641 => ("Succeeded", "安装完成，安装程序已发起重启".to_string()),
        3010 => ("Succeeded", "安装完成，需要重启电脑收尾".to_string()),
        2 => ("Skipped", "没有需要执行的操作".to_string()),
        c => ("Failed", format!("Chocolatey 返回退出码 {c}")),
    }
}

fn log_failure_tail(ctx: &Ctx, component: &str, text: &str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    for line in lines.iter().rev().take(12).collect::<Vec<_>>().into_iter().rev() {
        ctx.detail(component, *line);
    }
}

pub fn run_action(ctx: &Ctx, keys: &[String], manager: &str, action: &str) -> Vec<AppOutcome> {
    let apps = config::applications();
    let manager = manager.to_ascii_lowercase();
    let action = match action {
        "Uninstall" | "uninstall" => "Uninstall",
        "Upgrade" | "upgrade" => "Upgrade",
        "UpgradeAll" | "upgradeall" | "UpgradeAllApps" => "UpgradeAll",
        _ => "Install",
    };

    let mut work: Vec<(String, String)> = Vec::new(); // (key, package)
    if action == "UpgradeAll" {
        work.push(("__all__".into(), "all".into()));
    } else {
        for key in keys {
            let Some(entry) = apps.get(key) else {
                continue;
            };
            let field = if manager == "choco" { "choco" } else { "winget" };
            let pkg = entry.get(field).and_then(|v| v.as_str()).unwrap_or("").to_string();
            if is_na(&pkg) {
                continue;
            }
            work.push((key.clone(), pkg));
        }
    }

    if work.is_empty() {
        ctx.warn("Package", "所选应用在当前包管理器下没有可用的包标识，未执行任何操作。");
        return Vec::new();
    }

    let mut results = Vec::new();
    let total = work.len();

    for (idx, (key, package_raw)) in work.iter().enumerate() {
        let pct = ((idx as f64 / total as f64) * 100.0) as u32;
        let verb_cn = match action {
            "Install" => "正在安装",
            "Uninstall" => "正在卸载",
            _ => "正在升级",
        };
        ctx.progress(pct, &format!("{verb_cn} {}（{}/{}）", key, idx + 1, total));

        if manager == "choco" {
            if action == "UpgradeAll" {
                ctx.info("Package", "Chocolatey 不支持一键升级全部，已跳过。");
                results.push(AppOutcome {
                    key: key.clone(),
                    package: package_raw.clone(),
                    manager: "choco".into(),
                    action: action.into(),
                    exit_code: 0,
                    outcome: "Skipped".into(),
                    detail: "choco 无 upgrade-all 用法".into(),
                });
                continue;
            }
            let verb = action.to_ascii_lowercase();
            ctx.info("Package", format!("{action} choco package: {package_raw}"));
            let args = vec![verb.to_string(), package_raw.clone(), "-y".to_string(), "--no-progress".to_string()];
            let out = run_cmd("choco.exe", &args, 1_200_000);
            let (outcome, detail) = if out.text.contains("无法启动") {
                ("Failed", "找不到 Chocolatey（未安装或不在 PATH）".to_string())
            } else {
                classify_choco(out.code)
            };
            if outcome == "Failed" {
                log_failure_tail(ctx, "Package", &out.text);
            }
            let level = if outcome == "Failed" { "ERROR" } else { "INFO" };
            let msg = format!("{action} choco package {outcome}: {package_raw}（{detail}）");
            if level == "ERROR" {
                ctx.error("Package", msg.clone());
            } else {
                ctx.info("Package", msg.clone());
            }
            results.push(AppOutcome {
                key: key.clone(),
                package: package_raw.clone(),
                manager: "choco".into(),
                action: action.into(),
                exit_code: out.code,
                outcome: outcome.into(),
                detail,
            });
            continue;
        }

        // ---- WinGet ----
        let upgrade_all = action == "UpgradeAll" || (action == "Upgrade" && package_raw == "all");
        let mut package = package_raw.clone();
        let mut source = if upgrade_all { "all configured sources".to_string() } else { "winget".to_string() };
        if !upgrade_all {
            if let Some(stripped) = package.strip_prefix("msstore:").or_else(|| package.strip_prefix("MSStore:")) {
                source = "msstore".into();
                package = stripped.to_string();
            }
        }
        ctx.info("Package", format!("{action} winget package: {package}（source: {source}）"));
        let args: Vec<String> = match action {
            "Uninstall" => vec![
                "uninstall".into(), "--id".into(), package.clone(), "--source".into(), source.clone(), "--silent".into(),
            ],
            "UpgradeAll" => vec![
                "upgrade".into(), "--all".into(), "--accept-package-agreements".into(),
                "--accept-source-agreements".into(), "--include-unknown".into(), "--silent".into(),
            ],
            "Upgrade" => vec![
                "upgrade".into(), "--id".into(), package.clone(), "--accept-package-agreements".into(),
                "--accept-source-agreements".into(), "--source".into(), source.clone(),
                "--include-unknown".into(), "--silent".into(),
            ],
            _ => vec![
                "install".into(), "--id".into(), package.clone(), "--accept-package-agreements".into(),
                "--accept-source-agreements".into(), "--source".into(), source.clone(), "--silent".into(),
            ],
        };
        let out = run_cmd("winget.exe", &args, 1_500_000);
        let (outcome, detail) = if out.text.contains("无法启动") {
            ("Failed", "找不到 WinGet（未安装或不在 PATH）".to_string())
        } else if out.timed_out {
            ("Failed", "执行超时".to_string())
        } else {
            classify_winget(action, out.code)
        };
        if outcome == "Failed" {
            log_failure_tail(ctx, "Package", &out.text);
        }
        let msg = format!("{action} winget package {outcome}: {package}（{detail}）");
        if outcome == "Failed" {
            ctx.error("Package", msg);
        } else {
            ctx.info("Package", msg);
        }
        results.push(AppOutcome {
            key: key.clone(),
            package,
            manager: "winget".into(),
            action: action.into(),
            exit_code: out.code,
            outcome: outcome.into(),
            detail,
        });
    }

    ctx.progress(100, "软件包任务完成");
    results
}

/// 查询本次所选应用里哪些已经安装（通过 winget list 探测）。
pub fn installed_keys(ctx: &Ctx, keys: &[String]) -> Vec<String> {
    let apps = config::applications();
    let mut installed = Vec::new();
    for key in keys {
        let Some(entry) = apps.get(key) else { continue };
        let pkg = entry.get("winget").and_then(|v| v.as_str()).unwrap_or("");
        if is_na(pkg) {
            continue;
        }
        let args = vec![
            "list".to_string(),
            "--id".to_string(),
            pkg.to_string(),
            "--exact".to_string(),
            "--source".to_string(),
            "winget".to_string(),
            "--accept-source-agreements".to_string(),
            "--disable-interactivity".to_string(),
        ];
        let out = run_cmd("winget.exe", &args, 30000);
        if out.code == 0 {
            let text = out.text.replace('\u{1b}', "");
            if text.contains(pkg) {
                installed.push(key.clone());
            }
        }
        ctx.progress(0, "正在探测已安装应用");
    }
    installed
}

#[allow(dead_code)]
fn _keep(_: &Value) {}