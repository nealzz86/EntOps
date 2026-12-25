#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod apps;
mod baseline;
mod config;
mod disk;
mod entclean;
mod features;
mod net;
mod printers;
mod registry;
mod script;
mod service;
mod sysinfo;
mod tweaks;
mod updates;
mod util;

use serde::Serialize;
use serde_json::Value;
use tauri::AppHandle;
use util::{Ctx, LogItem};

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// 配置与日志
// ---------------------------------------------------------------------------

#[tauri::command]
fn catalog() -> Value {
    config::catalog()
}

#[tauri::command]
fn get_logs() -> Vec<LogItem> {
    util::log_backlog()
}

#[tauri::command]
fn clear_logs() {
    util::clear_logs();
}

#[tauri::command]
fn is_admin() -> bool {
    util::is_admin()
}

#[tauri::command(rename_all = "snake_case")]
async fn overview(app: AppHandle) -> Result<sysinfo::Overview, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        sysinfo::overview(&ctx)
    })
    .await
}

#[tauri::command]
async fn environment_report() -> Result<Value, String> {
    blocking(sysinfo::environment_report).await
}

// ---------------------------------------------------------------------------
// 优化 / 安装
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
async fn apply_tweaks(app: AppHandle, keys: Vec<String>, undo: bool) -> Result<Vec<tweaks::TweakOutcome>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        tweaks::apply_many(&ctx, &keys, undo)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn install_apps(
    app: AppHandle,
    keys: Vec<String>,
    manager: String,
    action: String,
) -> Result<Vec<apps::AppOutcome>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        apps::run_action(&ctx, &keys, &manager, &action)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn apps_installed(app: AppHandle, keys: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        apps::installed_keys(&ctx, &keys)
    })
    .await
}

// ---------------------------------------------------------------------------
// 更新
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
async fn updates_action(app: AppHandle, action: String) -> Result<updates::UpdateResult, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        updates::apply(&ctx, &action)
    })
    .await
}

// ---------------------------------------------------------------------------
// 安全清理
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
async fn entclean_detect(app: AppHandle, keys: Vec<String>) -> Result<Vec<entclean::ProductStatus>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        entclean::detect(&ctx, &keys)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn entclean_run(app: AppHandle, keys: Vec<String>, force: bool) -> Result<Vec<entclean::ProductStatus>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        entclean::clean(&ctx, &keys, force)
    })
    .await
}

// ---------------------------------------------------------------------------
// 磁盘
// ---------------------------------------------------------------------------

#[tauri::command]
async fn disk_scan(app: AppHandle) -> Result<Vec<disk::JunkItem>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        disk::scan_junk(&ctx)
    })
    .await
}

#[derive(Serialize)]
struct DiskCleanResult {
    freed: u64,
    freed_text: String,
    items: Vec<disk::JunkItem>,
}

#[tauri::command(rename_all = "snake_case")]
async fn disk_clean(app: AppHandle, ids: Vec<String>) -> Result<DiskCleanResult, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        let (freed, items) = disk::clean_junk(&ctx, &ids);
        DiskCleanResult { freed, freed_text: util::human_bytes(freed), items }
    })
    .await
}

#[tauri::command]
async fn disk_drives() -> Result<Vec<disk::DriveInfo>, String> {
    blocking(disk::drives).await
}

#[tauri::command(rename_all = "snake_case")]
async fn disk_analyze(app: AppHandle, path: String) -> Result<Vec<disk::DirEntrySize>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        ctx.info("Disk", format!("分析目录：{path}"));
        disk::analyze_dir(&path)
    })
    .await?
}

// ---------------------------------------------------------------------------
// 网络
// ---------------------------------------------------------------------------

#[tauri::command]
fn net_local_info() -> Value {
    net::local_info()
}

#[tauri::command(rename_all = "snake_case")]
async fn net_ping(app: AppHandle, host: String, count: u32) -> Result<String, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::ping(&ctx, &host, count)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_traceroute(app: AppHandle, host: String) -> Result<String, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::traceroute(&ctx, &host)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_port_scan(
    app: AppHandle,
    host: String,
    ports: String,
    timeout_ms: u64,
) -> Result<Vec<net::PortResult>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        let list = net::parse_ports(&ports);
        net::port_scan(&ctx, &host, &list, timeout_ms)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_lan_scan(app: AppHandle, subnet: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::lan_scan(&ctx, &subnet)
    })
    .await
}

