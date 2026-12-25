/* 企业运维工具 EntOps — Rust/Tauri 前端（无框架，直接调用 Rust 命令） */
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (sel, root = document) => root.querySelector(sel);
const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));
const esc = (s) =>
  String(s ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));

const S = {
  catalog: null,
  tab: "overview",
  isAdmin: false,
  sel: { apps: new Set(), tweaks: new Set(), features: new Set(), appx: new Set() },
  appFilter: { category: "全部", q: "" },
  tweakFilter: { q: "" },
  manager: "winget",
  overview: null,
  diskDrives: [],
  diskJunk: [],
  diskAnalyze: { path: "C:\\", rows: null },
  net: {},
  baseline: null,
  appxInstalled: null,
  appxRows: null,
  printers: null,
  shares: null,
  printerCfg: null,
  appResults: null,
  entStatus: null,
  featureResults: null,
  junkFreed: null,
};

const TABS = [
  { id: "overview", label: "概览" },
  { id: "install", label: "安装" },
  { id: "tweaks", label: "优化" },
  { id: "updates", label: "更新" },
  { id: "entclean", label: "安全清理" },
  { id: "disk", label: "磁盘分析" },
  { id: "net", label: "网络诊断" },
  { id: "baseline", label: "装机体检" },
  { id: "features", label: "功能组件" },
  { id: "printers", label: "打印共享" },
  { id: "appx", label: "AppX" },
];

// ---------------------------------------------------------------------------
// 日志与进度
// ---------------------------------------------------------------------------
function logLocal(level, component, message) {
  appendLogLine({ time: new Date().toTimeString().slice(0, 8), level, component, message, detail: false });
}

function appendLogLine(item) {
  const body = $("#logBody");
  const div = document.createElement("div");
  div.className = `logline ${item.level || "INFO"}${item.detail ? " detail" : ""}`;
  div.innerHTML = `<span class="t">[${esc(item.time)}]</span> <span class="c">[${esc(item.component)}]</span> <span class="m">${esc(item.message)}</span>`;
  body.appendChild(div);
  while (body.children.length > 600) body.removeChild(body.firstChild);
  body.scrollTop = body.scrollHeight;
}

let progressHideTimer = null;
function updateProgress(p) {
  const wrap = $("#progressWrap");
  const fill = $("#progressFill");
  const text = $("#progressText");
  wrap.hidden = false;
  fill.style.width = `${Math.max(0, Math.min(100, p.percent || 0))}%`;
  text.textContent = p.status || "";
  if ((p.percent || 0) >= 100) {
    clearTimeout(progressHideTimer);
    progressHideTimer = setTimeout(() => { wrap.hidden = true; fill.style.width = "0%"; }, 1200);
  }
}

async function runTask(btn, fn) {
  if (btn) btn.disabled = true;
  try {
    await fn();
  } catch (e) {
    logLocal("ERROR", "UI", typeof e === "string" ? e : (e && e.message) || JSON.stringify(e));
  } finally {
    if (btn) btn.disabled = false;
  }
}

function downloadJson(name, obj) {
  const blob = new Blob([JSON.stringify(obj, null, 2)], { type: "application/json" });
  const a = document.createElement("a");
  a.href = URL.createObjectURL(blob);
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 3000);
}

// ---------------------------------------------------------------------------
// 导航
// ---------------------------------------------------------------------------
function renderNav() {
  const nav = $("#sidebar");
  nav.innerHTML = TABS.map(
    (t) => `<div class="nav-item${t.id === S.tab ? " active" : ""}" data-tab="${t.id}">${esc(t.label)}</div>`
  ).join("");
  $$(".nav-item", nav).forEach((el) => el.addEventListener("click", () => setTab(el.dataset.tab)));
}

function setTab(id) {
  S.tab = id;
  renderNav();
  renderContent();
}

function renderContent() {
  const c = $("#content");
  switch (S.tab) {
    case "overview": return renderOverview(c);
    case "install": return renderInstall(c);
    case "tweaks": return renderTweaks(c);
    case "updates": return renderUpdates(c);
    case "entclean": return renderEntClean(c);
    case "disk": return renderDisk(c);
    case "net": return renderNet(c);
    case "baseline": return renderBaseline(c);
    case "features": return renderFeatures(c);
    case "printers": return renderPrinters(c);
    case "appx": return renderAppx(c);
  }
}

// ---------------------------------------------------------------------------
// 概览
// ---------------------------------------------------------------------------
async function loadOverview() {
  try {
    S.overview = await invoke("overview");
    const o = S.overview;
    $("#subtitle").textContent = `${o.computer_name} · ${o.os.product_name || "Windows"} ${o.os.display_version || ""} · ${o.cpu_cores} 线程 · ${o.mem_total_text}`;
    if (S.tab === "overview") renderContent();
  } catch (e) {
    logLocal("ERROR", "Overview", String(e));
  }
}

function card(k, v, s) {
  return `<div class="card"><div class="k">${esc(k)}</div><div class="v">${esc(v ?? "-")}</div>${s ? `<div class="s">${esc(s)}</div>` : ""}</div>`;
}

function renderOverview(root) {
  const o = S.overview;
  if (!o) {
    root.innerHTML = `<p class="section-desc">正在读取本机信息…</p>`;
    return;
  }
  const def = o.defender_enabled === null || o.defender_enabled === undefined ? "未知" : o.defender_enabled ? "已开启" : "已关闭";
  const upd = `${o.updates_managed ? "受策略管控" : "未受控"} / ${o.updates_disabled ? "已关闭自动更新" : "自动更新未关闭"}`;
  const reboot = o.pending_reboot ? "有待重启的更新" : "无需重启";
  root.innerHTML = `
    <h2 class="section-title">本机概览</h2>
    <p class="section-desc">名称、系统、硬件、网络、更新与防护状态一屏总览。</p>
    <div class="toolbar">
      <button class="btn" id="btnRefreshOverview">刷新信息</button>
      <button class="btn ghost" id="btnEnvReport">导出环境报告 JSON</button>
      <span class="muted">${o.is_admin ? "当前以管理员身份运行" : "当前不是管理员，部分操作会失败"}</span>
    </div>
    <div class="card-grid">
      ${card("计算机名", o.computer_name)}
      ${card("当前用户", o.user_name)}
      ${card("操作系统", `${o.os.product_name || "Windows"} ${o.os.display_version || ""}`.trim(), `Build ${o.os.build} · ${o.os.arch}`)}
      ${card("处理器", o.cpu_model, `${o.cpu_cores} 个逻辑处理器`)}
      ${card("内存", `${o.mem_used_text} / ${o.mem_total_text}`, `已用 ${o.mem_percent}%`)}
      ${card("运行时长", o.uptime)}
      ${card("时区", o.time_zone)}
      ${card("入网方式", o.domain_joined ? `域：${o.domain_name}` : `工作组：${o.domain_name}`)}
      ${card("电源计划", o.power_scheme_name || "-", o.power_scheme_guid)}
      ${card("Windows 更新", upd)}
      ${card("Defender 实时防护", def)}
      ${card("重启状态", reboot)}
      ${card("WinGet", o.winget_version || "未检测到")}
      ${card("Chocolatey", o.choco_version || "未检测到")}
      ${card("本机 IPv4", o.ips.join("、") || "-")}
    </div>
    <h3 class="group-title">网卡</h3>
    <table class="table">
      <thead><tr><th>网卡</th><th>IPv4</th><th>掩码</th><th>网关</th><th>MAC</th><th>DHCP</th></tr></thead>
      <tbody>${o.adapters.map((a) => `<tr><td>${esc(a.description)}</td><td>${esc(a.ip || "-")}</td><td>${esc(a.mask || "-")}</td><td>${esc(a.gateway || "-")}</td><td>${esc(a.mac || "-")}</td><td>${a.dhcp ? "是" : "否"}</td></tr>`).join("")}</tbody>
    </table>
    <h3 class="group-title">磁盘</h3>
    <table class="table">
      <thead><tr><th>盘符</th><th class="num">总计</th><th class="num">已用</th><th class="num">可用</th><th>使用率</th></tr></thead>
      <tbody>${o.drives.map((d) => `<tr><td>${esc(d.letter)}</td><td class="num">${esc(d.total_text)}</td><td class="num">${esc(d.used_text)}</td><td class="num">${esc(d.free_text)}</td><td>${d.percent_used}%</td></tr>`).join("")}</tbody>
    </table>`;
  $("#btnRefreshOverview", root).addEventListener("click", (e) => runTask(e.target, loadOverview));
  $("#btnEnvReport", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const report = await invoke("environment_report");
      downloadJson(`entops-environment-${new Date().toISOString().slice(0, 10)}.json`, report);
      logLocal("INFO", "Overview", "环境报告已导出。");
    })
  );
}

