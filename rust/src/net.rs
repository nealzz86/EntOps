//! 网络诊断工具箱（对应原脚本的网络诊断页及网络小工具）。

use crate::config;
use crate::sysinfo;
use crate::util::{human_bytes, run_cmd, Ctx};
use serde::Serialize;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

pub fn local_info() -> serde_json::Value {
    let adapters = sysinfo::adapters();
    serde_json::json!({ "adapters": adapters, "primaryIp": sysinfo::primary_ip() })
}

pub fn ping(ctx: &Ctx, host: &str, count: u32) -> String {
    let count = count.clamp(1, 20);
    ctx.info("Net", format!("ping {host} -n {count}"));
    let args = vec!["-n".into(), count.to_string(), "-w".into(), "1500".into(), host.to_string()];
    run_cmd("ping.exe", &args, 1000 * (count as u64 + 5) * 2).text
}

pub fn traceroute(ctx: &Ctx, host: &str) -> String {
    ctx.info("Net", format!("tracert {host}"));
    let args = vec!["-d".into(), "-h".into(), "20".into(), "-w".into(), "1000".into(), host.to_string()];
    run_cmd("tracert.exe", &args, 120_000).text
}

#[derive(Serialize, Clone)]
pub struct PortResult {
    pub port: u16,
    pub open: bool,
    pub latency_ms: u128,
}

pub fn parse_ports(input: &str) -> Vec<u16> {
    let mut out: Vec<u16> = Vec::new();
    for part in input.split(|c: char| c == ',' || c == ' ' || c == '，' || c == ';') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        if let Some((a, b)) = p.split_once('-') {
            if let (Ok(a), Ok(b)) = (a.trim().parse::<u16>(), b.trim().parse::<u16>()) {
                for n in a..=b.min(a.saturating_add(1024)) {
                    if !out.contains(&n) {
                        out.push(n);
                    }
                }
            }
        } else if let Ok(n) = p.parse::<u16>() {
            if !out.contains(&n) {
                out.push(n);
            }
        }
    }
    out
}

pub fn port_scan(ctx: &Ctx, host: &str, ports: &[u16], timeout_ms: u64) -> Vec<PortResult> {
    ctx.info("Net", format!("端口扫描 {host}，共 {} 个端口", ports.len()));
    let timeout = Duration::from_millis(timeout_ms.clamp(50, 5000));
    let mut results: Vec<PortResult> = Vec::new();
    // 分块并行连接，避免逐个端口等待超时
    let chunk = 32usize;
    for group in ports.chunks(chunk) {
        let mut handles = Vec::new();
        for &port in group {
            let host = host.to_string();
            handles.push(std::thread::spawn(move || {
                let start = Instant::now();
                let addr = format!("{host}:{port}");
                let open = match addr.to_socket_addrs().ok().and_then(|mut it| it.next()) {
                    Some(sa) => TcpStream::connect_timeout(&sa, timeout).is_ok(),
                    None => false,
                };
                PortResult { port, open, latency_ms: start.elapsed().as_millis() }
            }));
        }
        for h in handles {
            if let Ok(r) = h.join() {
                results.push(r);
            }
        }
    }
    results.sort_by_key(|r| r.port);
    let open: Vec<String> = results.iter().filter(|r| r.open).map(|r| r.port.to_string()).collect();
    ctx.info(
        "Net",
        format!("扫描完成：开放端口 {}", if open.is_empty() { "无".into() } else { open.join(", ") }),
    );
    results
}

pub fn lan_scan(ctx: &Ctx, subnet: &str) -> Vec<String> {
    let prefix = subnet.trim().trim_end_matches('.');
    ctx.info("Net", format!("扫描网段 {prefix}.1-254"));
    let mut alive: Vec<String> = Vec::new();
    let mut handles = Vec::new();
    for i in 1..=254u32 {
        let ip = format!("{prefix}.{i}");
        handles.push(std::thread::spawn(move || {
            let out = run_cmd("ping.exe", &["-n".into(), "1".into(), "-w".into(), "400".into(), ip.clone()], 2500);
            if out.text.contains("TTL=") || out.text.contains("ttl=") {
                Some(ip)
            } else {
                None
            }
        }));
        // 控制并发数量，避免瞬间创建上百进程
        if handles.len() >= 64 {
            for h in handles.drain(..) {
                if let Ok(Some(ip)) = h.join() {
                    alive.push(ip);
                }
                ctx.progress(0, "网段扫描中");
            }
        }
    }
    for h in handles {
        if let Ok(Some(ip)) = h.join() {
            alive.push(ip);
        }
    }
    alive.sort_by_key(|ip| ip.rsplit('.').next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(0));
    ctx.info("Net", format!("存活主机 {} 台：{}", alive.len(), alive.join(", ")));
    alive
}

