//! 本机信息采集（Windows API + 注册表 + 少量系统命令）。

use crate::disk::{drives, DriveInfo};
use crate::registry;
use crate::service;
use crate::util::{human_bytes, run_cmd, Ctx};
use serde::Serialize;

#[derive(Serialize, Clone)]
pub struct AdapterInfo {
    pub name: String,
    pub description: String,
    pub ip: String,
    pub mask: String,
    pub gateway: String,
    pub dhcp: bool,
    pub dhcp_server: String,
    pub mac: String,
}

fn c_array16(raw: &[i8; 16]) -> String {
    let bytes: Vec<u8> = raw.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
    String::from_utf8_lossy(&bytes).trim().to_string()
}

fn ip_addr_string(list: &windows::Win32::NetworkManagement::IpHelper::IP_ADDR_STRING) -> (String, String) {
    (
        c_array16(&list.IpAddress.String),
        c_array16(&list.IpMask.String),
    )
}

/// 枚举本机 IPv4 网卡信息（GetAdaptersInfo）。
pub fn adapters() -> Vec<AdapterInfo> {
    use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersInfo, IP_ADAPTER_INFO};
    let mut out = Vec::new();
    unsafe {
        let mut size: u32 = 0;
        GetAdaptersInfo(None, &mut size);
        if size == 0 {
            return out;
        }
        let mut buf: Vec<u8> = vec![0; size as usize];
        let ret = GetAdaptersInfo(Some(buf.as_mut_ptr() as *mut IP_ADAPTER_INFO), &mut size);
        if ret != 0 {
            return out;
        }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_INFO;
        while !cur.is_null() {
            let a = &*cur;
            let desc_bytes: Vec<u8> = a.Description.iter().take_while(|&&c| c != 0).map(|&c| c as u8).collect();
            let description = String::from_utf8_lossy(&desc_bytes).trim().to_string();
            let (ip, mask) = ip_addr_string(&a.IpAddressList);
            let (gateway, _) = ip_addr_string(&a.GatewayList);
            let (dhcp_server, _) = ip_addr_string(&a.DhcpServer);
            let mac = (0..a.AddressLength.min(8) as usize)
                .map(|i| format!("{:02X}", a.Address[i]))
                .collect::<Vec<_>>()
                .join("-");
            let name = description
                .split(' ')
                .take(3)
                .collect::<Vec<_>>()
                .join(" ");
            out.push(AdapterInfo {
                name: if name.is_empty() { description.clone() } else { name },
                description,
                ip,
                mask,
                gateway,
                dhcp: a.DhcpEnabled != 0,
                dhcp_server,
                mac,
            });
            cur = a.Next;
        }
    }
    out
}

/// 当前活动网卡（有 IPv4 地址、非回环/APIPA）的第一条 IP。
pub fn primary_ip() -> String {
    adapters()
        .into_iter()
        .find(|a| !a.ip.is_empty() && !a.ip.starts_with("127.") && !a.ip.starts_with("169.254."))
        .map(|a| a.ip)
        .unwrap_or_default()
}

pub fn computer_name() -> String {
    use windows::Win32::System::SystemInformation::{GetComputerNameExW, ComputerNameNetBIOS};
    let mut buf = [0u16; 256];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        GetComputerNameExW(
            ComputerNameNetBIOS,
            Some(windows::core::PWSTR(buf.as_mut_ptr())),
            &mut size,
        )
        .is_ok()
    };
    if ok && size > 0 {
        String::from_utf16_lossy(&buf[..size as usize])
    } else {
        std::env::var("COMPUTERNAME").unwrap_or_default()
    }
}

pub fn user_name() -> String {
    if let Ok(u) = std::env::var("USERNAME") {
        if !u.is_empty() {
            return u;
        }
    }
    std::env::var("USERPROFILE")
        .ok()
        .and_then(|p| p.rsplit('\\').next().map(|s| s.to_string()))
        .unwrap_or_default()
}

#[derive(Serialize, Clone)]
pub struct OsInfo {
    pub product_name: String,
    pub display_version: String,
    pub build: String,
    pub ubr: u32,
    pub arch: String,
}

pub fn os_info() -> OsInfo {
    let base = r"HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let product_name = registry::get_string(base, "ProductName").unwrap_or_default();
    let display_version = registry::get_string(base, "DisplayVersion")
        .or_else(|| registry::get_string(base, "ReleaseId"))
        .unwrap_or_default();
    let build = registry::get_string(base, "CurrentBuild").unwrap_or_default();
    let ubr = registry::get_dword(base, "UBR").unwrap_or(0);
    let arch = std::env::var("PROCESSOR_ARCHITECTURE").unwrap_or_else(|_| "AMD64".into());
    OsInfo {
        product_name,
        display_version,
        build: if ubr > 0 { format!("{build}.{ubr}") } else { build },
        ubr,
        arch,
    }
}