// ---------------------------------------------------------------------------
// 安装
// ---------------------------------------------------------------------------
function appCategories() {
  const apps = S.catalog.applications;
  const set = new Set();
  Object.values(apps).forEach((a) => set.add(a.category || "未分类"));
  return ["全部", ...Array.from(set)];
}

function renderInstall(root) {
  const apps = S.catalog.applications;
  const cats = appCategories();
  const q = S.appFilter.q.trim().toLowerCase();
  const shown = Object.entries(apps).filter(([key, a]) => {
    if (S.appFilter.category !== "全部" && a.category !== S.appFilter.category) return false;
    if (q) {
      const hay = `${key} ${a.content} ${a.description} ${a.winget} ${a.choco}`.toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });
  const res = S.appResults;
  root.innerHTML = `
    <h2 class="section-title">软件安装</h2>
    <p class="section-desc">勾选需要处理的软件，选择包管理器后批量安装、升级或卸载。已选 <b>${S.sel.apps.size}</b> 项。</p>
    <div class="toolbar">
      <input class="input" id="appSearch" placeholder="搜索软件名称 / 描述 / 包 ID" value="${esc(S.appFilter.q)}" style="min-width:260px" />
      <select id="managerSel">
        <option value="winget"${S.manager === "winget" ? " selected" : ""}>WinGet</option>
        <option value="choco"${S.manager === "choco" ? " selected" : ""}>Chocolatey</option>
      </select>
      <button class="btn" id="btnInstallApps">安装 / 升级所选</button>
      <button class="btn ghost" id="btnUninstallApps">卸载所选</button>
      <button class="btn ghost" id="btnUpgradeAll">升级全部（WinGet）</button>
      <button class="btn ghost" id="btnDetectInstalled">探测已安装</button>
      <button class="btn ghost" id="btnClearApps">清空选择</button>
    </div>
    <div class="chips">${cats.map((c) => `<span class="chip${c === S.appFilter.category ? " active" : ""}" data-cat="${esc(c)}">${esc(c)}</span>`).join("")}</div>
    <div class="item-list">
      ${shown
        .map(([key, a]) => {
          const checked = S.sel.apps.has(key);
          return `<div class="item">
            <input type="checkbox" data-app="${esc(key)}" ${checked ? "checked" : ""} />
            <div>
              <div class="name">${esc(a.content)} <span class="cat">· ${esc(a.category || "")}</span></div>
              <div class="desc">${esc(a.description || "")}</div>
              <div class="meta">Key: ${esc(key)} · winget: ${esc(a.winget || "na")} · choco: ${esc(a.choco || "na")}</div>
            </div>
          </div>`;
        })
        .join("") || `<p class="muted">没有匹配的软件。</p>`}
    </div>
    ${res ? renderAppResults(res) : ""}`;

  $("#appSearch", root).addEventListener("input", (e) => {
    S.appFilter.q = e.target.value;
    renderContent();
    const box = $("#appSearch");
    box.focus();
    box.setSelectionRange(box.value.length, box.value.length);
  });
  $$(".chip", root).forEach((el) => el.addEventListener("click", () => { S.appFilter.category = el.dataset.cat; renderContent(); }));
  $("#managerSel", root).addEventListener("change", (e) => { S.manager = e.target.value; });
  $$("input[data-app]", root).forEach((el) =>
    el.addEventListener("change", () => {
      const k = el.dataset.app;
      if (el.checked) S.sel.apps.add(k); else S.sel.apps.delete(k);
      $(".section-desc b", root).textContent = String(S.sel.apps.size);
    })
  );

  const doAction = (action, keys) =>
    runTask(null, async () => {
      const out = await invoke("install_apps", { keys, manager: S.manager, action });
      S.appResults = out;
      logLocal("INFO", "Package", `${action} 完成：${out.map((o) => `${o.package}=${o.outcome}`).join("，") || "无结果"}`);
      renderContent();
    });

  $("#btnInstallApps", root).addEventListener("click", (e) => {
    if (!S.sel.apps.size) return logLocal("WARN", "Package", "请先勾选至少一个应用。");
    runTask(e.target, () => doAction("Install", Array.from(S.sel.apps)));
  });
  $("#btnUninstallApps", root).addEventListener("click", (e) => {
    if (!S.sel.apps.size) return logLocal("WARN", "Package", "请先勾选至少一个应用。");
    if (!confirm(`确定卸载所选的 ${S.sel.apps.size} 个应用吗？`)) return;
    runTask(e.target, () => doAction("Uninstall", Array.from(S.sel.apps)));
  });
  $("#btnUpgradeAll", root).addEventListener("click", (e) => {
    if (S.manager !== "winget") return logLocal("WARN", "Package", "升级全部仅在 WinGet 下可用。");
    runTask(e.target, () => doAction("UpgradeAll", []));
  });
  $("#btnDetectInstalled", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const keys = Array.from(S.sel.apps);
      if (!keys.length) return logLocal("WARN", "Package", "请先勾选要探测的应用。");
      const installed = await invoke("apps_installed", { keys });
      logLocal("INFO", "Package", `已安装：${installed.map((k) => S.catalog.applications[k]?.content || k).join("、") || "无"}`);
      alert(`已安装（${installed.length}）：\n${installed.map((k) => S.catalog.applications[k]?.content || k).join("、") || "无"}`);
    })
  );
  $("#btnClearApps", root).addEventListener("click", () => { S.sel.apps.clear(); renderContent(); });
}