#[derive(Serialize, Clone)]
pub struct TcpSession {
    pub proto: String,
    pub local: String,
    pub remote: String,
    pub state: String,
    pub pid: String,
}

pub fn tcp_sessions(ctx: &Ctx) -> Vec<TcpSession> {
    let out = run_cmd("netstat.exe", &["-ano".into()], 20000);
    let mut sessions = Vec::new();
    for line in out.text.lines() {
        let cols: Vec<&str> = line.split_whitespace().collect();
        if cols.len() >= 4 && (cols[0].eq_ignore_ascii_case("TCP") || cols[0].eq_ignore_ascii_case("UDP")) {
            if cols[0].eq_ignore_ascii_case("TCP") && cols.len() >= 5 {
                sessions.push(TcpSession {
                    proto: cols[0].into(),
                    local: cols[1].into(),
                    remote: cols[2].into(),
                    state: cols[3].into(),
                    pid: cols[4].into(),
                });
            } else if cols.len() >= 4 {
                sessions.push(TcpSession {
                    proto: cols[0].into(),
                    local: cols[1].into(),
                    remote: cols[2].into(),
                    state: "-".into(),
                    pid: cols[3].into(),
                });
            }
        }
    }
    ctx.info("Net", format!("读取到 {} 条 TCP/UDP 会话", sessions.len()));
    sessions
}

