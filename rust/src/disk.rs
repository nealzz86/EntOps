//! 磁盘分析、垃圾清理与驱动器信息。

use crate::util::{expand_env, human_bytes, run_cmd, Ctx};
use serde::Serialize;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

#[derive(Clone)]
pub struct JunkDef {
    pub id: &'static str,
    pub name: &'static str,
    pub roots: Vec<String>,
    pub special: Option<&'static str>,
    pub takeown: bool,
}

const AI_CACHE_PARTS: [&str; 12] = [
    "Cache", "Code Cache", "GPUCache", "ShaderCache", "blob_storage", "CachedData", "logs", "log",
    "Crashpad", "CrashReports", "sentry", "Service Worker\\CacheStorage",
];

const AI_CHAT_APPS: [&str; 21] = [
    "CherryStudio", "Chatbox", "doubao", "Kimi", "TongyiQianWen", "tongyi", "yuanbao", "ima.copilot",
    "iFlytek", "Xinghuo", "MiniMax", "MiniMaxHub", "com.minimax.hub", "hermes-desktop",
    "anythingllm-desktop", "dd-doc", "ichat", "JianyingPro\\User Data", "WPS AI", "Coze", "codefuse",
];

const AI_CODER_APPS: [&str; 20] = [
    "Cursor", "Trae", "Trae CN", "TRAE SOLO CN", "Windsurf", "Qoder", "Qoder CN", "QoderCN",
    "QoderWork CN", "CodeBuddy", "CodeBuddyExtension", "WorkBuddy", "WorkBuddyExtension", "ZCode",
    "Lingma", "通义灵码", "Comate", "Fitten Code", "Void", "Roo Code",
];

const LOCAL_SKIP_TOP: [&str; 22] = [
    "Programs", "Packages", "Comms", "ConnectedDevicesPackages", "Microsoft", "Temp", "CrashDumps",
    "D3DSCache", "pip", "npm-cache", "pnpm-store", "pnpm-cache", "Yarn", "uv", "node-gyp",
    "ms-playwright", "pyppeteer", "Application Data", "History", "Temporary Internet Files",
    "INetCache", "ConnectedDevicesPlatform",
];

const LOCAL_CACHE_PARTS: [&str; 16] = [
    "Cache", "Code Cache", "GPUCache", "GrShaderCache", "ShaderCache", "CachedData",
    "CachedExtensions", "blob_storage", "logs", "log", "tmp", "temp", "Crashpad", "CrashReports",
    "sentry", "SquirrelTemp",
];

fn ai_roots(apps: &[&str]) -> Vec<String> {
    let bases = ["%APPDATA%", "%LOCALAPPDATA%"];
    let mut roots = Vec::new();
    for app in apps {
        for base in bases {
            for part in AI_CACHE_PARTS {
                roots.push(format!("{base}\\{app}\\{part}"));
            }
        }
    }
    roots
}

fn local_cache_roots() -> Vec<String> {
    let base = expand_env("%LOCALAPPDATA%");
    let mut roots = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&base) {
        for e in rd.flatten() {
            let Ok(meta) = e.metadata() else { continue };
            if !meta.is_dir() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if LOCAL_SKIP_TOP.iter().any(|s| s.eq_ignore_ascii_case(&name))
                || name.to_lowercase().ends_with("-updater")
            {
                continue;
            }
            for part in LOCAL_CACHE_PARTS {
                roots.push(format!("{base}\\{name}\\{part}"));
            }
        }
    }
    if roots.is_empty() {
        for part in LOCAL_CACHE_PARTS {
            roots.push(format!("{base}\\*\\{part}"));
        }
    }
    roots
}