function renderAppResults(res) {
  if (!res.length) return `<p class="muted mt-8">没有产生任何软件包结果。</p>`;
  return `<h3 class="group-title">本次结果</h3>
  <table class="table">
    <thead><tr><th>应用</th><th>包</th><th>管理器</th><th>动作</th><th>结果</th><th>说明</th></tr></thead>
    <tbody>${res
      .map((r) => {
        const cls = r.outcome === "Succeeded" ? "ok" : r.outcome === "Failed" ? "fail" : "warn";
        const name = S.catalog.applications[r.key]?.content || r.key;
        return `<tr><td>${esc(name)}</td><td>${esc(r.package)}</td><td>${esc(r.manager)}</td><td>${esc(r.action)}</td><td><span class="badge ${cls}">${esc(r.outcome)}</span></td><td>${esc(r.detail)}</td></tr>`;
      })
      .join("")}</tbody>
  </table>`;
}

// ---------------------------------------------------------------------------
// 优化
// ---------------------------------------------------------------------------
function tweakCategories() {
  const t = S.catalog.tweaks;
  const cats = [];
  Object.values(t).forEach((x) => { if (!cats.includes(x.category)) cats.push(x.category); });
  cats.sort((a, b) => (a.startsWith("z__") ? 1 : 0) - (b.startsWith("z__") ? 1 : 0));
  return cats;
}

function renderTweaks(root) {
  const tweaks = S.catalog.tweaks;
  const q = S.tweakFilter.q.trim().toLowerCase();
  const cats = tweakCategories();
  const presets = S.catalog.preset || {};
  let html = `
    <h2 class="section-title">系统优化</h2>
    <p class="section-desc">勾选要调整的项目后应用或撤销。声明式注册表/服务项由 Rust 直接写入，脚本片段优先拆分成本机命令执行。已选 <b>${S.sel.tweaks.size}</b> 项。</p>
    <div class="toolbar">
      <input class="input" id="tweakSearch" placeholder="搜索优化名称 / 描述" value="${esc(S.tweakFilter.q)}" style="min-width:260px" />
      <button class="btn" id="btnApplyTweaks">应用所选</button>
      <button class="btn warn" id="btnUndoTweaks">撤销所选</button>
      <button class="btn ghost" id="btnClearTweaks">清空选择</button>
      ${Object.keys(presets).filter((p) => p !== "AppxDefault").map((p) => `<button class="btn ghost" data-preset="${esc(p)}">套用预设：${esc(p)}</button>`).join("")}
    </div>`;

  for (const cat of cats) {
    const entries = Object.entries(tweaks).filter(([key, t]) => {
      if (t.category !== cat) return false;
      if (q) {
        const hay = `${key} ${t.Content} ${t.Description}`.toLowerCase();
        if (!hay.includes(q)) return false;
      }
      return true;
    });
    if (!entries.length) continue;
    html += `<h3 class="group-title">${esc(cat)}</h3><div class="item-list">`;
    for (const [key, t] of entries) {
      const checked = S.sel.tweaks.has(key);
      const typeTag = t.Type ? ` · ${t.Type}` : "";
      html += `<div class="item">
        <input type="checkbox" data-tweak="${esc(key)}" ${checked ? "checked" : ""} />
        <div>
          <div class="name">${esc(t.Content || key)}<span class="cat">${esc(typeTag)}</span></div>
          <div class="desc">${esc(t.Description || "")}</div>
          <div class="meta">${esc(key)}</div>
        </div>
      </div>`;
    }
    html += `</div>`;
  }
  root.innerHTML = html;

  $("#tweakSearch", root).addEventListener("input", (e) => {
    S.tweakFilter.q = e.target.value;
    renderContent();
    const box = $("#tweakSearch");
    box.focus();
    box.setSelectionRange(box.value.length, box.value.length);
  });
  $$("input[data-tweak]", root).forEach((el) =>
    el.addEventListener("change", () => {
      const k = el.dataset.tweak;
      if (el.checked) S.sel.tweaks.add(k); else S.sel.tweaks.delete(k);
      $(".section-desc b", root).textContent = String(S.sel.tweaks.size);
    })
  );
  $$("button[data-preset]", root).forEach((btn) =>
    btn.addEventListener("click", () => {
      const name = btn.dataset.preset;
      const list = presets[name] || [];
      S.sel.tweaks = new Set(list.filter((k) => tweaks[k]));
      logLocal("INFO", "Tweaks", `已套用预设 ${name}（${S.sel.tweaks.size} 项）`);
      renderContent();
    })
  );
  $("#btnClearTweaks", root).addEventListener("click", () => { S.sel.tweaks.clear(); renderContent(); });
  $("#btnApplyTweaks", root).addEventListener("click", (e) => runTweaks(e.target, false));
  $("#btnUndoTweaks", root).addEventListener("click", (e) => runTweaks(e.target, true));
}

async function runTweaks(btn, undo) {
  const keys = Array.from(S.sel.tweaks);
  if (!keys.length) return logLocal("WARN", "Tweaks", "请先勾选至少一项优化。");
  if (undo && !confirm(`确定撤销所选的 ${keys.length} 项优化吗？`)) return;
  await runTask(btn, async () => {
    const res = await invoke("apply_tweaks", { keys, undo });
    const bad = res.filter((r) => !r.ok);
    logLocal(bad.length ? "WARN" : "INFO", "Tweaks", `${undo ? "撤销" : "应用"}完成：成功 ${res.length - bad.length} 项，失败 ${bad.length} 项`);
    if (bad.length) alert(`以下条目存在失败：\n${bad.map((b) => `${b.key}：${b.message}`).join("\n")}`);
  });
}

// ---------------------------------------------------------------------------
// 更新
// ---------------------------------------------------------------------------
function renderUpdates(root) {
  root.innerHTML = `
    <h2 class="section-title">Windows 更新管理</h2>
    <p class="section-desc">三种模式对应原工具的三个按钮：禁用更新、恢复默认、按本单位基线的推荐（安全）设置。</p>
    <div class="card-grid">
      <div class="card">
        <div class="v">禁用 Windows 更新</div>
        <div class="s" style="margin:8px 0 12px">停止更新服务、禁用相关计划任务并清理已下载的更新文件。恢复之前不会安装安全更新。</div>
        <button class="btn danger" id="btnUpdDisable">禁用更新</button>
      </div>
      <div class="card">
        <div class="v">恢复默认设置</div>
        <div class="s" style="margin:8px 0 12px">移除本工具写入的所有更新策略值，恢复服务启动类型并启用更新计划任务。</div>
        <button class="btn ghost" id="btnUpdDefault">恢复默认</button>
      </div>
      <div class="card">
        <div class="v">推荐（安全）设置</div>
        <div class="s" style="margin:8px 0 12px">禁止驱动走 Windows 更新、功能更新延后 365 天、质量更新延后 4 天、自动更新下载后通知。</div>
        <button class="btn ok" id="btnUpdSecurity">应用推荐设置</button>
      </div>
    </div>
    <p class="muted mt-8">任一操作后均建议重启计算机。</p>`;

  const run = (btn, action, confirmText) =>
    runTask(btn, async () => {
      if (confirmText && !confirm(confirmText)) return;
      const res = await invoke("updates_action", { action });
      logLocal(res.ok ? "INFO" : "ERROR", "Updates", res.message || action);
      alert(res.ok ? `已完成：${res.message}` : `存在错误：${res.message}`);
    });
  $("#btnUpdDisable", root).addEventListener("click", (e) =>
    run(e.target, "disable", "禁用 Windows 更新会停止更新服务、禁用计划任务并清理已下载的更新文件。确定继续吗？")
  );
  $("#btnUpdDefault", root).addEventListener("click", (e) => run(e.target, "default", "确定把更新设置恢复为默认吗？"));
  $("#btnUpdSecurity", root).addEventListener("click", (e) => run(e.target, "security"));
}