#[tauri::command]
async fn net_tcp_sessions(app: AppHandle) -> Result<Vec<net::TcpSession>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::tcp_sessions(&ctx)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_dns_lookup(app: AppHandle, host: String) -> Result<Vec<String>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::dns_lookup(&ctx, &host)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_http_speed(app: AppHandle, url: String) -> Result<net::SpeedResult, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::http_speed(&ctx, &url)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn net_wol(app: AppHandle, mac: String) -> Result<(), String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::wake_on_lan(&ctx, &mac)
    })
    .await?
}

#[tauri::command]
async fn net_ip_calc(input: String) -> Result<net::IpCalcResult, String> {
    blocking(move || net::ip_calc(&input)).await?
}

#[tauri::command(rename_all = "snake_case")]
async fn net_dns_benchmark(app: AppHandle, domain: String) -> Result<Vec<net::DnsBenchRow>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        net::dns_benchmark(&ctx, &domain)
    })
    .await
}

// ---------------------------------------------------------------------------
// 装机体检
// ---------------------------------------------------------------------------

#[tauri::command]
async fn baseline_check(app: AppHandle) -> Result<Vec<baseline::CheckRow>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        ctx.info("Baseline", "开始装机体检…");
        let rows = baseline::run_check();
        ctx.info("Baseline", format!("体检完成，共 {} 项。", rows.len()));
        rows
    })
    .await
}

// ---------------------------------------------------------------------------
// 打印与共享
// ---------------------------------------------------------------------------

#[tauri::command]
fn printer_config() -> Value {
    printers::load_config()
}

#[tauri::command(rename_all = "snake_case")]
async fn printer_save_config(app: AppHandle, config: Value) -> Result<Value, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        printers::save_user_config(&ctx, &config)
    })
    .await?
}

#[tauri::command]
async fn printer_reset_config(app: AppHandle) -> Result<Value, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        printers::reset_user_config(&ctx)
    })
    .await
}

#[tauri::command]
fn printer_list() -> Vec<printers::PrinterItem> {
    printers::list_printers()
}

#[tauri::command(rename_all = "snake_case")]
async fn printer_set_default(app: AppHandle, name: String) -> Result<(), String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        printers::set_default(&ctx, &name)
    })
    .await?
}

#[tauri::command]
fn printer_shares() -> Vec<printers::ShareStatus> {
    printers::share_statuses()
}

#[tauri::command(rename_all = "snake_case")]
async fn printer_map_share(
    app: AppHandle,
    path: String,
    drive: String,
    user: String,
    pass: String,
) -> Result<String, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        printers::map_share(&ctx, printers::MapShareReq { path, drive, user, pass })
    })
    .await?
}

#[tauri::command(rename_all = "snake_case")]
async fn printer_unmap_share(app: AppHandle, drive: String) -> Result<String, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        printers::unmap_share(&ctx, printers::UnmapShareReq { drive })
    })
    .await?
}

// ---------------------------------------------------------------------------
// 功能组件 / AppX
// ---------------------------------------------------------------------------

#[tauri::command(rename_all = "snake_case")]
async fn feature_set(app: AppHandle, features: Vec<String>, enable: bool) -> Result<Vec<features::FeatureOutcome>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        features::set_features(&ctx, &features, enable)
    })
    .await
}

#[tauri::command]
async fn appx_list(app: AppHandle) -> Result<Vec<features::AppxInstalled>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        features::appx_list(&ctx)
    })
    .await
}

#[tauri::command(rename_all = "snake_case")]
async fn appx_remove(app: AppHandle, package_ids: Vec<String>) -> Result<Vec<features::FeatureOutcome>, String> {
    blocking(move || {
        let ctx = Ctx::new(app);
        features::appx_remove(&ctx, &package_ids)
    })
    .await
}

