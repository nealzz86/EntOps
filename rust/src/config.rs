//! 内置配置（从原 EntOps.ps1 中的 $sync.configs.* 原样导出为 JSON）。

use serde_json::{json, Value};

pub const APPLICATIONS: &str = include_str!("../data/applications.json");
pub const APPNAVIGATION: &str = include_str!("../data/appnavigation.json");
pub const APPX: &str = include_str!("../data/appx.json");
pub const BASELINE: &str = include_str!("../data/baseline.json");
pub const COMMANDS: &str = include_str!("../data/commands.json");
pub const DNS: &str = include_str!("../data/dns.json");
pub const ENTCLEAN: &str = include_str!("../data/entclean.json");
pub const ENTPRINTERS: &str = include_str!("../data/entprinters.json");
pub const FEATURE: &str = include_str!("../data/feature.json");
pub const PRESET: &str = include_str!("../data/preset.json");
pub const TWEAKS: &str = include_str!("../data/tweaks.json");

fn parse(s: &str) -> Value {
    serde_json::from_str(s).expect("内置 JSON 配置损坏")
}

pub fn applications() -> Value {
    parse(APPLICATIONS)
}
pub fn appx() -> Value {
    parse(APPX)
}
pub fn baseline() -> Value {
    parse(BASELINE)
}
pub fn dns() -> Value {
    parse(DNS)
}
pub fn entclean() -> Value {
    parse(ENTCLEAN)
}
pub fn entprinters() -> Value {
    parse(ENTPRINTERS)
}
pub fn feature() -> Value {
    parse(FEATURE)
}
pub fn preset() -> Value {
    parse(PRESET)
}
pub fn tweaks() -> Value {
    parse(TWEAKS)
}

pub fn catalog() -> Value {
    json!({
        "applications": applications(),
        "appnavigation": parse(APPNAVIGATION),
        "appx": appx(),
        "baseline": baseline(),
        "commands": parse(COMMANDS),
        "dns": dns(),
        "entclean": entclean(),
        "entprinters": entprinters(),
        "feature": feature(),
        "preset": preset(),
        "tweaks": tweaks(),
    })
}