// ---------------------------------------------------------------------------
// 安全清理
// ---------------------------------------------------------------------------
function renderEntClean(root) {
  const products = S.catalog.entclean.products || [];
  const st = S.entStatus;
  root.innerHTML = `
    <h2 class="section-title">安全软件彻底清理</h2>
    <p class="section-desc">清理 360、金山毒霸、腾讯电脑管家等会与公司镜像组件冲突的消费级安全软件：结束进程、移除服务、删除目录与注册表残留。清理后 Windows Defender 会自动接管防护。</p>
    <div class="toolbar">
      ${products
        .map(
          (p) =>
            `<label class="chip" style="cursor:pointer"><input type="checkbox" data-ec="${esc(p.key)}" checked /> ${esc(p.name)}</label>`
        )
        .join("")}
      <label class="muted"><input type="checkbox" id="ecForce" /> 强制删除模式（不运行官方卸载程序）</label>
    </div>
    <div class="toolbar">
      <button class="btn ghost" id="btnEcDetect">检测残留</button>
      <button class="btn danger" id="btnEcRun">开始清理</button>
    </div>
    ${
      st
        ? `<h3 class="group-title">检测 / 清理结果</h3>
      <table class="table">
        <thead><tr><th>产品</th><th>是否发现</th><th>证据</th></tr></thead>
        <tbody>${st
          .map(
            (p) =>
              `<tr><td>${esc(p.name)}</td><td>${
                p.found ? `<span class="badge fail">发现 ${p.evidence.length} 项</span>` : `<span class="badge ok">未发现</span>`
              }</td><td>${p.evidence.map(esc).join("<br/>") || "-"}</td></tr>`
          )
          .join("")}</tbody>
      </table>`
        : ""
    }`;

  const selectedKeys = () => $$("input[data-ec]", root).filter((e) => e.checked).map((e) => e.dataset.ec);
  $("#btnEcDetect", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const keys = selectedKeys();
      if (!keys.length) return logLocal("WARN", "EntClean", "请至少勾选一个要检测的安全软件。");
      S.entStatus = await invoke("entclean_detect", { keys });
      renderContent();
    })
  );
  $("#btnEcRun", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const keys = selectedKeys();
      if (!keys.length) return logLocal("WARN", "EntClean", "请至少勾选一个要清理的安全软件。");
      const force = $("#ecForce", root).checked;
      if (!confirm("这会移除系统安全防护软件，清理后 Defender 自动接管。建议清理后重启。确定继续吗？")) return;
      S.entStatus = await invoke("entclean_run", { keys, force });
      renderContent();
    })
  );
}

// ---------------------------------------------------------------------------
// 磁盘分析
// ---------------------------------------------------------------------------
function renderDisk(root) {
  const drives = S.diskDrives;
  const junk = S.diskJunk;
  const ana = S.diskAnalyze;
  root.innerHTML = `
    <h2 class="section-title">磁盘分析</h2>
    <p class="section-desc">查看驱动器容量、统计可清理的垃圾文件，并分析任意目录下的空间占用。</p>
    <div class="card-grid">
      ${drives
        .map((d) => card(`${d.label}`, `可用 ${d.free_text} / ${d.total_text}`, `已用 ${d.percent_used}% · ${d.used_text}`))
        .join("") || `<p class="muted">没有读取到驱动器信息。</p>`}
    </div>

    <h3 class="group-title">垃圾清理（与 PowerShell 版相同的分类口径）</h3>
    <div class="toolbar">
      <button class="btn" id="btnJunkScan">扫描垃圾</button>
      <button class="btn danger" id="btnJunkClean">清理所选</button>
      ${S.junkFreed != null ? `<span class="muted">最近一次清理释放约 <b>${esc(S.junkFreed)}</b></span>` : ""}
    </div>
    ${
      junk.length
        ? `<table class="table">
      <thead><tr><th><input type="checkbox" id="junkAll" checked /></th><th>分类</th><th class="num">大小</th><th class="num">文件数</th></tr></thead>
      <tbody>${junk
        .map(
          (j) =>
            `<tr><td><input type="checkbox" data-junk="${esc(j.id)}" checked /></td><td>${esc(j.name)}</td><td class="num">${esc(j.size_text)}</td><td class="num">${j.files}</td></tr>`
        )
        .join("")}</tbody>
    </table>`
        : `<p class="muted">点击“扫描垃圾”开始统计。</p>`
    }

    <h3 class="group-title">目录空间分析</h3>
    <div class="toolbar">
      <input class="input grow" id="anaPath" value="${esc(ana.path)}" placeholder="要分析的目录，如 C:\\ 或 C:\\Users" />
      <button class="btn" id="btnAnalyze">分析</button>
      ${ana.rows ? `<button class="btn ghost" id="btnAnaUp">返回上一级</button>` : ""}
    </div>
    ${
      ana.rows
        ? `<table class="table">
      <thead><tr><th>名称</th><th class="num">大小</th><th class="num">文件数</th><th></th></tr></thead>
      <tbody>${ana.rows
        .map(
          (r, i) =>
            `<tr${r.is_dir ? ` class="clickable" data-ana="${i}"` : ""}><td>${r.is_dir ? "📁 " : "📄 "}${esc(r.name)}</td><td class="num">${esc(r.size_text)}</td><td class="num">${r.files}</td><td>${r.is_dir ? `<span class="muted">点击进入</span>` : ""}</td></tr>`
        )
        .join("")}</tbody>
    </table>`
        : ""
    }`;

  $("#btnJunkScan", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      S.diskJunk = await invoke("disk_scan");
      renderContent();
    })
  );
  if ($("#junkAll", root)) {
    $("#junkAll", root).addEventListener("change", (e) => $$("input[data-junk]", root).forEach((c) => (c.checked = e.target.checked)));
  }
  $("#btnJunkClean", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const ids = $$("input[data-junk]", root).filter((c) => c.checked).map((c) => c.dataset.junk);
      if (!ids.length) return logLocal("WARN", "Disk", "请先勾选要清理的分类。");
      if (!confirm(`确定清理所选的 ${ids.length} 类垃圾吗？清理后不可恢复。`)) return;
      const res = await invoke("disk_clean", { ids });
      S.junkFreed = res.freed_text;
      S.diskJunk = res.items;
      renderContent();
    })
  );
  $("#btnAnalyze", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const path = $("#anaPath", root).value.trim();
      if (!path) return;
      S.diskAnalyze.path = path;
      S.diskAnalyze.rows = await invoke("disk_analyze", { path });
      renderContent();
    })
  );
  if ($("#btnAnaUp", root)) {
    $("#btnAnaUp", root).addEventListener("click", (e) =>
      runTask(e.target, async () => {
        const p = ana.path.replace(/[\\/]+$/, "");
        const idx = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
        S.diskAnalyze.path = idx > 0 ? p.slice(0, idx) : "C:\\";
        S.diskAnalyze.rows = await invoke("disk_analyze", { path: S.diskAnalyze.path });
        renderContent();
      })
    );
  }
  $$("tr[data-ana]", root).forEach((tr) =>
    tr.addEventListener("click", () =>
      runTask(null, async () => {
        const row = S.diskAnalyze.rows[Number(tr.dataset.ana)];
        if (!row || !row.is_dir) return;
        S.diskAnalyze.path = row.path;
        S.diskAnalyze.rows = await invoke("disk_analyze", { path: row.path });
        renderContent();
      })
    )
  );
}