/// 命令行自检：`entops.exe --selftest`，不创建窗口，逐项验证后端数据与采集逻辑。
fn selftest() {
    let ctx = Ctx::headless();
    println!("admin: {}", util::is_admin());
    let cat = config::catalog();
    println!("catalog keys: {}", cat.as_object().map(|o| o.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default());
    let apps = config::applications();
    let tweaks = config::tweaks();
    println!("apps: {} tweaks: {} appx: {} feature: {} preset: {}", apps.as_object().map(|o| o.len()).unwrap_or(0), tweaks.as_object().map(|o| o.len()).unwrap_or(0), config::appx().as_object().map(|o| o.len()).unwrap_or(0), config::feature().as_object().map(|o| o.len()).unwrap_or(0), config::preset().as_object().map(|o| o.len()).unwrap_or(0));
    match serde_json::to_string(&sysinfo::overview(&ctx)) {
        Ok(s) => println!("overview: {}", s.chars().take(600).collect::<String>()),
        Err(e) => println!("overview error: {e}"),
    }
    for r in baseline::run_check() {
        println!("baseline [{}] {} => {} | {}", r.id, r.label, r.status, r.detail);
    }
    println!("drives: {}", disk::drives().iter().map(|d| format!("{} {}/{}", d.letter, d.free_text, d.total_text)).collect::<Vec<_>>().join(", "));
    match net::ip_calc("192.168.1.10/24") {
        Ok(r) => println!("ipcalc: {} {} hosts={} mask={}", r.network, r.broadcast, r.host_count, r.netmask),
        Err(e) => println!("ipcalc error: {e}"),
    }
    let printers = printers::list_printers();
    println!("printers: {}", printers.iter().map(|p| p.name.clone()).collect::<Vec<_>>().join(", "));
    for s in entclean::detect(&ctx, &[]) {
        println!("av: {} found={} evidence={}", s.name, s.found, s.evidence.join(" ; "));
    }
    println!("local adapters: {}", sysinfo::adapters().len());
    let script_res = script::run_script(&ctx, "selftest", "powercfg /list");
    println!("native script routing: {:?}", script_res);
    if std::env::args().any(|a| a == "--disk") {
        let t0 = std::time::Instant::now();
        let junk = disk::scan_junk(&ctx);
        println!("junk: {} categories in {:?}", junk.len(), t0.elapsed());
        for j in junk {
            println!("  {} {} files={} paths={}", j.name, j.size_text, j.files, j.paths);
        }
    }
    println!("selftest done");
}

/// 无界面运行：`entops.exe --preset Standard [--config selection.json]`
/// 与原 PowerShell 版 `-Preset` / `-Config` 的语义一致：预设先套用，配置在其基础上追加。
fn headless_run(preset: Option<String>, config_path: Option<String>) -> i32 {
    let ctx = Ctx::headless();
    let mut keys: Vec<String> = Vec::new();
    let pre = config::preset();
    if let Some(name) = &preset {
        match pre.get(name).and_then(|v| v.as_array()) {
            Some(arr) => {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        keys.push(s.to_string());
                    }
                }
                ctx.info("AutoRun", format!("Applying preset '{name}'."));
            }
            None => {
                let names: Vec<String> = pre.as_object().map(|o| o.keys().cloned().collect()).unwrap_or_default();
                eprintln!("不存在名为 '{name}' 的预设。可用预设：{}", names.join(", "));
                return 1;
            }
        }
    }
    if let Some(path) = &config_path {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("无法读取配置 {path}：{e}");
                return 1;
            }
        };
        match serde_json::from_str::<Value>(&text) {
            Ok(Value::Array(arr)) => {
                for v in arr {
                    if let Some(s) = v.as_str() {
                        if !keys.iter().any(|k| k == s) {
                            keys.push(s.to_string());
                        }
                    }
                }
            }
            Ok(Value::Object(map)) => {
                // 兼容旧版 WinUtil 配置
                for (k, v) in map {
                    if !(k.starts_with("WPFInstall") || k.starts_with("WPFTweaks") || k.starts_with("WPFToggle") || k.starts_with("WPFFeature") || k.starts_with("WPFAppx")) {
                        continue;
                    }
                    match v {
                        Value::Array(a) => for x in a {
                            if let Some(s) = x.as_str() {
                                keys.push(s.to_string());
                            }
                        },
                        Value::Object(o) => for s in o.keys() {
                            keys.push(s.clone());
                        },
                        _ => {}
                    }
                }
            }
            Err(e) => {
                eprintln!("配置解析失败：{e}");
                return 1;
            }
            Ok(_) => {
                eprintln!("配置格式不受支持：需要选择键组成的字符串数组，或旧版 WinUtil 对象。");
                return 1;
            }
        }
        ctx.info("AutoRun", format!("Importing selections from '{path}'."));
    }
    if keys.is_empty() && preset.is_none() && config_path.is_none() {
        eprintln!("没有可执行的选择。");
        return 1;
    }

    let apps_k: Vec<String> = keys.iter().filter(|k| k.starts_with("WPFInstall")).filter(|k| config::applications().get(k.as_str()).is_some()).cloned().collect();
    let tweaks_k: Vec<String> = keys.iter().filter(|k| k.starts_with("WPFTweak") || k.starts_with("WPFToggle")).filter(|k| config::tweaks().get(k.as_str()).is_some()).cloned().collect();
    let appx_k: Vec<String> = keys.iter().filter(|k| k.starts_with("WPFAppx")).filter(|k| config::appx().get(k.as_str()).is_some()).cloned().collect();
    let mut features: Vec<String> = Vec::new();
    for k in keys.iter().filter(|k| k.starts_with("WPFFeature")) {
        if let Some(entry) = config::feature().get(k.as_str()) {
            if let Some(arr) = entry.get("feature").and_then(|f| f.as_array()) {
                for f in arr {
                    if let Some(s) = f.as_str() {
                        features.push(s.to_string());
                    }
                }
            }
        }
    }
    let unknown = keys.len()
        - apps_k.len()
        - tweaks_k.len()
        - appx_k.len()
        - keys.iter().filter(|k| k.starts_with("WPFFeature")).count();
    if unknown > 0 {
        ctx.warn("AutoRun", format!("有 {unknown} 个选择键在当前版本中不存在，已跳过。"));
    }

    let mut errors = 0usize;
    if !tweaks_k.is_empty() {
        let out = tweaks::apply_many(&ctx, &tweaks_k, false);
        errors += out.iter().filter(|o| !o.ok).count();
        println!("Tweaks: {} applied, {} failed", out.len(), out.iter().filter(|o| !o.ok).count());
    }
    if !apps_k.is_empty() {
        let out = apps::run_action(&ctx, &apps_k, "winget", "Install");
        errors += out.iter().filter(|o| o.outcome == "Failed").count();
        println!("Apps: {}", out.iter().map(|o| format!("{}={}", o.package, o.outcome)).collect::<Vec<_>>().join(", "));
    }
    if !appx_k.is_empty() {
        let ids: Vec<String> = appx_k
            .iter()
            .filter_map(|k| config::appx().get(k.as_str()).and_then(|v| v.get("PackageId")).and_then(|p| p.as_str()).map(|s| s.to_string()))
            .collect();
        let out = features::appx_remove(&ctx, &ids);
        errors += out.iter().filter(|o| !o.ok).count();
    }
    if !features.is_empty() {
        let out = features::set_features(&ctx, &features, true);
        errors += out.iter().filter(|o| !o.ok).count();
    }
    println!("AutoRun 完成：{}", if errors == 0 { "全部成功".to_string() } else { format!("{errors} 项失败") });
    if errors == 0 { 0 } else { 1 }
}

