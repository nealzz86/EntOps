//! 通用工具：日志上下文、环境变量展开、系统命令执行（带超时）。

use serde::Serialize;
use std::collections::HashMap;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------------------
// 日志
// ---------------------------------------------------------------------------

#[derive(Clone, Serialize)]
pub struct LogItem {
    pub time: String,
    pub level: String,
    pub component: String,
    pub message: String,
    pub detail: bool,
}

static LOGS: OnceLock<Mutex<Vec<LogItem>>> = OnceLock::new();

fn logs() -> &'static Mutex<Vec<LogItem>> {
    LOGS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn log_backlog() -> Vec<LogItem> {
    logs().lock().unwrap().clone()
}

pub fn clear_logs() {
    logs().lock().unwrap().clear();
}

const MAX_LOGS: usize = 4000;

#[derive(Clone)]
pub struct Ctx {
    pub app: Option<AppHandle>,
}

impl Ctx {
    pub fn new(app: AppHandle) -> Self {
        Self { app: Some(app) }
    }

    pub fn headless() -> Self {
        Self { app: None }
    }

    fn push(&self, level: &str, component: &str, message: &str, detail: bool) {
        let item = LogItem {
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            level: level.to_string(),
            component: component.to_string(),
            message: message.to_string(),
            detail,
        };
        {
            let mut buf = logs().lock().unwrap();
            buf.push(item.clone());
            if buf.len() > MAX_LOGS {
                let overflow = buf.len() - MAX_LOGS;
                buf.drain(0..overflow);
            }
        }
        if let Some(app) = &self.app {
            let _ = app.emit("entops://log", item);
        }
    }

    pub fn info(&self, component: &str, message: impl AsRef<str>) {
        self.push("INFO", component, message.as_ref(), false);
    }

    pub fn warn(&self, component: &str, message: impl AsRef<str>) {
        self.push("WARN", component, message.as_ref(), false);
    }

    pub fn error(&self, component: &str, message: impl AsRef<str>) {
        self.push("ERROR", component, message.as_ref(), false);
    }

    pub fn detail(&self, component: &str, message: impl AsRef<str>) {
        self.push("WARN", component, message.as_ref(), true);
    }

    pub fn progress(&self, percent: u32, status: &str) {
        if let Some(app) = &self.app {
            let _ = app.emit(
                "entops://progress",
                serde_json::json!({ "percent": percent, "status": status }),
            );
        }
    }

    pub fn emit(&self, event: &str, payload: serde_json::Value) {
        if let Some(app) = &self.app {
            let _ = app.emit(event, payload);
        }
    }
}

// ---------------------------------------------------------------------------
// 环境变量展开
// ---------------------------------------------------------------------------

fn env_lookup(name: &str) -> Option<String> {
    // 进程环境里统一按大写比对（Windows 环境变量不区分大小写）
    if let Ok(v) = std::env::var(name) {
        return Some(v);
    }
    let upper = name.to_ascii_uppercase();
    for (k, v) in std::env::vars() {
        if k.to_ascii_uppercase() == upper {
            return Some(v);
        }
    }
    // 常见别名：Tools 脚本里会直接写这些名字
    let alias = match upper.as_str() {
        "PF" => Some("ProgramFiles"),
        "PFX86" => Some("ProgramFiles(x86)"),
        "PD" => Some("ProgramData"),
        _ => None,
    };
    alias.and_then(|n| std::env::var(n).ok())
}