// ---------------------------------------------------------------------------
// 网络诊断
// ---------------------------------------------------------------------------
function netOut(id, html) {
  const el = document.getElementById(id);
  if (el) el.innerHTML = html;
}

function renderNet(root) {
  const primaryIp = (S.net.local && S.net.local.primaryIp) || "";
  const subnetDefault = primaryIp ? primaryIp.split(".").slice(0, 3).join(".") : "192.168.1";
  root.innerHTML = `
    <h2 class="section-title">网络诊断</h2>
    <p class="section-desc">常用网络排障工具集：连通性、端口、网段、DNS、共享会话、测速与 IP 计算。</p>
    <div class="tool-grid">
      <div class="tool-card">
        <h4>本机网络</h4>
        <div class="row"><button class="btn ghost" id="btnNetLocal">读取网卡与 IP</button></div>
        <div id="outLocal"></div>
      </div>
      <div class="tool-card">
        <h4>Ping</h4>
        <div class="row"><input class="input" id="pingHost" placeholder="目标主机 / IP" value="" /><input class="input w-auto" id="pingCount" value="4" style="max-width:64px" /><button class="btn" id="btnPing">开始</button></div>
        <pre class="output hidden" id="outPing"></pre>
      </div>
      <div class="tool-card">
        <h4>路由追踪（tracert）</h4>
        <div class="row"><input class="input" id="traceHost" placeholder="目标主机 / IP" /><button class="btn" id="btnTrace">开始</button></div>
        <pre class="output hidden" id="outTrace"></pre>
      </div>
      <div class="tool-card">
        <h4>端口扫描</h4>
        <div class="row"><input class="input" id="portHost" placeholder="目标主机 / IP" /><input class="input" id="portList" value="80,443,445,3389,135" style="max-width:170px" /><input class="input w-auto" id="portTimeout" value="600" style="max-width:70px" /><button class="btn" id="btnPortScan">扫描</button></div>
        <div id="outPorts"></div>
      </div>
      <div class="tool-card">
        <h4>局域网存活主机扫描</h4>
        <div class="row"><input class="input" id="lanSubnet" value="${esc(subnetDefault)}" placeholder="如 192.168.1" /><button class="btn" id="btnLanScan">扫描 1-254</button></div>
        <div id="outLan"></div>
      </div>
      <div class="tool-card">
        <h4>TCP / UDP 会话</h4>
        <div class="row"><button class="btn ghost" id="btnSessions">读取 netstat -ano</button></div>
        <div id="outSessions"></div>
      </div>
      <div class="tool-card">
        <h4>DNS 解析</h4>
        <div class="row"><input class="input" id="dnsHost" placeholder="域名" /><button class="btn" id="btnDns">解析</button></div>
        <div id="outDns"></div>
      </div>
      <div class="tool-card">
        <h4>HTTP 下载测速</h4>
        <div class="row"><input class="input" id="speedUrl" value="https://mirrors.aliyun.com/ubuntu/ls-lR.gz" /><button class="btn" id="btnSpeed">测速</button></div>
        <div id="outSpeed"></div>
      </div>
      <div class="tool-card">
        <h4>DNS 服务器基准测试</h4>
        <div class="row"><input class="input" id="dnsBenchDomain" value="www.baidu.com" /><button class="btn" id="btnDnsBench">测试</button></div>
        <div id="outDnsBench"></div>
      </div>
      <div class="tool-card">
        <h4>IP 子网计算</h4>
        <div class="row"><input class="input" id="ipCalcInput" value="192.168.1.10/24" /><button class="btn" id="btnIpCalc">计算</button></div>
        <div id="outIpCalc"></div>
      </div>
      <div class="tool-card">
        <h4>Wake-on-LAN</h4>
        <div class="row"><input class="input" id="wolMac" placeholder="MAC 地址，如 00-11-22-33-44-55" /><button class="btn" id="btnWol">发送魔术包</button></div>
      </div>
    </div>`;

  const showPre = (id, text) => {
    const el = $(id, root);
    el.classList.remove("hidden");
    el.textContent = text || "（无输出）";
  };

  $("#btnNetLocal", root).addEventListener("click", async () => {
    const info = await invoke("net_local_info");
    S.net.local = info;
    netOut(
      "outLocal",
      `<table class="table"><thead><tr><th>网卡</th><th>IP</th><th>网关</th><th>DHCP</th></tr></thead><tbody>${info.adapters
        .map((a) => `<tr><td>${esc(a.description)}</td><td>${esc(a.ip || "-")}</td><td>${esc(a.gateway || "-")}</td><td>${a.dhcp ? esc(a.dhcp_server || "是") : "否"}</td></tr>`)
        .join("")}</tbody></table>`
    );
  });
  $("#btnPing", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const host = $("#pingHost", root).value.trim();
      if (!host) return logLocal("WARN", "Net", "请输入 Ping 目标。");
      showPre("#outPing", "正在执行…");
      showPre("#outPing", await invoke("net_ping", { host, count: Number($("#pingCount", root).value) || 4 }));
    })
  );
  $("#btnTrace", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const host = $("#traceHost", root).value.trim();
      if (!host) return logLocal("WARN", "Net", "请输入路由追踪目标。");
      showPre("#outTrace", "正在追踪，最长约 1 分钟…");
      showPre("#outTrace", await invoke("net_traceroute", { host }));
    })
  );
  $("#btnPortScan", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const host = $("#portHost", root).value.trim();
      if (!host) return logLocal("WARN", "Net", "请输入端口扫描目标。");
      const rows = await invoke("net_port_scan", {
        host,
        ports: $("#portList", root).value,
        timeout_ms: Number($("#portTimeout", root).value) || 600,
      });
      netOut(
        "outPorts",
        `<table class="table"><thead><tr><th>端口</th><th>状态</th><th class="num">耗时</th></tr></thead><tbody>${rows
          .map((r) => `<tr><td>${r.port}</td><td>${r.open ? `<span class="badge ok">开放</span>` : `<span class="badge unknown">关闭 / 过滤</span>`}</td><td class="num">${r.open ? r.latency_ms + " ms" : "-"}</td></tr>`)
          .join("")}</tbody></table>`
      );
    })
  );
  $("#btnLanScan", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const subnet = $("#lanSubnet", root).value.trim();
      const ips = await invoke("net_lan_scan", { subnet });
      netOut("outLan", ips.length ? `<p>存活 ${ips.length} 台：</p><p>${ips.map((ip) => `<span class="badge ok" style="margin:2px">${esc(ip)}</span>`).join(" ")}</p>` : `<p class="muted">该网段未发现存活主机。</p>`);
    })
  );
  $("#btnSessions", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const rows = await invoke("net_tcp_sessions");
      netOut(
        "outSessions",
        `<div style="max-height:260px;overflow:auto"><table class="table"><thead><tr><th>协议</th><th>本地</th><th>远程</th><th>状态</th><th>PID</th></tr></thead><tbody>${rows
          .slice(0, 300)
          .map((r) => `<tr><td>${esc(r.proto)}</td><td>${esc(r.local)}</td><td>${esc(r.remote)}</td><td>${esc(r.state)}</td><td>${esc(r.pid)}</td></tr>`)
          .join("")}</tbody></table></div>`
      );
    })
  );
  $("#btnDns", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const host = $("#dnsHost", root).value.trim();
      if (!host) return logLocal("WARN", "Net", "请输入要解析的域名。");
      const list = await invoke("net_dns_lookup", { host });
      netOut("outDns", list.length ? `<ul>${list.map((x) => `<li>${esc(x)}</li>`).join("")}</ul>` : `<p class="muted">没有解析结果。</p>`);
    })
  );
  $("#btnSpeed", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const url = $("#speedUrl", root).value.trim();
      if (!url) return logLocal("WARN", "Net", "请输入测速地址。");
      netOut("outSpeed", `<p class="muted">测速中…</p>`);
      const r = await invoke("net_http_speed", { url });
      netOut(
        "outSpeed",
        r.ok
          ? `<p>下载速度：<b>${esc(r.speed_text)}</b></p><p class="muted">下载 ${esc(r.size_text)}，耗时 ${r.seconds.toFixed(2)} 秒</p>`
          : `<p class="muted">测速失败：${esc(r.message)}</p>`
      );
    })
  );
  $("#btnDnsBench", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const domain = $("#dnsBenchDomain", root).value.trim();
      netOut("outDnsBench", `<p class="muted">测试中…</p>`);
      const rows = await invoke("net_dns_benchmark", { domain });
      netOut(
        "outDnsBench",
        `<table class="table"><thead><tr><th>DNS 提供商</th><th>服务器</th><th class="num">最快响应</th></tr></thead><tbody>${rows
          .map((r) => `<tr><td>${esc(r.provider)}</td><td>${esc(r.server)}</td><td class="num">${r.ms != null ? r.ms + " ms" : "超时 / 失败"}</td></tr>`)
          .join("")}</tbody></table>`
      );
    })
  );
  $("#btnIpCalc", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const input = $("#ipCalcInput", root).value.trim();
      try {
        const r = await invoke("net_ip_calc", { input });
        netOut(
          "outIpCalc",
          `<table class="table"><tbody>
            <tr><th>地址</th><td>${esc(r.address)}/${r.prefix}</td></tr>
            <tr><th>子网掩码</th><td>${esc(r.netmask)}（反掩码 ${esc(r.wildcard)}）</td></tr>
            <tr><th>网络地址</th><td>${esc(r.network)}</td></tr>
            <tr><th>广播地址</th><td>${esc(r.broadcast)}</td></tr>
            <tr><th>可用主机范围</th><td>${esc(r.first_host)} ~ ${esc(r.last_host)}</td></tr>
            <tr><th>可用主机数</th><td>${r.host_count}（总地址 ${r.total_addresses}）</td></tr>
            <tr><th>类别 / 私有</th><td>${esc(r.ip_class)} / ${r.is_private ? "私有地址" : "公网地址"}</td></tr>
          </tbody></table>`
        );
      } catch (err) {
        netOut("outIpCalc", `<p class="muted">${esc(String(err))}</p>`);
      }
    })
  );
  $("#btnWol", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const mac = $("#wolMac", root).value.trim();
      if (!mac) return logLocal("WARN", "Net", "请输入 MAC 地址。");
      try {
        await invoke("net_wol", { mac });
        logLocal("INFO", "Net", `已发送 Wake-on-LAN 魔术包：${mac}`);
      } catch (err) {
        logLocal("ERROR", "Net", String(err));
      }
    })
  );
}

