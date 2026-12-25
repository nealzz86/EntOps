//! 系统优化（tweaks）的声明式应用与撤销。
//! 数据来自 data/tweaks.json：registry / service / InvokeScript / UndoScript 字段。

use crate::config;
use crate::registry;
use crate::script;
use crate::service;
use crate::util::Ctx;
use serde::Serialize;
use serde_json::Value;

#[derive(Serialize, Clone)]
pub struct TweakOutcome {
    pub key: String,
    pub ok: bool,
    pub message: String,
}

fn as_array(v: Option<&Value>) -> Vec<Value> {
    match v {
        Some(Value::Array(a)) => a.clone(),
        Some(Value::Null) | None => Vec::new(),
        Some(other) => vec![other.clone()],
    }
}

fn curl_field<'a>(v: &'a Value, name: &str) -> Option<&'a Value> {
    v.get(name)
}

fn registry_op_list(entry: &Value) -> Vec<&Value> {
    entry
        .get("registry")
        .and_then(|r| r.as_array())
        .map(|arr| arr.iter().filter(|it| it.get("Values").map(|v| !v.is_null()).unwrap_or(false) == false).collect())
        .unwrap_or_default()
}

fn apply_registry(ctx: &Ctx, key: &str, entry: &Value, undo: bool) -> Result<(), String> {
    let mut errors = Vec::new();
    let value_field = if undo { "OriginalValue" } else { "Value" };
    for op in registry_op_list(entry) {
        let path = op.get("Path").and_then(|v| v.as_str()).unwrap_or("");
        let name = op.get("Name").and_then(|v| v.as_str()).unwrap_or("");
        let kind = op.get("Type").and_then(|v| v.as_str()).unwrap_or("String");
        let Some(val) = curl_field(op, value_field) else {
            continue; // 与 PowerShell 版一致：字段缺失即跳过
        };
        let raw = match val {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        match registry::set_value(path, name, kind, &raw) {
            Ok(_) => {
                if raw == registry::REMOVE_ENTRY {
                    ctx.info("Registry", format!("{path}\\{name} 已移除（{key}）"));
                } else {
                    ctx.info("Registry", format!("{path}\\{name} = {raw}（{kind}，{key}）"));
                }
            }
            Err(e) => {
                ctx.error("Registry", format!("{e}（{key}）"));
                errors.push(e);
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

fn apply_services(ctx: &Ctx, key: &str, entry: &Value, undo: bool) -> Result<(), String> {
    let mut errors = Vec::new();
    for svc in as_array(entry.get("service")) {
        let name = svc.get("Name").and_then(|v| v.as_str()).unwrap_or("");
        let target = if undo {
            svc.get("OriginalType").and_then(|v| v.as_str())
        } else {
            svc.get("StartupType").and_then(|v| v.as_str())
        };
        let expected = if undo {
            svc.get("StartupType").and_then(|v| v.as_str())
        } else {
            svc.get("OriginalType").and_then(|v| v.as_str())
        };
        let Some(target) = target else { continue };
        if name.is_empty() {
            continue;
        }
        // KeepServiceStartup：只有服务仍处于本条目约定的状态才改动
        if let Some(exp) = expected {
            match service::query_start_type(name) {
                Some(cur) => {
                    if !cur.eq_ignore_ascii_case(exp) {
                        ctx.info(
                            "Service",
                            format!("服务 {name} 当前为 {cur}，与本条目预期 {exp} 不同，保持不动（{key}）"),
                        );
                        continue;
                    }
                }
                None => {
                    ctx.warn("Service", format!("服务 {name} 不存在，跳过（{key}）"));
                    continue;
                }
            }
        }
        if let Err(e) = service::set_start_type(ctx, name, target) {
            errors.push(e);
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

fn apply_scripts(ctx: &Ctx, key: &str, entry: &Value, undo: bool) -> Result<(), String> {
    let field = if undo { "UndoScript" } else { "InvokeScript" };
    let scripts = as_array(entry.get(field));
    let mut errors = Vec::new();
    for s in scripts {
        if let Some(text) = s.as_str() {
            if let Err(e) = script::run_script(ctx, key, text) {
                ctx.error("Tweaks", e.clone());
                errors.push(e);
            }
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("；"))
    }
}

pub fn apply_one(ctx: &Ctx, key: &str, undo: bool) -> TweakOutcome {
    let all = config::tweaks();
    let Some(entry) = all.get(key) else {
        return TweakOutcome {
            key: key.to_string(),
            ok: false,
            message: "未知的优化条目".into(),
        };
    };
    let action = if undo { "撤销" } else { "应用" };
    ctx.info("Tweaks", format!("{action}优化：{key}"));

    let has_ops = !registry_op_list(entry).is_empty()
        || !as_array(entry.get("service")).is_empty()
        || !as_array(entry.get("InvokeScript")).is_empty()
        || !as_array(entry.get("UndoScript")).is_empty();
    if !has_ops {
        let msg = "该条目为交互型条目（按钮或下拉选项），请使用对应功能页完成".to_string();
        ctx.warn("Tweaks", format!("{key}：{msg}"));
        return TweakOutcome { key: key.to_string(), ok: false, message: msg };
    }

    let mut errs: Vec<String> = Vec::new();
    if entry.get("service").is_some() {
        if let Err(e) = apply_services(ctx, key, entry, undo) {
            errs.push(e);
        }
    }
    if entry.get("registry").is_some() {
        if let Err(e) = apply_registry(ctx, key, entry, undo) {
            errs.push(e);
        }
    }
    if entry.get("InvokeScript").is_some() || entry.get("UndoScript").is_some() {
        if let Err(e) = apply_scripts(ctx, key, entry, undo) {
            errs.push(e);
        }
    }

    if errs.is_empty() {
        ctx.info("Tweaks", format!("{action}优化完成：{key}"));
        TweakOutcome { key: key.to_string(), ok: true, message: format!("{action}完成") }
    } else {
        let msg = errs.join("；");
        ctx.warn("Tweaks", format!("{action}优化存在错误：{key}（{msg}）"));
        TweakOutcome { key: key.to_string(), ok: false, message: msg }
    }
}

pub fn apply_many(ctx: &Ctx, keys: &[String], undo: bool) -> Vec<TweakOutcome> {
    let total = keys.len().max(1);
    let mut out = Vec::new();
    for (i, key) in keys.iter().enumerate() {
        ctx.progress(
            ((i as f64 / total as f64) * 100.0) as u32,
            &format!("{} {key}", if undo { "撤销" } else { "应用" }),
        );
        out.push(apply_one(ctx, key, undo));
    }
    ctx.progress(100, if undo { "撤销完成" } else { "应用完成" });
    out
}