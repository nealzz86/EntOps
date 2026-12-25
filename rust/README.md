---
AIGC:
  Label: "1"
  ContentProducer: 001191340100MA8QP9WJ5400000
  ProduceID: cd3e2659-20ab-4ef2-9f9b-9bf9ff6d3605:0b871e86-39ab-4e2d-9dbe-fb46bbf6f04e
  ReservedCode1: ""
  ContentPropagator: 001191340100MA8QP9WJ5400000
  PropagateID: cd3e2659-20ab-4ef2-9f9b-9bf9ff6d3605:0b871e86-39ab-4e2d-9dbe-fb46bbf6f04e
  ReservedCode2: ""
---
# 企业运维工具 EntOps —— Rust / Tauri 版

把原 `EntOps.ps1`（WinUtil 衍生的 32k 行 PowerShell + WPF 工具）重写为 **Rust 后端 + Tauri 2（WebView2）前端** 的桌面程序。

- 原目录里的 `EntOps.ps1`、`企业运维工具.exe`、`启动.bat` 保持原样未改动；Rust 版位于本目录 `rust/`。
- 业务配置（应用清单、优化项、预设、基线检查项、安全清理产品、打印共享配置、DNS 列表、AppX、功能组件）从原脚本的 `$sync.configs.*` 原样导出为 `data/*.json`，通过 `include_str!` 编译进程序。
- 发布版可执行文件：`rust/EntOps-Rust.exe`（约 8.7 MB，依赖系统自带的 WebView2 Runtime，Win10/11 默认已有）。

## 一、功能对照

| 原 PowerShell 页 / 功能 | Rust 版 | 实现方式 |
| --- | --- | --- |
| 概览（Invoke-WinUtilOverviewPopulate / Get-WinUtilEnvironmentReport） | ✅ 概览页 + 导出环境报告 JSON | Win32（GlobalMemoryStatusEx、GetAdaptersInfo、GetDiskFreeSpaceExW）、注册表、`powercfg` |
| 安装（48 个应用，winget/choco 安装/卸载/升级，预设、导入导出） | ✅ 安装页 | Rust 进程编排 `winget.exe` / `choco.exe`，退出码与原脚本逐条对齐（含 3010/1641、-1978335135 等） |
| 优化（68 个 tweak：注册表 / 服务 / InvokeScript / UndoScript） | ✅ 优化页（应用 / 撤销 / 预设） | 注册表用 winreg 原生读写；服务用 `sc.exe`；脚本片段走下面的“脚本路由” |
| 更新（禁用 / 恢复默认 / 推荐安全设置） | ✅ 更新页 | 注册表 + `sc.exe` + 枚举 `C:\Windows\System32\Tasks` 后用 `schtasks` 启用/禁用 |
| 安全清理（360 / 金山毒霸 / 腾讯电脑管家） | ✅ 安全清理页（检测 + 标准/强制清理） | 进程（tasklist/taskkill）、服务（Services 注册表镜像路径匹配 + sc）、目录（takeown/icacls/rd）、卸载表项/自启动/计划任务、RunOnce 重启后清理 |
| 磁盘分析（垃圾扫描/清理、目录占用） | ✅ 磁盘分析页 | 原 `Get-WinUtilDiskJunkDefs` 的 19 类垃圾定义完整移植；回收站用 `SHQueryRecycleBinW`/`SHEmptyRecycleBinW` |
| 网络诊断（ping/tracert/端口/网段/会话/DNS/测速/基准/IP 计算/WOL） | ✅ 网络诊断页 | ICMP 与路由用系统 `ping.exe`/`tracert.exe`；端口扫描与网段扫描用 Rust 线程 + `TcpStream::connect_timeout`；DNS 基准测试用原始 UDP DNS 报文；WOL 用 UDP 魔术包 |
| 装机体检（baseline.json 的 12 类检查） | ✅ 装机体检页 | 事实采集在 Rust；评估规则按原 `Test-WinUtilBaseline` 逐类移植 |
| 功能组件（.NET / Hyper-V / WSL 等） | ✅ 功能组件页 | `dism.exe /Online /Enable-Feature` |
| 打印共享（entprinters 配置、打印机、共享映射） | ◑ 打印共享页 | 配置读取/覆盖保存（`%LOCALAPPDATA%\winutil\entprinters.user.json`，合并规则与原脚本一致）、打印机枚举（注册表）、`SetDefaultPrinterW`、`net use` 映射/取消映射 |
| AppX | ◑ AppX 页 | 列表/移除通过系统 PowerShell 的 Appx cmdlet（Windows 仅在那里暴露该接口），编排与解析在 Rust |
| 无界面运行 `-Preset` / `-Config` | ✅ 命令行 `--preset` / `--config` | 与原来一致：预设先套用，配置在其基础上追加 |
| Win11 ISO 制作（挂载、DISM 改镜像、oscdimg、写 U 盘） | ❌ 未移植 | 依赖 oscdimg/autounattend 的长流程，未纳入本次重写 |
| 打印驱动安装（Winspool 驱动注入、自定义表单、自检页） | ❌ 未移植 | 原脚本内嵌 26KB C# P/Invoke；本次只保留配置查看/编辑、默认打印机与共享映射 |

