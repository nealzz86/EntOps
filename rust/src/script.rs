//! 执行配置里携带的“脚本片段”。
//!
//! 简单的外部命令（powercfg / icacls / dism / netsh …）由 Rust 直接调用目标可执行文件；
//! 只有确实无法等价拆成命令行的 PowerShell 片段（例如引用 Appx cmdlet 的段落）才回退到
//! 系统自带的 Windows PowerShell 作为兼容执行器，行为与原脚本保持一致。

use crate::util::{expand_env, run_cmd, split_args, with_script_vars, Ctx};
use std::path::PathBuf;

const NATIVE_EXES: &[&str] = &[
    "powercfg", "powercfg.exe", "icacls", "icacls.exe", "bcdedit", "bcdedit.exe", "schtasks",
    "schtasks.exe", "netsh", "dism", "dism.exe", "sc", "sc.exe", "reg", "reg.exe", "fsutil",
    "fsutil.exe", "cleanmgr", "cleanmgr.exe", "takeown", "takeown.exe", "rd", "rd.exe", "del",
    "wusa", "wusa.exe", "taskkill", "taskkill.exe", "choco", "choco.exe", "winget", "winget.exe",
    "cmd", "cmd.exe", "curl", "curl.exe", "nslookup", "nslookup.exe", "shutdown", "shutdown.exe",
];

/// 广播 WM_SETTINGCHANGE，让资源管理器等外壳程序刷新设置（对应 Invoke-WinUtilExplorerUpdate）。
pub fn broadcast_setting_change() {
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    let msg = windows::core::w!("Environment");
    unsafe {
        let mut result: usize = 0;
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            windows::Win32::Foundation::WPARAM(0),
            windows::Win32::Foundation::LPARAM(msg.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            2000,
            Some(&mut result as *mut usize),
        );
    }
}

fn is_native_line(line: &str) -> bool {
    let t = line.trim();
    let first = t.split_whitespace().next().unwrap_or("");
    let first = first.trim_matches('&').trim_matches('"');
    NATIVE_EXES.iter().any(|x| x.eq_ignore_ascii_case(first))
}

fn has_ps_syntax(lines: &[String]) -> bool {
    lines.iter().any(|l| {
        let t = l.trim();
        t.contains('|')
            || t.contains("$(")
            || t.contains("@{")
            || t.contains("`")
            || t.contains(";")
            || t.starts_with("if")
            || t.starts_with("if(")
            || t.starts_with("foreach")
            || t.starts_with("&")
            || t.contains("-and ")
            || t.contains("-or ")
            || t.starts_with("try")
    })
}

fn run_native_line(ctx: &Ctx, key: &str, line: &str) -> Result<(), String> {
    let expanded = expand_env(line);
    let parts = split_args(&expanded);
    if parts.is_empty() {
        return Ok(());
    }
    let exe = &parts[0];
    let args = &parts[1..];
    ctx.info("Script", format!("[{key}] 执行 {exe} {}", args.join(" ")));
    let out = run_cmd(exe, args, 120_000);
    if out.code != 0 {
        let tail = out.text.trim();
        if !tail.is_empty() {
            ctx.detail("Script", tail.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"));
        }
        return Err(format!("[{key}] {exe} 退出码 {}", out.code));
    }
    Ok(())
}

fn run_powershell(ctx: &Ctx, key: &str, script: &str) -> Result<(), String> {
    let file = temp_script_path();
    // 带 BOM 的 UTF-8，避免 Windows PowerShell 5.1 把无 BOM 文件按 ANSI 读
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(script.as_bytes());
    std::fs::write(&file, bytes).map_err(|e| format!("写入临时脚本失败：{e}"))?;
    ctx.info("Script", format!("[{key}] 通过 PowerShell 兼容执行 {script_len} 字节脚本", script_len = script.len()));
    let args = vec![
        "-NoProfile".to_string(),
        "-NonInteractive".to_string(),
        "-ExecutionPolicy".to_string(),
        "Bypass".to_string(),
        "-File".to_string(),
        file.to_string_lossy().to_string(),
    ];
    let out = run_cmd("powershell.exe", &args, 180_000);
    let _ = std::fs::remove_file(&file);
    if out.code != 0 {
        for line in out.text.lines().filter(|l| !l.trim().is_empty()).take(8) {
            ctx.detail("Script", format!("[{key}] {line}"));
        }
        return Err(format!("[{key}] PowerShell 片段退出码 {}", out.code));
    }
    Ok(())
}

fn temp_script_path() -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    std::env::temp_dir().join(format!("entops-script-{}-{n}.ps1", std::process::id()))
}

pub fn run_script(ctx: &Ctx, key: &str, script: &str) -> Result<(), String> {
    let script = with_script_vars(script);
    // 去掉纯注释行与依赖界面刷新函数的行（由 Rust 侧广播消息完成）
    let mut lines: Vec<String> = Vec::new();
    let mut need_refresh = false;
    for raw in script.lines() {
        let t = raw.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        if t.starts_with("Invoke-WinUtilExplorerUpdate") {
            need_refresh = true;
            continue;
        }
        lines.push(t.to_string());
    }
    if need_refresh {
        broadcast_setting_change();
    }
    if lines.is_empty() {
        return Ok(());
    }

    if !has_ps_syntax(&lines) && lines.iter().all(|l| is_native_line(l)) {
        let mut errs = Vec::new();
        for l in &lines {
            if let Err(e) = run_native_line(ctx, key, l) {
                errs.push(e);
            }
        }
        return if errs.is_empty() { Ok(()) } else { Err(errs.join("；")) };
    }

    run_powershell(ctx, key, &script)
}