// ---------------------------------------------------------------------------
// 装机体检
// ---------------------------------------------------------------------------
function renderBaseline(root) {
  const rows = S.baseline;
  root.innerHTML = `
    <h2 class="section-title">装机体检</h2>
    <p class="section-desc">按 data/baseline.json 的检查项采集本机事实并逐条给出结论（通过 / 警告 / 失败 / 未知）。</p>
    <div class="toolbar"><button class="btn" id="btnBaseline">开始体检</button></div>
    ${
      rows
        ? `<table class="table">
      <thead><tr><th style="width:90px">状态</th><th style="width:200px">检查项</th><th>详情</th><th style="width:120px">分组</th></tr></thead>
      <tbody>${rows
        .map((r) => {
          const cls = r.status === "pass" ? "ok" : r.status === "fail" ? "fail" : r.status === "unknown" ? "unknown" : r.status === "warn" ? "warn" : "info";
          const label = { pass: "通过", fail: "失败", warn: "警告", info: "提示", unknown: "未知" }[r.status] || r.status;
          return `<tr><td><span class="badge ${cls}">${label}</span></td><td><b>${esc(r.label)}</b><br/><span class="muted">${esc(r.id)}</span></td><td>${esc(r.detail)}${r.hint ? `<div class="muted mt-8">💡 ${esc(r.hint)}</div>` : ""}${r.fix_text ? `<div class="muted">修复建议：${esc(r.fix_text)}</div>` : ""}</td><td>${esc(r.group)}</td></tr>`;
        })
        .join("")}</tbody>
    </table>`
        : ""
    }`;
  $("#btnBaseline", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      S.baseline = await invoke("baseline_check");
      renderContent();
    })
  );
}

// ---------------------------------------------------------------------------
// 功能组件
// ---------------------------------------------------------------------------
function featureEntries() {
  const f = S.catalog.feature || {};
  return Object.entries(f).filter(([, v]) => Array.isArray(v.feature) && v.feature.length);
}