fn parse_flag(args: &[String], flag: &str) -> Option<String> {
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == flag {
            return it.next().cloned();
        }
        if let Some(rest) = a.strip_prefix(&format!("{flag}=")) {
            return Some(rest.to_string());
        }
    }
    None
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--selftest") {
        selftest();
        return;
    }
    let preset = parse_flag(&args, "--preset");
    let cfg = parse_flag(&args, "--config");
    if preset.is_some() || cfg.is_some() {
        std::process::exit(headless_run(preset, cfg));
    }
    // 启动前先确定 WebView2 用户数据目录：默认放在 %LOCALAPPDATA%\com.entops.desktop\EBWebView，
    // 该目录创建失败时（受限目录、杀软拦截等）逐个回退到其它可写位置，避免程序静默退出。
    let webview_dir = prepare_webview_data_dir();
    install_startup_panic_hook();

    let setup_dir = webview_dir.clone();
    let run_res = tauri::Builder::default()
        .setup(move |app| {
            create_main_window(app, &setup_dir);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            catalog,
            get_logs,
            clear_logs,
            is_admin,
            overview,
            environment_report,
            apply_tweaks,
            install_apps,
            apps_installed,
            updates_action,
            entclean_detect,
            entclean_run,
            disk_scan,
            disk_clean,
            disk_drives,
            disk_analyze,
            net_local_info,
            net_ping,
            net_traceroute,
            net_port_scan,
            net_lan_scan,
            net_tcp_sessions,
            net_dns_lookup,
            net_http_speed,
            net_wol,
            net_ip_calc,
            net_dns_benchmark,
            baseline_check,
            printer_config,
            printer_save_config,
            printer_reset_config,
            printer_list,
            printer_set_default,
            printer_shares,
            printer_map_share,
            printer_unmap_share,
            feature_set,
            appx_list,
            appx_remove,
        ])
        .run(tauri::generate_context!());
    if let Err(e) = run_res {
        write_startup_log(&format!("tauri run failed: {e:?}"));
        show_fatal(
            "企业运维工具未能启动",
            &format!("程序初始化失败：{e}\n\n请把这段信息截图发给信息部。"),
        );
        std::process::exit(1);
    }
}