> 状态标记：✅ 完整移植　◑ 部分移植　❌ 未移植（见文末说明）

## 二、脚本片段怎么执行（优化项里的 InvokeScript）

原 tweaks 数据里带着 PowerShell 片段。Rust 版按两层处理（`src/script.rs`）：

1. **原生快速路径**：单行/纯外部命令片段（`powercfg /hibernate off`、`icacls ...`、`DISM /Online /Set-ReservedStorageState ...`、`netsh ...`、`cleanmgr ...` 等）由 Rust 直接 `Command::new(exe)` 执行，不启动 PowerShell；`Invoke-WinUtilExplorerUpdate` 用 Win32 `SendMessageTimeoutW(WM_SETTINGCHANGE)` 广播替代。
2. **兼容回退**：真正依赖 PowerShell cmdlet 的复杂片段（如 Appx 管道、`New-Item`/`Set-ItemProperty` 组合）写成带 BOM 的临时 `.ps1`，交给系统自带的 `powershell.exe`（`-NoProfile -NonInteractive -ExecutionPolicy Bypass`）执行，输出写进日志。

这样既保证全部 68 个优化项可用，又把绝大多数系统改动留在 Rust 原生代码里。后续可把回退片段逐个改写成原生实现。

## 三、目录结构

```
rust/
├─ Cargo.toml / build.rs / tauri.conf.json / capabilities/default.json
├─ build.bat                  # 加载 MSVC 环境 + 本地 Rust 工具链后调用 cargo
├─ 启动-Rust版.bat             # 运行 EntOps-Rust.exe
├─ EntOps-Rust.exe            # 已构建的发布版（可执行）
├─ icons/                     # 应用图标（ico/png）
├─ data/                      # 从 EntOps.ps1 导出的内置 JSON 配置（11 个）
├─ ui/                        # 前端（无框架、无构建步骤）：index.html / style.css / app.js
└─ src/
   ├─ main.rs        # Tauri 命令入口、自检、无界面模式
   ├─ config.rs      # 内置配置（include_str!）
   ├─ util.rs        # 日志事件、环境变量展开、带超时的进程执行（UTF-8/GBK 解码）
   ├─ registry.rs    # winreg 读写（HKLM/HKCU/HKU/HKCR，DWord/QWord/SZ/ExpandString/MultiString/Binary/<RemoveEntry>）
   ├─ service.rs     # sc.exe / schtasks / 计划任务枚举
   ├─ script.rs      # 脚本片段原生路由 + PowerShell 兼容回退
   ├─ tweaks.rs      # tweaks 应用/撤销（registry + service + script，KeepServiceStartup 语义）
   ├─ apps.rs        # winget / choco 安装、卸载、升级、已安装探测
   ├─ updates.rs     # 三种 Windows 更新策略
   ├─ entclean.rs    # 安全软件检测与彻底清理
   ├─ disk.rs        # 垃圾定义（19 类）、扫描/清理、驱动器、目录占用分析
   ├─ net.rs         # 网络诊断工具箱
   ├─ sysinfo.rs     # 本机信息、网卡、环境报告
   ├─ baseline.rs    # 装机体检（12 类检查）
   ├─ printers.rs    # 打印配置、打印机列举/默认打印机、共享映射
   └─ features.rs    # DISM 功能组件、AppX
```

## 四、构建

需要：Rust 工具链（stable, x86_64-pc-windows-msvc）+ MSVC Build Tools + Windows SDK；Node 不是必需（前端无构建步骤）。

```bat
cd /d D:\打印\企业运维工具\rust
build.bat build --release --offline
```

- `build.bat` 会调用 `vcvars64.bat` 设置 MSVC/SDK 环境，并在未设置时使用 `RUSTUP_HOME=D:\rustup`、`CARGO_HOME=D:\cargo`；如果环境变量已设置则沿用。
- 依赖已在本机 cargo 缓存中（`--offline` 可构建）；联网环境可去掉 `--offline`。
- 产物：`target\release\entops.exe`（`tauri.conf.json` 中 `bundle.active=false`，不生成安装包）。