function renderFeatures(root) {
  const entries = featureEntries();
  const res = S.featureResults;
  root.innerHTML = `
    <h2 class="section-title">Windows 功能组件</h2>
    <p class="section-desc">通过 DISM 启用或关闭可选功能（.NET、Hyper-V、WSL 等）。建议一次只处理少量条目，DISM 执行期间请耐心等待。</p>
    <div class="toolbar">
      <button class="btn" id="btnFeatureEnable">启用所选</button>
      <button class="btn warn" id="btnFeatureDisable">关闭所选</button>
    </div>
    <div class="item-list">
      ${entries
        .map(
          ([key, v]) =>
            `<div class="item"><input type="checkbox" data-feature="${esc(key)}" ${S.sel.features.has(key) ? "checked" : ""} />
            <div><div class="name">${esc(v.Content || key)} <span class="cat">· ${esc(v.category || "")}</span></div>
            <div class="desc">${esc(v.Description || "")}</div>
            <div class="meta">${esc((v.feature || []).join(", "))}</div></div></div>`
        )
        .join("")}
    </div>
    ${
      res
        ? `<h3 class="group-title">本次结果</h3><table class="table"><thead><tr><th>功能</th><th>结果</th><th>说明</th></tr></thead><tbody>${res
            .map((r) => `<tr><td>${esc(r.feature)}</td><td><span class="badge ${r.ok ? "ok" : "fail"}">${r.ok ? "成功" : "失败"}</span></td><td>${esc(r.message)}</td></tr>`)
            .join("")}</tbody></table>`
        : ""
    }`;
  $$("input[data-feature]", root).forEach((el) =>
    el.addEventListener("change", () => {
      const k = el.dataset.feature;
      if (el.checked) S.sel.features.add(k); else S.sel.features.delete(k);
    })
  );
  const run = (btn, enable) =>
    runTask(btn, async () => {
      const names = [];
      for (const [key, v] of entries) {
        if (S.sel.features.has(key)) names.push(...(v.feature || []));
      }
      if (!names.length) return logLocal("WARN", "Feature", "请先勾选至少一个功能组件。");
      if (!confirm(`将${enable ? "启用" : "关闭"} ${names.length} 个 Windows 功能，确定继续吗？`)) return;
      S.featureResults = await invoke("feature_set", { features: names, enable });
      renderContent();
    });
  $("#btnFeatureEnable", root).addEventListener("click", (e) => run(e.target, true));
  $("#btnFeatureDisable", root).addEventListener("click", (e) => run(e.target, false));
}

// ---------------------------------------------------------------------------
// 打印共享
// ---------------------------------------------------------------------------
async function loadPrinters() {
  try {
    S.printers = await invoke("printer_list");
    S.shares = await invoke("printer_shares");
    S.printerCfg = await invoke("printer_config");
    if (S.tab === "printers") renderContent();
  } catch (e) {
    logLocal("ERROR", "Printer", String(e));
  }
}

function renderPrinters(root) {
  const printers = S.printers || [];
  const shares = S.shares || [];
  const cfg = S.printerCfg;
  root.innerHTML = `
    <h2 class="section-title">打印与共享</h2>
    <p class="section-desc">管理本机默认打印机、映射站点共享目录，以及查看/保存本机打印配置覆盖（保存位置：%LOCALAPPDATA%\\winutil\\entprinters.user.json）。</p>

    <h3 class="group-title">本机打印机</h3>
    <div class="toolbar"><button class="btn ghost" id="btnRefreshPrinters">刷新打印机列表</button></div>
    <table class="table">
      <thead><tr><th>打印机</th><th>端口</th><th>驱动</th><th>默认</th><th></th></tr></thead>
      <tbody>${
        printers
          .map(
            (p) =>
              `<tr><td>${esc(p.name)}</td><td>${esc(p.port || "-")}</td><td>${esc(p.driver || "-")}</td><td>${p.is_default ? `<span class="badge ok">默认</span>` : ""}</td><td>${p.is_default ? "" : `<button class="btn tiny ghost" data-setdef="${esc(p.name)}">设为默认</button>`}</td></tr>`
          )
          .join("") || `<tr><td colspan="5" class="muted">未读取到打印机。</td></tr>`
      }</tbody>
    </table>

    <h3 class="group-title">共享目录</h3>
    <table class="table">
      <thead><tr><th>名称</th><th>路径</th><th>盘符</th><th>状态</th><th></th></tr></thead>
      <tbody>${
        shares
          .map(
            (s, i) =>
              `<tr><td>${esc(s.name)}</td><td>${esc(s.paths.join(" ; "))}</td><td>${esc(cfg?.shares?.[i]?.Drive || "")}</td><td>${
                s.reachable ? `<span class="badge ok">可达</span>` : `<span class="badge warn">${esc(s.error || "不可达")}</span>`
              }</td><td><button class="btn tiny ghost" data-map="${i}">映射</button> <button class="btn tiny ghost" data-unmap="${i}">取消映射</button></td></tr>`
          )
          .join("") || `<tr><td colspan="5" class="muted">配置里没有共享目录。</td></tr>`
      }</tbody>
    </table>

    <h3 class="group-title">站点打印配置（JSON）</h3>
    <p class="muted">可直接编辑后保存为本机覆盖配置；数组（打印机/共享列表）整体替换。</p>
    <textarea id="printerCfgText" rows="16">${esc(cfg ? JSON.stringify(cfg, null, 2) : "{}")}</textarea>
    <div class="toolbar mt-8">
      <button class="btn" id="btnSavePrinterCfg">保存本机配置</button>
      <button class="btn ghost" id="btnResetPrinterCfg">恢复内置站点配置</button>
    </div>`;

  $("#btnRefreshPrinters", root).addEventListener("click", () => loadPrinters());
  $$("button[data-setdef]", root).forEach((btn) =>
    btn.addEventListener("click", () =>
      runTask(btn, async () => {
        await invoke("printer_set_default", { name: btn.dataset.setdef });
        await loadPrinters();
      })
    )
  );
  $$("button[data-map]", root).forEach((btn) =>
    btn.addEventListener("click", () =>
      runTask(btn, async () => {
        const share = (cfg?.shares || [])[Number(btn.dataset.map)];
        if (!share) return;
        const ip = share.Paths?.[0] || "";
        await invoke("printer_map_share", {
          path: ip,
          drive: share.Drive || "",
          user: share.User || "",
          pass: share.Pass || "",
        });
        await loadPrinters();
      })
    )
  );
  $$("button[data-unmap]", root).forEach((btn) =>
    btn.addEventListener("click", () =>
      runTask(btn, async () => {
        const share = (cfg?.shares || [])[Number(btn.dataset.unmap)];
        if (!share || !share.Drive) return;
        await invoke("printer_unmap_share", { drive: share.Drive });
        await loadPrinters();
      })
    )
  );
  $("#btnSavePrinterCfg", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      let obj;
      try {
        obj = JSON.parse($("#printerCfgText", root).value);
      } catch (err) {
        return logLocal("ERROR", "Printer", `JSON 解析失败：${err}`);
      }
      S.printerCfg = await invoke("printer_save_config", { config: obj });
      await loadPrinters();
      renderContent();
    })
  );
  $("#btnResetPrinterCfg", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      if (!confirm("确定删除本机覆盖配置，恢复内置站点配置吗？")) return;
      S.printerCfg = await invoke("printer_reset_config");
      await loadPrinters();
      renderContent();
    })
  );
}