pub fn junk_defs() -> Vec<JunkDef> {
    let s = |x: &str| x.split('|').map(|i| i.to_string()).collect::<Vec<_>>();
    vec![
        JunkDef { id: "TempUser", name: "用户临时文件", roots: s("%TEMP%"), special: None, takeown: false },
        JunkDef { id: "TempSys", name: "系统临时文件", roots: s("%SystemRoot%\\Temp"), special: None, takeown: false },
        JunkDef { id: "Recycle", name: "回收站", roots: vec![], special: Some("Recycle"), takeown: false },
        JunkDef { id: "Update", name: "Windows 更新缓存", roots: s("%SystemRoot%\\SoftwareDistribution\\Download"), special: Some("Update"), takeown: false },
        JunkDef {
            id: "Browser", name: "浏览器缓存",
            roots: s("%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Cache|%LOCALAPPDATA%\\Google\\Chrome\\User Data\\*\\Code Cache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Cache|%LOCALAPPDATA%\\Microsoft\\Edge\\User Data\\*\\Code Cache"),
            special: None, takeown: false,
        },
        JunkDef {
            id: "Dumps", name: "崩溃转储与错误报告",
            roots: s("%LOCALAPPDATA%\\CrashDumps|%SystemRoot%\\Minidump|%ProgramData%\\Microsoft\\Windows\\WER\\ReportQueue|%ProgramData%\\Microsoft\\Windows\\WER\\ReportArchive|%LOCALAPPDATA%\\Microsoft\\Windows\\WER\\ReportQueue|%LOCALAPPDATA%\\Microsoft\\Windows\\WER\\ReportArchive|%LOCALAPPDATA%\\Microsoft\\Windows\\WER\\Temp"),
            special: None, takeown: false,
        },
        JunkDef { id: "Thumb", name: "缩略图缓存", roots: s("%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer"), special: None, takeown: false },
        JunkDef { id: "Shaders", name: "DirectX 着色器缓存", roots: s("%LOCALAPPDATA%\\D3DSCache"), special: None, takeown: false },
        JunkDef {
            id: "WeChat", name: "微信/企业微信缓存",
            roots: s("%USERPROFILE%\\Documents\\WeChat Files\\*\\FileStorage\\Cache|%USERPROFILE%\\Documents\\WeChat Files\\*\\FileStorage\\Temp|%USERPROFILE%\\Documents\\xwechat_files\\*\\cache|%APPDATA%\\Tencent\\WXWork\\Cache|%APPDATA%\\Tencent\\WXWork\\Temp"),
            special: None, takeown: false,
        },
        JunkDef {
            id: "Ding", name: "钉钉日志缓存",
            roots: s("%APPDATA%\\DingTalk\\log|%APPDATA%\\DingTalk\\*\\log|%APPDATA%\\DingTalk\\*\\snapshot|%LOCALAPPDATA%\\DingTalk\\log"),
            special: None, takeown: false,
        },
        JunkDef {
            id: "Wps", name: "WPS 自动备份",
            roots: s("%APPDATA%\\kingsoft\\office6\\backup|%LOCALAPPDATA%\\kingsoft\\office6\\backup"),
            special: None, takeown: false,
        },
        JunkDef { id: "WinOld", name: "Windows.old 升级残留", roots: s("%SystemDrive%\\Windows.old"), special: None, takeown: true },
        JunkDef { id: "AiChat", name: "AI 客户端缓存", roots: ai_roots(&AI_CHAT_APPS), special: None, takeown: false },
        JunkDef { id: "AiCoder", name: "AI 编程工具缓存", roots: ai_roots(&AI_CODER_APPS), special: None, takeown: false },
        JunkDef { id: "AiUpdater", name: "应用更新安装包残留", roots: s("%LOCALAPPDATA%\\*-updater\\pending"), special: None, takeown: false },
        JunkDef {
            id: "AiModels", name: "本地大模型文件",
            roots: s("%USERPROFILE%\\.ollama\\models|%USERPROFILE%\\.lmstudio\\models|%USERPROFILE%\\.lms\\models|%USERPROFILE%\\.cache\\huggingface|%USERPROFILE%\\.cache\\modelscope|%USERPROFILE%\\.ModelScope\\hub"),
            special: None, takeown: false,
        },
        JunkDef { id: "LocalCache", name: "AppData\\Local 应用缓存", roots: local_cache_roots(), special: None, takeown: false },
        JunkDef {
            id: "LocalNet", name: "系统与远程桌面缓存",
            roots: s("%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache|%LOCALAPPDATA%\\Microsoft\\Windows\\Temporary Internet Files|%LOCALAPPDATA%\\Microsoft\\Terminal Server Client\\Cache|%LOCALAPPDATA%\\Microsoft\\Windows\\History"),
            special: None, takeown: false,
        },
        JunkDef {
            id: "LocalDev", name: "开发与自动化缓存",
            roots: s("%LOCALAPPDATA%\\pip\\cache|%LOCALAPPDATA%\\npm-cache|%LOCALAPPDATA%\\pnpm-store|%LOCALAPPDATA%\\pnpm-cache|%LOCALAPPDATA%\\uv\\cache|%LOCALAPPDATA%\\node-gyp\\Cache|%LOCALAPPDATA%\\Microsoft\\NuGet|%LOCALAPPDATA%\\ms-playwright|%LOCALAPPDATA%\\pyppeteer"),
            special: None, takeown: false,
        },
    ]
}

fn wildcard_match(name: &str, pat: &str) -> bool {
    // 简单 '*' 通配（大小写不敏感）
    let n = name.to_lowercase();
    let p = pat.to_lowercase();
    if !p.contains('*') {
        return n == p;
    }
    let parts: Vec<&str> = p.split('*').collect();
    let mut pos = 0usize;
    for (i, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if i == 0 {
            if !n[pos..].starts_with(part) {
                return false;
            }
            pos += part.len();
        } else if i == parts.len() - 1 {
            if !n.ends_with(part) || n.len() < pos + part.len() {
                return false;
            }
        } else if let Some(found) = n[pos..].find(part) {
            pos += found + part.len();
        } else {
            return false;
        }
    }
    true
}