pub fn cpu_model() -> String {
    registry::get_string(r"HKLM:\HARDWARE\DESCRIPTION\System\CentralProcessor\0", "ProcessorNameString")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn cpu_cores() -> u32 {
    std::env::var("NUMBER_OF_PROCESSORS").ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}

#[derive(Clone, Copy, Serialize)]
pub struct MemInfo {
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub percent_used: u32,
}

pub fn mem_info() -> Option<MemInfo> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut st = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe {
        GlobalMemoryStatusEx(&mut st).ok()?;
    }
    let total = st.ullTotalPhys;
    let avail = st.ullAvailPhys;
    Some(MemInfo {
        total_bytes: total,
        used_bytes: total.saturating_sub(avail),
        percent_used: st.dwMemoryLoad,
    })
}

pub fn uptime_text() -> String {
    use windows::Win32::System::SystemInformation::GetTickCount64;
    let ms = unsafe { GetTickCount64() };
    let secs = ms / 1000;
    let days = secs / 86400;
    let hours = (secs % 86400) / 3600;
    let mins = (secs % 3600) / 60;
    if days > 0 {
        format!("{days} 天 {hours} 小时 {mins} 分")
    } else {
        format!("{hours} 小时 {mins} 分")
    }
}

pub fn time_zone_id() -> String {
    registry::get_string(r"HKLM:\SYSTEM\CurrentControlSet\Control\TimeZoneInformation", "TimeZoneKeyName")
        .unwrap_or_default()
}

/// (是否加域, 域名或工作组名)
pub fn domain_info() -> (bool, String) {
    let comp = computer_name().to_uppercase();
    let user_domain = std::env::var("USERDOMAIN").unwrap_or_default();
    if !user_domain.is_empty() && !user_domain.eq_ignore_ascii_case(&comp) {
        (true, user_domain)
    } else {
        (false, "WORKGROUP".to_string())
    }
}

pub fn power_scheme() -> (String, String) {
    let out = run_cmd("powercfg.exe", &["/getactivescheme".into()], 8000);
    let text = out.text;
    let mut guid = String::new();
    let mut name = String::new();
    // 形如：电源方案 GUID: 381b4222-f694-41f0-9685-ff5bb260df2e  (平衡)
    for tok in text.split(|c: char| c.is_whitespace() || c == ':') {
        let t = tok.trim();
        let bytes = t.as_bytes();
        if bytes.len() == 36 && bytes[8] == b'-' && bytes[13] == b'-' && bytes[18] == b'-' && bytes[23] == b'-' {
            guid = t.to_lowercase();
        }
    }
    if let Some(open) = text.find('(') {
        if let Some(close) = text.rfind(')') {
            if close > open {
                name = text[open + 1..close].trim().to_string();
            }
        }
    }
    (guid, name)
}

/// 与 Get-WinUtilBaselineUpdatePolicy 一致。
pub fn update_policy() -> (bool, bool) {
    let au = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU";
    let mut managed = false;
    let mut disabled = false;
    if registry::key_exists(au) {
        managed = registry::value_exists(au, "WUServer")
            || registry::value_exists(au, "UseWUServer")
            || registry::value_exists(r"HKLM:\SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate", "WUServer");
        disabled = registry::get_dword(au, "NoAutoUpdate") == Some(1);
    }
    if !managed && registry::key_exists(r"HKLM:\SOFTWARE\Microsoft\PolicyManager\current\device\Update") {
        managed = true;
    }
    (managed, disabled)
}

pub fn defender_enabled() -> Option<bool> {
    // WinDefend 未运行时通常是被第三方杀软接管，状态不可判定
    if service::state("WinDefend").as_deref() != Some("Running") {
        return None;
    }
    let policy = r"HKLM:\SOFTWARE\Policies\Microsoft\Windows Defender";
    if registry::get_dword(policy, "DisableAntiSpyware") == Some(1) {
        return Some(false);
    }
    let rt = r"HKLM:\SOFTWARE\Microsoft\Windows Defender\Real-Time Protection";
    if registry::get_dword(rt, "DisableRealtimeMonitoring") == Some(1) {
        return Some(false);
    }
    Some(true)
}

pub fn pending_reboot() -> Option<bool> {
    let p1 = r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Component Based Servicing\RebootPending";
    let p2 = r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\WindowsUpdate\Auto Update\RebootRequired";
    let p3 = r"HKLM:\SYSTEM\CurrentControlSet\Control\Session Manager";
    let op = registry::get_raw(p3, "PendingFileRenameOperations");
    let has_op = op.map(|v| !v.bytes.is_empty()).unwrap_or(false);
    Some(registry::key_exists(p1) || registry::key_exists(p2) || has_op)
}