## 五、运行与命令行

- 图形界面：双击 `启动-Rust版.bat` 或 `EntOps-Rust.exe`（建议右键“以管理员身份运行”，很多操作需要管理员权限）。
- 自检（不建窗口，打印各模块结果）：`EntOps-Rust.exe --selftest`（加 `--disk` 会额外跑一遍垃圾扫描统计）。
- 无界面应用：
  - `EntOps-Rust.exe --preset Standard`
  - `EntOps-Rust.exe --config selection.json`（字符串数组；兼容旧版 WinUtil 对象结构）
  - 两者可同时给出：预设为基线、配置在其之上追加。

## 六、与原版行为对齐的细节

- 退出码映射：winget（0、3010/1641、-1978335135 已安装、-1978335189 无更新、-1978335107 用户范围权限）、choco（0、1641、3010、2 无需操作）。
- 注册表 `<RemoveEntry>`：值为该标记时删除该值，值不存在视为成功。
- 服务 `KeepServiceStartup`：只有服务当前启动类型与本条目的预期值一致才改动；撤销时预期值相反。
- 选择键分类：`WPFInstall*`→应用、`WPFTweak*`/`WPFToggle*`→优化、`WPFFeature*`→功能组件、`WPFAppx*`→AppX；导入时未知键会统计忽略数量。
- 打印配置覆盖：`%LOCALAPPDATA%\winutil\entprinters.user.json`，对象逐成员合并、数组整体替换。

## 七、未移植 / 已知限制

1. **Win11 ISO 制作**整页未移植（选择/修改/输出三步、oscdimg、autounattend.xml、写 U 盘）。
2. **打印驱动安装**未移植：原版通过内嵌 C# 调 Winspool（AddPrinterDriverEx/AddPrinterEx、自定义打印表单“易快报打印模式”、驱动 zip 解压注入）没有对应实现；“打印共享”页目前负责配置编辑、打印机列举与默认打印机、共享映射。
3. 安全清理未做“安全中心注册（root\SecurityCenter2 WMI）”注销，其余进程/服务/目录/注册表/卸载表项/自启动/计划任务/RunOnce 均已覆盖。
4. 原“配置”页里的一部分“修复”类按钮（NTP 时间、网络重置、更新修复等固定函数）没有逐一移植；AppX 与这些修复函数在原脚本里是硬编码逻辑而不是声明式数据。
5. 复杂优化片段仍依赖系统 PowerShell 作兼容执行器（见第二节）。
6. 界面为重建的 Web 界面（深色主题），不是 WPF XAML 的像素级复刻；交互路径（勾选→执行→日志/结果）与原版一致。
7. 构建沙箱对文件/注册表写入有限制（写注册表、写 %LOCALAPPDATA% 会被拒绝），所以需要管理员/写权限的操作需在正常桌面会话里验证；`--selftest` 已验证数据加载、概览采集、基线 12 项、磁盘 19 类扫描、IP 计算、打印机枚举、杀软检测、脚本路由等逻辑，GUI 窗口（概览页渲染）在沙箱内也已实际截屏确认。

## 八、启动问题排查（26.12.0 修复）

**症状**：双击 `EntOps-Rust.exe` 没反应 / 窗口闪一下就没了、没有报错。

**原因**：Tauri 启动时会先创建 WebView2 用户数据目录 `%LOCALAPPDATA%\com.entops.desktop`，如果这一步被拒绝访问（受限账户、杀软/勒索防护拦截、以受限方式启动等），启动会在创建窗口前失败；release 构建是窗口子系统没有控制台，panic 信息不可见，于是表现为“打不开”。

**现在的处理**：

- 启动前依次尝试几个数据目录，取第一个可写的：`%LOCALAPPDATA%\com.entops.desktop` → `%APPDATA%\EntOps` → 程序所在目录 `EntOpsData\` → `%TEMP%\EntOps`；失败会自动回退，不再依赖默认目录。
- 窗口改为在 setup 阶段自己创建（`tauri.conf.json` 的 `windows` 置空，标题/尺寸由 `main.rs` 设置）。
- 启动期任何崩溃都会弹一个“企业运维工具未能启动”的错误对话框，并把信息追加到日志：`%LOCALAPPDATA%\EntOps-startup.log`（写不了则 `%TEMP%\EntOps-startup.log` 或程序目录）。