// ---------------------------------------------------------------------------
// AppX
// ---------------------------------------------------------------------------
function renderAppx(root) {
  const entries = Object.entries(S.catalog.appx || {});
  const inst = S.appxInstalled;
  const res = S.appxRows;
  root.innerHTML = `
    <h2 class="section-title">AppX 应用包</h2>
    <p class="section-desc">移除不需要的系统自带应用包（同时尝试移除预置包）。列表与移除调用 Windows 提供的 Appx PowerShell 接口，逻辑编排在 Rust 侧。</p>
    <div class="toolbar">
      <button class="btn danger" id="btnAppxRemove">移除所选</button>
      <button class="btn ghost" id="btnAppxList">列出已安装的 AppX 包</button>
    </div>
    <div class="item-list">
      ${entries
        .map(
          ([key, v]) =>
            `<div class="item"><input type="checkbox" data-appx="${esc(v.PackageId || key)}" ${S.sel.appx.has(key) ? "checked" : ""} />
            <div><div class="name">${esc(v.Content || key)} <span class="cat">· ${esc(v.Category || "")}</span></div>
            <div class="desc">${esc(v.Description || "")}</div>
            <div class="meta">${esc(v.PackageId || "")}</div></div></div>`
        )
        .join("")}
    </div>
    ${
      res
        ? `<h3 class="group-title">移除结果</h3><table class="table"><thead><tr><th>包</th><th>结果</th><th>说明</th></tr></thead><tbody>${res
            .map((r) => `<tr><td>${esc(r.feature)}</td><td><span class="badge ${r.ok ? "ok" : "fail"}">${r.ok ? "成功" : "失败"}</span></td><td>${esc(r.message)}</td></tr>`)
            .join("")}</tbody></table>`
        : ""
    }
    ${
      inst
        ? `<h3 class="group-title">已安装的 AppX 包（${inst.length}）</h3>
      <table class="table"><thead><tr><th>名称</th><th>版本</th><th>完整包名</th></tr></thead><tbody>${inst
        .slice(0, 400)
        .map((p) => `<tr><td>${esc(p.name)}</td><td>${esc(p.version)}</td><td>${esc(p.package_full_name)}</td></tr>`)
        .join("")}</tbody></table>`
        : ""
    }`;
  $$("input[data-appx]", root).forEach((el) =>
    el.addEventListener("change", () => {
      const entry = entries.find(([, v]) => (v.PackageId || "") === el.dataset.appx);
      if (!entry) return;
      if (el.checked) S.sel.appx.add(entry[0]); else S.sel.appx.delete(entry[0]);
    })
  );
  $("#btnAppxList", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      S.appxInstalled = await invoke("appx_list");
      renderContent();
    })
  );
  $("#btnAppxRemove", root).addEventListener("click", (e) =>
    runTask(e.target, async () => {
      const ids = entries.filter(([k]) => S.sel.appx.has(k)).map(([, v]) => v.PackageId).filter(Boolean);
      if (!ids.length) return logLocal("WARN", "AppX", "请先勾选要移除的 AppX 应用。");
      if (!confirm(`确定移除所选的 ${ids.length} 个 AppX 应用包吗？`)) return;
      S.appxRows = await invoke("appx_remove", { package_ids: ids });
      renderContent();
    })
  );
}

// ---------------------------------------------------------------------------
// 配置导入导出
// ---------------------------------------------------------------------------
function collectSelection() {
  return [
    ...Array.from(S.sel.apps),
    ...Array.from(S.sel.tweaks),
    ...Array.from(S.sel.features),
    ...Array.from(S.sel.appx),
  ];
}

function applyFlatSelection(flat) {
  S.sel = { apps: new Set(), tweaks: new Set(), features: new Set(), appx: new Set() };
  const { applications, tweaks, feature, appx } = S.catalog;
  let skipped = 0;
  for (const key of flat) {
    if (typeof key !== "string") continue;
    if (/^WPFInstall/.test(key) && applications[key]) S.sel.apps.add(key);
    else if (/^WPFTweak/.test(key) && tweaks[key]) S.sel.tweaks.add(key);
    else if (/^WPFAppx/.test(key) && appx[key]) S.sel.appx.add(key);
    else if (/^WPFFeature/.test(key) && feature[key]) S.sel.features.add(key);
    else skipped += 1;
  }
  logLocal("INFO", "Impex", `导入完成：应用 ${S.sel.apps.size}，优化 ${S.sel.tweaks.size}，功能 ${S.sel.features.size}，AppX ${S.sel.appx.size}${skipped ? `，忽略 ${skipped} 项` : ""}`);
  renderContent();
}

function bindGlobal() {
  $("#btnExport").addEventListener("click", () => {
    const flat = collectSelection();
    if (!flat.length) return logLocal("WARN", "Impex", "没有可导出的选择。请先勾选应用、优化、功能或 AppX。");
    downloadJson("entops-selection.json", flat);
    logLocal("INFO", "Impex", `已导出 ${flat.length} 项选择。`);
  });
  $("#btnImport").addEventListener("click", () => $("#fileImport").click());
  $("#fileImport").addEventListener("change", (e) => {
    const file = e.target.files[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      try {
        const data = JSON.parse(reader.result);
        let flat = [];
        if (Array.isArray(data)) {
          flat = data;
        } else if (data && typeof data === "object") {
          // 兼容旧版 WinUtil 配置结构：{ Install: [...], WPFInstall: {...}, ... }
          for (const [k, v] of Object.entries(data)) {
            if (!/^WPF(Install|Tweaks|Toggle|Feature|Appx)/.test(k)) continue;
            if (Array.isArray(v)) flat.push(...v.filter((x) => typeof x === "string"));
            else if (v && typeof v === "object") flat.push(...Object.keys(v));
          }
        }
        applyFlatSelection(flat);
      } catch (err) {
        logLocal("ERROR", "Impex", `导入失败：${err}`);
      }
      e.target.value = "";
    };
    reader.readAsText(file, "utf-8");
  });

  $("#btnClearLogs").addEventListener("click", async () => {
    await invoke("clear_logs");
    $("#logBody").innerHTML = "";
  });
  $("#btnToggleLogs").addEventListener("click", (e) => {
    const d = $("#logDrawer");
    d.classList.toggle("collapsed");
    e.target.textContent = d.classList.contains("collapsed") ? "展开" : "收起";
  });
}

// ---------------------------------------------------------------------------
// 启动
// ---------------------------------------------------------------------------
async function init() {
  try {
    S.catalog = await invoke("catalog");
  } catch (e) {
    document.body.innerHTML = `<pre style="padding:20px;color:#f88">加载内置配置失败：${esc(e)}</pre>`;
    return;
  }
  S.isAdmin = await invoke("is_admin");
  const pill = $("#adminPill");
  pill.textContent = S.isAdmin ? "管理员已授权" : "普通权限（建议以管理员运行）";
  pill.classList.add(S.isAdmin ? "admin" : "user");

  const logs = await invoke("get_logs");
  logs.forEach(appendLogLine);
  await listen("entops://log", (event) => appendLogLine(event.payload));
  await listen("entops://progress", (event) => updateProgress(event.payload));

  bindGlobal();
  renderNav();
  renderContent();
  loadOverview();

  // 预加载常用数据（不阻塞界面）
  invoke("disk_drives").then((d) => { S.diskDrives = d; if (S.tab === "disk") renderContent(); }).catch(() => {});
  invoke("net_local_info").then((i) => { S.net.local = i; }).catch(() => {});
  loadPrinters();
}

window.addEventListener("DOMContentLoaded", init);