/// 把含 `*` 的路径模式展开为实际存在的路径。
pub fn expand_pattern(pattern: &str) -> Vec<PathBuf> {
    let expanded = expand_env(pattern);
    let mut candidates: Vec<PathBuf> = vec![PathBuf::from(expanded)];
    for _ in 0..8 {
        let mut next = Vec::new();
        let mut had_wildcard = false;
        for cand in candidates {
            let s = cand.to_string_lossy().to_string();
            if !s.contains('*') {
                next.push(cand);
                continue;
            }
            had_wildcard = true;
            let idx = s.find('*').unwrap();
            let (dir_part, _) = (s[..idx].trim_end_matches('\\'), &s[idx..]);
            let dir = if dir_part.is_empty() { PathBuf::from(".") } else { PathBuf::from(dir_part) };
            // 找到包含星号的那一段
            let full_components: Vec<&str> = s.split('\\').collect();
            let star_pos = full_components.iter().position(|c| c.contains('*'));
            let Some(sp) = star_pos else { continue };
            let prefix = full_components[..sp].join("\\");
            let seg = full_components[sp];
            let rest = full_components[sp + 1..].join("\\");
            let read_from = if prefix.is_empty() { PathBuf::from(".") } else { PathBuf::from(&prefix) };
            if let Ok(rd) = std::fs::read_dir(&read_from) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if wildcard_match(&name, seg) {
                        let mut np = e.path();
                        if !rest.is_empty() {
                            np = np.join(&rest);
                        }
                        next.push(np);
                    }
                }
            }
            let _ = dir;
        }
        candidates = next;
        if !had_wildcard {
            break;
        }
    }
    candidates.into_iter().filter(|p| p.exists()).collect()
}

fn dir_size(path: &Path) -> (u64, u64, u64) {
    // 返回 (字节数, 文件数, 目录数)
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut dirs = 0u64;
    let mut walker = WalkDir::new(path).follow_links(false).into_iter();
    while let Some(entry) = walker.next() {
        let Ok(e) = entry else { continue };
        if e.path() == path {
            continue;
        }
        if e.file_type().is_file() {
            files += 1;
            bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
        } else if e.file_type().is_dir() {
            dirs += 1;
        }
    }
    (bytes, files, dirs)
}

#[derive(Serialize, Clone)]
pub struct JunkItem {
    pub id: String,
    pub name: String,
    pub bytes: u64,
    pub size_text: String,
    pub files: u64,
    pub paths: usize,
}

fn recycle_size() -> (u64, u64) {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, i64Size: 0, i64NumItems: 0 };
    unsafe {
        if SHQueryRecycleBinW(windows::core::PCWSTR::null(), &mut info).is_ok() {
            return (info.i64Size.max(0) as u64, info.i64NumItems.max(0) as u64);
        }
    }
    (0, 0)
}

pub fn scan_junk(ctx: &Ctx) -> Vec<JunkItem> {
    let defs = junk_defs();
    let mut out = Vec::new();
    for (i, def) in defs.iter().enumerate() {
        ctx.progress(((i as f64 / defs.len() as f64) * 100.0) as u32, &format!("正在统计 {}", def.name));
        let mut bytes = 0u64;
        let mut files = 0u64;
        let mut paths = 0usize;
        if def.special == Some("Recycle") {
            let (b, n) = recycle_size();
            bytes = b;
            files = n;
        } else {
            for pattern in &def.roots {
                for p in expand_pattern(pattern) {
                    let (b, f, _) = dir_size(&p);
                    bytes += b;
                    files += f;
                    paths += 1;
                }
            }
        }
        out.push(JunkItem {
            id: def.id.to_string(),
            name: def.name.to_string(),
            bytes,
            size_text: human_bytes(bytes),
            files,
            paths,
        });
    }
    ctx.progress(100, "垃圾扫描完成");
    out
}

fn clean_dir_contents(path: &Path, takeown: bool, ctx: &Ctx) -> u64 {
    if !path.exists() {
        return 0;
    }
    let before = dir_size(path).0;
    if takeown {
        let ps = path.to_string_lossy().to_string();
        let _ = run_cmd("takeown.exe", &["/f".into(), ps.clone(), "/r".into(), "/d".into(), "y".into()], 300_000);
        let _ = run_cmd(
            "icacls.exe",
            &[ps.clone(), "/grant".into(), "*S-1-5-32-544:F".into(), "/T".into(), "/C".into(), "/Q".into()],
            300_000,
        );
        let _ = std::fs::remove_dir_all(path);
        if path.exists() {
            let _ = run_cmd("cmd.exe", &["/c".into(), "rd".into(), "/s".into(), "/q".into(), ps.clone()], 300_000);
        }
        return before;
    }
    if let Ok(rd) = std::fs::read_dir(path) {
        for e in rd.flatten() {
            let p = e.path();
            let res = if p.is_dir() {
                std::fs::remove_dir_all(&p)
            } else {
                std::fs::remove_file(&p)
            };
            if let Err(err) = res {
                if ctx.app.is_some() {
                    // 被占用的文件很常见，不逐条刷屏
                    let _ = err;
                }
            }
        }
    }
    before
}