fn tool_version(exe: &str, arg: &str) -> Option<String> {
    let out = run_cmd(exe, &[arg.to_string()], 10000);
    if out.code != 0 && out.text.trim().is_empty() {
        return None;
    }
    let line = out.text.lines().find(|l| !l.trim().is_empty())?;
    let first = line.trim().lines().next().unwrap_or("").trim().to_string();
    if first.is_empty() {
        None
    } else {
        Some(first.chars().take(60).collect())
    }
}

pub fn installed_program_names() -> Vec<String> {
    let roots = [
        r"HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKLM:\SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        r"HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut names = Vec::new();
    for root in roots {
        for sub in registry::enum_subkeys(root) {
            if let Some(dn) = registry::get_string(&format!("{root}\\{sub}"), "DisplayName") {
                if !dn.trim().is_empty() {
                    names.push(dn);
                }
            }
        }
    }
    names
}

#[derive(Serialize, Clone)]
pub struct Overview {
    pub computer_name: String,
    pub user_name: String,
    pub os: OsInfo,
    pub cpu_model: String,
    pub cpu_cores: u32,
    pub mem_total_text: String,
    pub mem_used_text: String,
    pub mem_percent: u32,
    pub uptime: String,
    pub is_admin: bool,
    pub time_zone: String,
    pub domain_joined: bool,
    pub domain_name: String,
    pub power_scheme_name: String,
    pub power_scheme_guid: String,
    pub updates_managed: bool,
    pub updates_disabled: bool,
    pub defender_enabled: Option<bool>,
    pub pending_reboot: Option<bool>,
    pub winget_version: Option<String>,
    pub choco_version: Option<String>,
    pub ips: Vec<String>,
    pub adapters: Vec<AdapterInfo>,
    pub drives: Vec<DriveInfo>,
}

pub fn overview(ctx: &Ctx) -> Overview {
    ctx.info("Overview", "正在采集本机信息…");
    let (joined, dname) = domain_info();
    let (guid, pname) = power_scheme();
    let (um, ud) = update_policy();
    let mem = mem_info();
    let ips = adapters()
        .into_iter()
        .filter(|a| !a.ip.is_empty() && !a.ip.starts_with("127.") && !a.ip.starts_with("169.254."))
        .map(|a| a.ip)
        .collect();
    Overview {
        computer_name: computer_name(),
        user_name: user_name(),
        os: os_info(),
        cpu_model: cpu_model(),
        cpu_cores: cpu_cores(),
        mem_total_text: human_bytes(mem.map(|m| m.total_bytes).unwrap_or(0)),
        mem_used_text: human_bytes(mem.map(|m| m.used_bytes).unwrap_or(0)),
        mem_percent: mem.map(|m| m.percent_used).unwrap_or(0),
        uptime: uptime_text(),
        is_admin: crate::util::is_admin(),
        time_zone: time_zone_id(),
        domain_joined: joined,
        domain_name: dname,
        power_scheme_name: pname,
        power_scheme_guid: guid,
        updates_managed: um,
        updates_disabled: ud,
        defender_enabled: defender_enabled(),
        pending_reboot: pending_reboot(),
        winget_version: tool_version("winget.exe", "--version"),
        choco_version: tool_version("choco.exe", "--version"),
        ips,
        adapters: adapters(),
        drives: drives(),
    }
}

/// 环境报告（对应 Get-WinUtilEnvironmentReport 的 allowlist 口径）。
pub fn environment_report() -> serde_json::Value {
    let os = os_info();
    let mem = mem_info();
    let (um, ud) = update_policy();
    serde_json::json!({
        "schemaVersion": "1.0",
        "generatedAt": chrono::Local::now().to_rfc3339(),
        "windows": {
            "edition": os.product_name,
            "version": os.display_version,
            "buildNumber": os.build,
            "architecture": os.arch,
        },
        "hardware": {
            "cpuModel": cpu_model(),
            "logicalProcessorCount": cpu_cores(),
            "totalMemoryGB": mem.map(|m| ((m.total_bytes as f64 / 1073741824.0) * 100.0).round() / 100.0),
        },
        "packageManagers": {
            "winget": { "installed": tool_version("winget.exe", "--version").is_some(), "version": tool_version("winget.exe", "--version") },
            "chocolatey": { "installed": tool_version("choco.exe", "--version").is_some(), "version": tool_version("choco.exe", "--version") },
        },
        "system": {
            "pendingRebootRequired": pending_reboot(),
            "updatesManaged": um,
            "updatesDisabled": ud,
        },
        "machine": {
            "computerName": computer_name(),
            "timeZone": time_zone_id(),
            "domainJoined": domain_info().0,
            "isAdmin": crate::util::is_admin(),
        },
    })
}