pub fn dns_lookup(ctx: &Ctx, host: &str) -> Vec<String> {
    ctx.info("Net", format!("解析主机 {host}"));
    let mut ips: Vec<String> = Vec::new();
    match (host, 53).to_socket_addrs() {
        Ok(it) => {
            for sa in it {
                let ip = sa.ip().to_string();
                if !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
        Err(e) => ctx.warn("Net", format!("解析失败：{e}")),
    }
    // 补充别名（CNAME）信息
    let out = run_cmd("nslookup.exe", &[host.to_string()], 15000);
    for line in out.text.lines() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("Aliases:") {
            let a = rest.trim();
            if !a.is_empty() {
                ips.push(format!("别名：{a}"));
            }
        }
    }
    ips
}

#[derive(Serialize, Clone)]
pub struct SpeedResult {
    pub url: String,
    pub bytes_per_sec: f64,
    pub speed_text: String,
    pub seconds: f64,
    pub size_text: String,
    pub ok: bool,
    pub message: String,
}

pub fn http_speed(ctx: &Ctx, url: &str) -> SpeedResult {
    ctx.info("Net", format!("测速：{url}"));
    let args = vec![
        "-L".to_string(),
        "-s".to_string(),
        "-o".to_string(),
        "NUL".to_string(),
        "-w".to_string(),
        "%{speed_download} %{time_total} %{size_download}".to_string(),
        "--max-time".to_string(),
        "20".to_string(),
        url.to_string(),
    ];
    let out = run_cmd("curl.exe", &args, 30_000);
    let parts: Vec<&str> = out.text.trim().split_whitespace().collect();
    if out.code != 0 || parts.len() < 3 {
        return SpeedResult {
            url: url.into(),
            bytes_per_sec: 0.0,
            speed_text: "测速失败".into(),
            seconds: 0.0,
            size_text: "-".into(),
            ok: false,
            message: out.text.trim().chars().take(200).collect(),
        };
    }
    let bps: f64 = parts[0].parse().unwrap_or(0.0);
    let secs: f64 = parts[1].parse().unwrap_or(0.0);
    let size: f64 = parts[2].parse().unwrap_or(0.0);
    let speed_text = format!("{}/s（{:.1} Mbps）", human_bytes(bps as u64), bps * 8.0 / 1_000_000.0);
    ctx.info("Net", format!("测速完成：{speed_text}，耗时 {secs:.2}s"));
    SpeedResult {
        url: url.into(),
        bytes_per_sec: bps,
        speed_text,
        seconds: secs,
        size_text: human_bytes(size as u64),
        ok: true,
        message: String::new(),
    }
}

pub fn wake_on_lan(ctx: &Ctx, mac: &str) -> Result<(), String> {
    let hex: Vec<u8> = mac
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .as_bytes()
        .chunks(2)
        .filter_map(|c| {
            std::str::from_utf8(c).ok().and_then(|s| u8::from_str_radix(s, 16).ok())
        })
        .collect();
    if hex.len() != 6 {
        return Err(format!("MAC 地址格式不正确：{mac}"));
    }
    let mut packet: Vec<u8> = vec![0xFF; 6];
    for _ in 0..16 {
        packet.extend_from_slice(&hex);
    }
    let sock = UdpSocket::bind("0.0.0.0:0").map_err(|e| e.to_string())?;
    sock.set_broadcast(true).map_err(|e| e.to_string())?;
    sock.send_to(&packet, "255.255.255.255:9").map_err(|e| e.to_string())?;
    sock.send_to(&packet, "255.255.255.255:7").map_err(|e| e.to_string())?;
    ctx.info("Net", format!("已发送 Wake-on-LAN 魔术包到 {mac}"));
    Ok(())
}

// ---------------------------------------------------------------------------
// IP 计算
// ---------------------------------------------------------------------------

fn ipv4_to_u32(ip: &str) -> Option<u32> {
    let parts: Vec<&str> = ip.trim().split('.').collect();
    if parts.len() != 4 {
        return None;
    }
    let mut v: u32 = 0;
    for p in parts {
        let n: u32 = p.parse().ok()?;
        if n > 255 {
            return None;
        }
        v = (v << 8) | n;
    }
    Some(v)
}

fn u32_to_ipv4(v: u32) -> String {
    format!("{}.{}.{}.{}", (v >> 24) & 0xFF, (v >> 16) & 0xFF, (v >> 8) & 0xFF, v & 0xFF)
}

fn mask_to_prefix(mask: &str) -> Option<u8> {
    let m = ipv4_to_u32(mask)?;
    let ones = m.leading_ones() as u8;
    // 掩码必须是连续的 1
    let expect = if ones == 0 { 0 } else { u32::MAX << (32 - ones) };
    if m == expect { Some(ones) } else { None }
}

#[derive(Serialize)]
pub struct IpCalcResult {
    pub input: String,
    pub address: String,
    pub prefix: u8,
    pub netmask: String,
    pub wildcard: String,
    pub network: String,
    pub broadcast: String,
    pub first_host: String,
    pub last_host: String,
    pub host_count: u64,
    pub total_addresses: u64,
    pub ip_class: String,
    pub is_private: bool,
}

pub fn ip_calc(input: &str) -> Result<IpCalcResult, String> {
    let s = input.trim();
    let (ip_part, prefix_part) = match s.split_once('/') {
        Some((a, b)) => (a, Some(b)),
        None => (s, None),
    };
    // 支持 "ip mask" 形式
    let (ip_str, mask_str) = match ip_part.split_once(' ') {
        Some((a, b)) => (a.trim(), Some(b.trim())),
        None => (ip_part, None),
    };
    let ip = ipv4_to_u32(ip_str).ok_or_else(|| format!("无法解析 IPv4 地址：{ip_str}"))?;
    let prefix: u8 = if let Some(p) = prefix_part {
        p.trim().parse::<u8>().map_err(|_| "前缀长度必须是 0-32 的数字".to_string())?
    } else if let Some(m) = mask_str {
        mask_to_prefix(m).ok_or_else(|| format!("无法解析子网掩码：{m}"))?
    } else {
        32
    };
    if prefix > 32 {
        return Err("前缀长度超出范围（0-32）".into());
    }
    let mask: u32 = if prefix == 0 { 0 } else { u32::MAX << (32 - prefix) };
    let network = ip & mask;
    let broadcast = network | !mask;
    let total = 1u64 << (32 - prefix);
    let (first, last, hosts) = if prefix >= 31 {
        (network, broadcast, total)
    } else {
        (network + 1, broadcast - 1, total - 2)
    };
    let first_octet = (ip >> 24) & 0xFF;
    let ip_class = match first_octet {
        0..=127 => "A",
        128..=191 => "B",
        192..=223 => "C",
        224..=239 => "D（组播）",
        _ => "E（保留）",
    }
    .to_string();
    let is_private = {
        let a = (ip >> 24) & 0xFF;
        let b = (ip >> 16) & 0xFF;
        a == 10 || (a == 172 && (16..=31).contains(&b)) || (a == 192 && b == 168) || (a == 127)
    };
    Ok(IpCalcResult {
        input: s.to_string(),
        address: u32_to_ipv4(ip),
        prefix,
        netmask: u32_to_ipv4(mask),
        wildcard: u32_to_ipv4(!mask),
        network: u32_to_ipv4(network),
        broadcast: u32_to_ipv4(broadcast),
        first_host: u32_to_ipv4(first),
        last_host: u32_to_ipv4(last),
        host_count: hosts,
        total_addresses: total,
        ip_class,
        is_private,
    })
}

// ---------------------------------------------------------------------------
// DNS 基准（原始 UDP 查询）
// ---------------------------------------------------------------------------

fn build_dns_query(domain: &str, id: u16) -> Vec<u8> {
    let mut p = Vec::with_capacity(64);
    p.extend_from_slice(&id.to_be_bytes());
    p.extend_from_slice(&0x0100u16.to_be_bytes()); // RD
    p.extend_from_slice(&1u16.to_be_bytes()); // QDCOUNT
    p.extend_from_slice(&0u16.to_be_bytes());
    p.extend_from_slice(&0u16.to_be_bytes());
    p.extend_from_slice(&0u16.to_be_bytes());
    for label in domain.split('.') {
        p.push(label.len() as u8);
        p.extend_from_slice(label.as_bytes());
    }
    p.push(0);
    p.extend_from_slice(&1u16.to_be_bytes()); // A
    p.extend_from_slice(&1u16.to_be_bytes()); // IN
    p
}

fn dns_probe(server: &str, domain: &str, timeout: Duration) -> Option<u128> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.set_read_timeout(Some(timeout)).ok()?;
    let id = (std::process::id() & 0xFFFF) as u16 ^ 0x5A5A;
    let query = build_dns_query(domain, id);
    let start = Instant::now();
    sock.send_to(&query, format!("{server}:53")).ok()?;
    let mut buf = [0u8; 512];
    let n = sock.recv(&mut buf).ok()?;
    if n < 12 {
        return None;
    }
    let rid = u16::from_be_bytes([buf[0], buf[1]]);
    let rcode = buf[3] & 0x0F;
    if rid != id || rcode != 0 {
        return None;
    }
    Some(start.elapsed().as_millis())
}