pub fn clean_junk(ctx: &Ctx, ids: &[String]) -> (u64, Vec<JunkItem>) {
    let defs = junk_defs();
    let selected: Vec<&JunkDef> = defs
        .iter()
        .filter(|d| ids.is_empty() || ids.contains(&d.id.to_string()))
        .collect();
    let mut freed = 0u64;
    for (i, def) in selected.iter().enumerate() {
        ctx.progress(((i as f64 / selected.len().max(1) as f64) * 100.0) as u32, &format!("正在清理 {}", def.name));
        if def.special == Some("Recycle") {
            use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
            let (before, _) = recycle_size();
            unsafe {
                let _ = SHEmptyRecycleBinW(
                    None,
                    windows::core::PCWSTR::null(),
                    SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND,
                );
            }
            freed += before;
            ctx.info("Disk", format!("已清空回收站（约 {}）", human_bytes(before)));
            continue;
        }
        if def.special == Some("Update") {
            // 先尝试停一下更新服务，尽量让缓存文件可删
            let _ = run_cmd("net.exe", &["stop".into(), "wuauserv".into()], 15000);
        }
        let mut def_freed = 0u64;
        for pattern in &def.roots {
            for p in expand_pattern(pattern) {
                def_freed += clean_dir_contents(&p, def.takeown, ctx);
            }
        }
        freed += def_freed;
        ctx.info("Disk", format!("已清理 {}，释放约 {}", def.name, human_bytes(def_freed)));
    }
    ctx.progress(100, "清理完成");
    let rescan = scan_junk(ctx);
    (freed, rescan)
}

// ---------------------------------------------------------------------------
// 驱动器与目录分析
// ---------------------------------------------------------------------------

#[derive(Serialize, Clone)]
pub struct DriveInfo {
    pub letter: String,
    pub label: String,
    pub total: u64,
    pub free: u64,
    pub used: u64,
    pub total_text: String,
    pub free_text: String,
    pub used_text: String,
    pub percent_used: u32,
}

pub fn drives() -> Vec<DriveInfo> {
    let mask = unsafe { windows::Win32::Storage::FileSystem::GetLogicalDrives() };
    let mut out = Vec::new();
    for (i, ch) in ('A'..='Z').enumerate() {
        if mask & (1 << i) == 0 {
            continue;
        }
        let root = format!("{ch}:\\");
        let wide: Vec<u16> = root.encode_utf16().chain(Some(0)).collect();
        let mut free_avail = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok = unsafe {
            windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                windows::core::PCWSTR(wide.as_ptr()),
                Some(&mut free_avail),
                Some(&mut total),
                Some(&mut total_free),
            )
        }
        .is_ok();
        if !ok || total == 0 {
            continue;
        }
        let used = total.saturating_sub(total_free);
        out.push(DriveInfo {
            letter: root.clone(),
            label: format!("本地磁盘 ({ch}:)"),
            total,
            free: total_free,
            used,
            total_text: human_bytes(total),
            free_text: human_bytes(total_free),
            used_text: human_bytes(used),
            percent_used: ((used as f64 / total as f64) * 100.0) as u32,
        });
    }
    out
}

#[derive(Serialize, Clone)]
pub struct DirEntrySize {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub bytes: u64,
    pub size_text: String,
    pub files: u64,
}

pub fn analyze_dir(path: &str) -> Result<Vec<DirEntrySize>, String> {
    let root = Path::new(path);
    if !root.exists() {
        return Err(format!("路径不存在：{path}"));
    }
    let mut out = Vec::new();
    let rd = std::fs::read_dir(root).map_err(|e| format!("读取目录失败：{e}"))?;
    for e in rd.flatten() {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        let meta = match e.metadata() {
            Ok(m) => m,
            Err(_) => continue,
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        let (bytes, files) = if meta.is_dir() {
            let (b, f, _) = dir_size(&p);
            (b, f)
        } else {
            (meta.len(), 1)
        };
        out.push(DirEntrySize {
            name,
            path: p.to_string_lossy().to_string(),
            is_dir: meta.is_dir(),
            bytes,
            size_text: human_bytes(bytes),
            files,
        });
    }
    out.sort_by(|a, b| b.bytes.cmp(&a.bytes));
    out.truncate(60);
    Ok(out)
}