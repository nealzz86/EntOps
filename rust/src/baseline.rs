//! 装机体检：采集本机事实并按 data/baseline.json 的检查项逐条评估。

use crate::config;
use crate::entclean;
use crate::printers;
use crate::registry;
use crate::service;
use crate::sysinfo;
use crate::util::is_admin;
use regex::RegexBuilder;
use serde::Serialize;
use serde_json::Value;
use std::path::Path;

#[derive(Serialize, Clone)]
pub struct CheckRow {
    pub id: String,
    pub label: String,
    pub group: String,
    pub severity: String,
    pub status: String, // pass / fail / warn / info / unknown
    pub detail: String,
    pub hint: String,
    pub fix_text: String,
    pub fix_button: String,
}

fn str_of(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string()
}

fn fmt_gb(bytes: u64) -> f64 {
    ((bytes as f64 / 1_073_741_824.0) * 10.0).round() / 10.0
}

pub fn run_check() -> Vec<CheckRow> {
    let cfg = config::baseline();
    let checks = cfg.get("checks").and_then(|c| c.as_array()).cloned().unwrap_or_default();

    // ---- 采集事实 ----
    let comp_name = sysinfo::computer_name();
    let (is_domain, domain_name) = sysinfo::domain_info();
    let tz = sysinfo::time_zone_id();
    let (mut ps_guid, mut ps_name) = sysinfo::power_scheme();
    if ps_guid.is_empty() && ps_name.is_empty() {
        ps_guid = String::new();
        ps_name = String::new();
    }
    let (upd_managed, upd_disabled) = sysinfo::update_policy();
    let defender = sysinfo::defender_enabled();
    let av_products = entclean::detect(&crate::util::Ctx::headless(), &[]);
    let av_remaining: Vec<String> = av_products
        .iter()
        .filter(|p| p.found)
        .filter(|p| p.evidence.iter().any(|e| !e.starts_with("卸载注册表")))
        .map(|p| p.name.clone())
        .collect();
    let winrm_state = service::state("WinRM").unwrap_or_default();
    let installed = sysinfo::installed_program_names();
    let shares = printers::share_statuses();
    let drives = crate::disk::drives();
    let sys_free_gb = drives
        .iter()
        .find(|d| d.letter.eq_ignore_ascii_case("C:\\"))
        .map(|d| fmt_gb(d.free));
    let admin = is_admin();

    let mut rows = Vec::new();
    for check in &checks {
        let id = str_of(check, "id");
        let typ = str_of(check, "type");
        let label = str_of(check, "label");
        let group = str_of(check, "group");
        let severity = {
            let s = str_of(check, "severity").to_lowercase();
            if s == "fail" || s == "warn" || s == "info" { s } else { "info".to_string() }
        };
        let expect = str_of(check, "expect");
        let hint = str_of(check, "hint");
        let fix_text = check.get("fix").map(|f| str_of(f, "text")).unwrap_or_default();
        let fix_button = check.get("fix").map(|f| str_of(f, "button")).unwrap_or_default();

        let mut ok = false;
        let mut unknown = false;
        let mut detail = String::new();

        match typ.as_str() {
            "computerNamePattern" => {
                let rule = expect.trim();
                if rule.is_empty() {
                    unknown = true;
                    detail = "本项未配置命名规则，无法比对。".into();
                } else if comp_name.trim().is_empty() {
                    unknown = true;
                    detail = "未读取到计算机名，无法比对命名规则。".into();
                } else if rule.starts_with('^') || rule.ends_with('$') {
                    match RegexBuilder::new(rule).case_insensitive(true).build() {
                        Ok(rx) => {
                            ok = rx.is_match(&comp_name);
                            detail = format!(
                                "计算机名：{comp_name}，{}规则 {rule}。",
                                if ok { "符合" } else { "不符合" }
                            );
                        }
                        Err(_) => {
                            unknown = true;
                            detail = format!("命名规则 {rule} 无法解析，已跳过该项。");
                        }
                    }
                } else {
                    ok = comp_name.to_lowercase().starts_with(&rule.to_lowercase());
                    detail = format!(
                        "计算机名：{comp_name}，{}前缀 {rule}。",
                        if ok { "符合" } else { "不符合" }
                    );
                }
            }
            "domain" => {
                let wanted = expect.trim().to_lowercase();
                if wanted == "domain" {
                    ok = is_domain;
                } else if wanted == "workgroup" {
                    ok = !is_domain;
                } else {
                    ok = is_domain && domain_name.to_lowercase().contains(&wanted);
                }
                detail = format!(
                    "入网方式：{}（{domain_name}），基线要求：{expect}。",
                    if is_domain { "域" } else { "工作组" }
                );
            }
            "timeZone" => {
                if tz.is_empty() {
                    unknown = true;
                    detail = "未读取到系统时区。".into();
                } else {
                    ok = tz.eq_ignore_ascii_case(expect.trim());
                    detail = if ok {
                        format!("当前时区：{tz}，符合基线。")
                    } else {
                        format!("当前时区：{tz}，基线要求 {}。", expect.trim())
                    };
                }
            }
            "powerScheme" => {
                let wanted = expect.trim();
                if wanted.is_empty() {
                    unknown = true;
                    detail = "本项未配置基线电源计划，无法比对。".into();
                } else if ps_guid.is_empty() && ps_name.is_empty() {
                    unknown = true;
                    detail = "未读取到当前电源计划。".into();
                } else {
                    let mut seen = String::new();
                    if !ps_name.is_empty() {
                        seen.push_str(&ps_name);
                    }
                    if !ps_guid.is_empty() {
                        if !seen.is_empty() {
                            seen.push(' ');
                        }
                        seen.push_str(&format!("({ps_guid})"));
                    }
                    for cand in [&ps_guid, &ps_name] {
                        if cand.is_empty() {
                            continue;
                        }
                        let t = cand.trim();
                        if t.eq_ignore_ascii_case(wanted) || t.to_lowercase().starts_with(&wanted.to_lowercase()) {
                            ok = true;
                            break;
                        }
                    }
                    detail = if ok {
                        format!("当前电源计划：{seen}，符合基线。")
                    } else {
                        format!("当前电源计划：{seen}，基线要求：{wanted}。")
                    };
                }
            }
            "updatePolicy" => {
                let wanted = expect.trim().to_lowercase();
                if wanted == "managed" {
                    ok = upd_managed;
                } else {
                    // security（默认）：既受策略管控，又不能把更新完全关掉
                    ok = upd_managed && !upd_disabled;
                }
                detail = format!(
                    "更新策略：{}，{}；基线要求：{expect}。",
                    if upd_managed { "受策略管控" } else { "未受控" },
                    if upd_disabled { "自动更新已关闭" } else { "自动更新未关闭" }
                );
            }
            "defender" => match defender {
                None => {
                    unknown = true;
                    detail = "未读取到 Defender 实时防护状态（第三方杀软接管时该项不可用）。".into();
                }
                Some(enabled) => {
                    let want_enabled = expect.trim().to_lowercase() != "disabled";
                    ok = enabled == want_enabled;
                    detail = format!(
                        "Defender 实时防护：{}，基线要求：{}。",
                        if enabled { "已开启" } else { "已关闭" },
                        if want_enabled { "开启" } else { "关闭" }
                    );
                }
            },
            "avClean" => {
                if av_remaining.is_empty() {
                    ok = true;
                    detail = "未发现本单位要清理的第三方杀软残留。".into();
                } else {
                    detail = format!("发现待清理的杀软残留：{}。", av_remaining.join("、"));
                }
            }
            "service" => {
                if winrm_state.is_empty() {
                    unknown = true;
                    detail = "未读取到 WinRM 服务状态。".into();
                } else {
                    ok = winrm_state.eq_ignore_ascii_case(expect.trim());
                    detail = format!("WinRM 服务状态：{winrm_state}，基线要求：{expect}。");
                }
            }
            "softwareInstalled" => {
                let wanted: Vec<String> = if expect.trim().is_empty() {
                    Vec::new()
                } else {
                    expect.split([',', '，', ';', '；']).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
                };
                if wanted.is_empty() {
                    unknown = true;
                    detail = "本项未配置必装软件清单。".into();
                } else {
                    let missing: Vec<String> = wanted
                        .iter()
                        .filter(|w| {
                            let wl = w.to_lowercase();
                            !installed.iter().any(|n| n.to_lowercase().contains(&wl))
                        })
                        .cloned()
                        .collect();
                    ok = missing.is_empty();
                    detail = if ok {
                        format!("必装软件均已安装：{}。", wanted.join("、"))
                    } else {
                        format!("缺少必装软件：{}。", missing.join("、"))
                    };
                }
            }
            "shareReachable" => {
                let (reachable, names, errors): (Option<bool>, Vec<String>, Vec<String>) = {
                    let mut any = false;
                    let mut all_ok = true;
                    let mut names = Vec::new();
                    let mut errors = Vec::new();
                    for s in &shares {
                        any = true;
                        names.push(s.name.clone());
                        if !s.reachable {
                            all_ok = false;
                            errors.push(s.error.clone());
                        }
                    }
                    ((if any { Some(all_ok) } else { None }), names, errors)
                };
                if reachable.is_none() {
                    unknown = true;
                    detail = "未配置共享文件夹。".into();
                } else {
                    ok = reachable == Some(true);
                    detail = if ok {
                        format!("共享目录可访问：{}。", names.join("、"))
                    } else {
                        format!("{} 不可访问（{}）。", names.join("、"), errors.join("；"))
                    };
                }
            }
            "freeSpace" => {
                let want_gb: f64 = expect.trim().parse().unwrap_or(20.0);
                match sys_free_gb {
                    None => {
                        unknown = true;
                        detail = "未读取到系统盘剩余容量。".into();
                    }
                    Some(free) => {
                        ok = free >= want_gb;
                        detail = format!("系统盘剩余 {free} GB，基线要求不少于 {want_gb} GB。");
                    }
                }
            }
            "adminRequired" => {
                ok = admin == (expect.trim().to_lowercase() != "false");
                detail = format!(
                    "当前{}管理员身份，基线要求：{}。",
                    if admin { "是" } else { "不是" },
                    expect
                );
            }
            other => {
                unknown = true;
                detail = format!("本版本不支持该检查类型（{other}）。");
            }
        }

        let status = if unknown {
            "unknown".to_string()
        } else if ok {
            "pass".to_string()
        } else {
            severity.clone()
        };

        let mut row = CheckRow {
            id,
            label,
            group,
            severity,
            status: status.clone(),
            detail,
            hint,
            fix_text,
            fix_button,
        };
        if status == "pass" {
            row.fix_text.clear();
            row.fix_button.clear();
        }
        rows.push(row);
    }
    rows
}

#[allow(dead_code)]
fn _keep(_: &str) -> Option<String> {
    registry::get_string(r"HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion", "UBR").map(|s| s)
}

#[allow(dead_code)]
fn _keep_path() -> bool {
    Path::new(".").exists()
}