/// 展开 `%VAR%`、`$Env:VAR`、`$VAR` 形式的环境变量；`$PF/$PFX86/$PD` 作为脚本简写保留兼容。
pub fn expand_env(input: &str) -> String {
    let bytes: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        if c == '%' {
            if let Some(end) = (i + 1..bytes.len()).find(|&j| bytes[j] == '%') {
                let name: String = bytes[i + 1..end].iter().collect();
                if !name.is_empty() && !name.contains(' ') && !name.contains('\\') {
                    if let Some(v) = env_lookup(&name) {
                        out.push_str(&v);
                        i = end + 1;
                        continue;
                    }
                }
            }
            out.push(c);
            i += 1;
        } else if c == '$' {
            // $Env:NAME 或 $NAME
            let rest: String = bytes[i + 1..].iter().take(6).collect();
            if rest.len() >= 4 && rest[..4].eq_ignore_ascii_case("env:") {
                let mut j = i + 5;
                let start = j;
                while j < bytes.len() && (bytes[j].is_alphanumeric() || bytes[j] == '_' || bytes[j] == '(' || bytes[j] == ')') {
                    j += 1;
                }
                let name: String = bytes[start..j].iter().collect();
                if let Some(v) = env_lookup(&name) {
                    out.push_str(&v);
                    i = j;
                    continue;
                }
                out.push(c);
                i += 1;
                continue;
            }
            let mut j = i + 1;
            while j < bytes.len() && (bytes[j].is_alphanumeric() || bytes[j] == '_') {
                j += 1;
            }
            if j > i + 1 {
                let name: String = bytes[i + 1..j].iter().collect();
                if let Some(v) = env_lookup(&name) {
                    out.push_str(&v);
                    i = j;
                    continue;
                }
            }
            out.push(c);
            i += 1;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// 旧脚本里的简写（$PF/$PFX86/$PD 等由 PowerShell 以独立变量提供）
pub fn with_script_vars(input: &str) -> String {
    let mut s = input.to_string();
    let mut vars = script_vars();
    // 先替换长的简写（$PFX86 在 $PF 之前），否则会把 $PFX86 截成 "C:\Program FilesX86"
    vars.sort_by(|a, b| b.0.len().cmp(&a.0.len()));
    for (k, v) in vars {
        s = s.replace(&format!("$Env:{k}"), &v)
            .replace(&format!("$env:{k}"), &v)
            .replace(&format!("$ENV:{k}"), &v)
            .replace(&format!("${k}"), &v);
    }
    s
}

pub fn script_vars() -> Vec<(String, String)> {
    let mut vars: Vec<(String, String)> = vec![
        ("PFX86".into(),
            std::env::var("ProgramFiles(x86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into()),
        ),
        ("PF".into(), std::env::var("ProgramFiles").unwrap_or_else(|_| r"C:\Program Files".into())),
        (
            "PD".into(),
            std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into()),
        ),
        (
            "SystemRoot".into(),
            std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into()),
        ),
    ];
    // 避免和真正同名的环境变量重名冲突，仅保留脚本简写
    vars.retain(|(k, _)| std::env::var(k).is_err());
    vars
}

// ---------------------------------------------------------------------------
// 进程执行
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
pub struct CmdOut {
    pub code: i32,
    pub text: String,
    pub timed_out: bool,
}

/// 把命令行输出按 UTF-8 优先、GBK 兜底解码（中文 Windows 控制台默认 936）。
pub fn decode_console(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => {
            let (cow, _, _) = encoding_rs::GBK.decode(bytes);
            cow.to_string()
        }
    }
}

pub fn run_cmd(exe: &str, args: &[String], timeout_ms: u64) -> CmdOut {
    Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map(|mut child| {
            let mut out_pipe = child.stdout.take();
            let mut err_pipe = child.stderr.take();
            let t_out = std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(p) = out_pipe.as_mut() {
                    let _ = p.read_to_end(&mut buf);
                }
                buf
            });
            let t_err = std::thread::spawn(move || {
                let mut buf = Vec::new();
                if let Some(p) = err_pipe.as_mut() {
                    let _ = p.read_to_end(&mut buf);
                }
                buf
            });
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let mut timed_out = false;
            let mut code: i32 = -1;
            loop {
                match child.try_wait() {
                    Ok(Some(st)) => {
                        code = st.code().unwrap_or(-1);
                        break;
                    }
                    Ok(None) => {
                        if Instant::now() >= deadline {
                            timed_out = true;
                            let _ = child.kill();
                            let _ = child.wait();
                            code = -1;
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(40));
                    }
                    Err(_) => {
                        timed_out = true;
                        code = -1;
                        break;
                    }
                }
            }
            let o = t_out.join().unwrap_or_default();
            let e = t_err.join().unwrap_or_default();
            let mut text = decode_console(&o);
            let err_text = decode_console(&e);
            if !err_text.trim().is_empty() {
                if !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                text.push_str(&err_text);
            }
            CmdOut { code, text, timed_out }
        })
        .unwrap_or_else(|e| CmdOut {
            code: -1,
            text: format!("无法启动 {exe}：{e}"),
            timed_out: false,
        })
}

pub fn run_cmd_env(exe: &str, args: &[String], timeout_ms: u64, extra: &HashMap<String, String>) -> CmdOut {
    if extra.is_empty() {
        return run_cmd(exe, args, timeout_ms);
    }
    Command::new(exe)
        .args(args)
        .envs(extra)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map(|o| {
            let mut text = decode_console(&o.stdout);
            let err = decode_console(&o.stderr);
            if !err.trim().is_empty() {
                text.push_str(&err);
            }
            CmdOut { code: o.status.code().unwrap_or(-1), text, timed_out: false }
        })
        .unwrap_or_else(|e| CmdOut { code: -1, text: format!("无法启动 {exe}：{e}"), timed_out: false })
}

/// 拆分为 PowerShell 风格的参数（支持引号）。
pub fn split_args(input: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' | '\'' if quote.is_none() => quote = Some(c),
            '"' | '\'' if quote == Some(c) => quote = None,
            c if c.is_whitespace() && quote.is_none() => {
                if !cur.is_empty() {
                    args.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(c),
        }
    }
    if !cur.is_empty() {
        args.push(cur);
    }
    args
}

// ---------------------------------------------------------------------------
// 杂项
// ---------------------------------------------------------------------------

pub fn is_admin() -> bool {
    unsafe { windows::Win32::UI::Shell::IsUserAnAdmin().as_bool() }
}

pub fn human_bytes(n: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut idx = 0;
    while v >= 1024.0 && idx < UNITS.len() - 1 {
        v /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{n} B")
    } else {
        format!("{v:.2} {}", UNITS[idx])
    }
}