#[derive(Serialize, Clone)]
pub struct DnsBenchRow {
    pub provider: String,
    pub server: String,
    pub ms: Option<u128>,
}

pub fn dns_benchmark(ctx: &Ctx, domain: &str) -> Vec<DnsBenchRow> {
    let domain = if domain.trim().is_empty() { "www.baidu.com" } else { domain.trim() };
    let cfg = config::dns();
    let mut rows = Vec::new();
    ctx.info("Net", format!("DNS 基准测试（{domain}）开始"));
    if let Some(obj) = cfg.as_object() {
        for (name, v) in obj {
            let primary = v.get("Primary").and_then(|x| x.as_str()).unwrap_or("").to_string();
            if primary.is_empty() {
                continue;
            }
            let mut best: Option<u128> = None;
            for _ in 0..3 {
                if let Some(ms) = dns_probe(&primary, domain, Duration::from_millis(1200)) {
                    best = Some(best.map(|b| b.min(ms)).unwrap_or(ms));
                }
            }
            ctx.info("Net", format!("{name}（{primary}）：{:?} ms", best));
            rows.push(DnsBenchRow { provider: name.clone(), server: primary, ms: best });
        }
    }
    rows.sort_by_key(|r| r.ms.unwrap_or(u128::MAX));
    rows
}

#[allow(dead_code)]
fn _unused(_: IpAddr, _: SocketAddr, _: &mut dyn Read, _: &mut dyn Write) {}