/// 启动期出错时弹出对话框（release 构建没有控制台，默认 panic 会直接静默退出）。
fn show_fatal(title: &str, message: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
    let to_w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (tw, mw) = (to_w(title), to_w(message));
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(mw.as_ptr()),
            PCWSTR(tw.as_ptr()),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn write_startup_log(line: &str) {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        candidates.push(std::path::PathBuf::from(la).join("EntOps-startup.log"));
    }
    candidates.push(std::env::temp_dir().join("EntOps-startup.log"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("EntOps-startup.log"));
        }
    }
    for p in candidates {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
            return;
        }
    }
}

fn install_startup_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!("{info}");
        write_startup_log(&format!("panic: {msg}"));
        if std::thread::current().name() == Some("main") {
            show_fatal(
                "企业运维工具未能启动",
                &format!("程序启动时遇到错误：

{msg}

请把这段信息截图发给信息部。"),
            );
        }
        default_hook(info);
    }));
}

/// 判断目录能否创建并写入（写入一个探测文件验证）。
fn dir_writable(dir: &std::path::Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(".write-probe");
    let ok = std::fs::write(&probe, b"ok").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// 依次尝试几个位置作为 WebView2 用户数据目录，返回第一个可写的。
fn prepare_webview_data_dir() -> std::path::PathBuf {
    let mut candidates: Vec<std::path::PathBuf> = Vec::new();
    // WebView2 会在给定的目录里再建一个 EBWebView 子目录，所以这里传的是上一层。
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        candidates.push(std::path::PathBuf::from(&la).join("com.entops.desktop"));
    }
    if let Ok(ra) = std::env::var("APPDATA") {
        candidates.push(std::path::PathBuf::from(ra).join("EntOps"));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("EntOpsData"));
        }
    }
    candidates.push(std::env::temp_dir().join("EntOps"));
    for c in &candidates {
        if dir_writable(c) {
            write_startup_log(&format!("webview data dir: {}", c.display()));
            return c.clone();
        }
    }
    candidates
        .into_iter()
        .next()
        .unwrap_or_else(|| std::env::temp_dir().join("EntOps"))
}

/// 在 setup 阶段手动创建主窗口：数据目录由我们自己决定，创建出错时能给出可见提示。
fn create_main_window(app: &tauri::App, data_dir: &std::path::Path) {
    let res = tauri::WebviewWindowBuilder::new(
        app,
        "main",
        tauri::WebviewUrl::App("index.html".into()),
    )
    .title("企业运维工具 EntOps（Rust 版）")
    .inner_size(1360.0, 860.0)
    .min_inner_size(1120.0, 700.0)
    .center()
    .data_directory(data_dir.to_path_buf())
    .build();
    if let Err(e) = res {
        write_startup_log(&format!("create_main_window failed: {e:?}"));
        show_fatal(
            "企业运维工具未能启动",
            &format!(
                "主窗口创建失败：{e}

数据目录：{}

请把这段信息截图发给信息部。",
                data_dir.display()
            ),
        );
        std::process::exit(1);
    }
}