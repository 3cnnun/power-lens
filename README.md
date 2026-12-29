# Power Lens

一个用 **Rust + 原生 WinUI 3** 编写的 Windows 11 实时功耗监控小工具（当前版本 **4.0.0**）。它以 **动态功率流向仪表 + 实时功率脉动波形 + 紧凑系统托盘浮窗** 为核心，将抽象的瓦数转化为直观的物理能量流动、续航/充满时间估算与硬件分项占比，并在后台运行时自动进入极低功耗节能模式。

![Power Lens 界面截图](Preview.png)

界面截图摄于高 DPI Windows 11 屏幕。应用声明 Per-Monitor V2 DPI 感知，固定 XAML 节点与原生矢量图形在窗口缩放时保持文字锐利可读。

## 4.0.0 更新要点

- **全新精密仪表风格前端**：重构深色层次配色与卡片边框对比，移除刺眼的旧版撞色切换；提供 **曜石暗影 / 深空靛蓝 / 森墨青岩 / 暖炭石墨** 四套日常主题，整体联动主窗口、卡片、轨道、抽屉与托盘浮窗。
- **节日限定皮肤（护眼高对比）**：新增 **❄ 圣诞冬夜**（深松绿 + 暖星金雪花）与 **🏮 新春赤金**（暗漆红 + 鎏金祥云灯笼）节日皮肤，装饰元素严格置于卡片底层的边缘空白处，确保文字与数字始终清晰易读。
- **更真实直观的功率可视化**：
  - **动态粗细发光功率导管**：输入、电池、处理器封装、其余硬件四条支路均采用双层光晕 + 动态核心，随实时瓦数自然增粗提亮，并沿全支路以功率成正比的速度流动能量粒子。
  - **32 秒双层实时功率波形**：底部实时绘制整机总负载（按轻/中/高负载自动色温变化）与处理器封装占比，直观呈现峰谷波动、峰值与均值。
  - **直观负载与续航换算**：新增实时热负载刻度条、负载等级标签（极低待机 / 轻度办公 / 性能负载 / 高能满载）、图形化电池胶囊与实时 **预计续航 / 预计充满时间** 换算，以及处理器（CPU / 核显 / NPU）和其余硬件（显示面板 / 平台外设 / 独显）三段式堆叠占比条。
- **标题栏图标按钮与滑出式设置抽屉**：标题栏「置顶」与「设置」改用原生 `Segoe Fluent Icons` 紧凑图标按钮；设置改为右侧滑出式抽屉面板，支持点击遮罩关闭并实时展示硬件传感器连接状态。
- **Windows 11 系统托盘信息浮窗**：左键或右键单击右下角托盘图标，即可在任务栏上方弹出紧凑的圆角信息浮窗（不占任务栏/Alt+Tab，点击外部或按 Esc 自动收起），一眼查看总功率、续航/充满时间、电池状态、硬件分项与 16 段迷你波形，并支持一键打开主窗口、切换置顶、进入设置或退出；双击托盘图标直接唤回主窗口。
- **超低功耗后台运行架构**：
  - 支持「点击关闭按钮时最小化到托盘后台」（默认开启，可在设置中切换）。
  - 主窗口与托盘浮窗均隐藏后，**彻底停止 UI 刷新定时器与粒子动画（UI 线程 0 唤醒/秒）**，并为采样线程启用 Windows **EcoQoS 能效核调度**。
  - 后台提供三档节能策略：**极省电模式（默认，后台 5 秒仅轻量读取原生 `BATTERY0` IOCTL，完全跳过 WMI / UI Automation / NVML，绝不唤醒休眠独显）**、**深度休眠模式（后台 0% CPU、0 唤醒，点击托盘毫秒级唤醒）** 与 **持续波形模式（2 秒轻量 IOCTL）**。
  - 修复单实例事件监听轮询问题，改为 `WaitForSingleObject(INFINITE)` 零唤醒等待；托盘提示仅在文本实际变化时更新。

## 功能

- **功率去向图**：电池 / 外接电源适配器 → 主机负载 → 电池充电、APU / CPU 封装、其余硬件。
- **实测数据**
  - 电池充放电功率、电压、电流、电量、剩余 / 满充 / 设计容量、循环次数、健康度（原生 `BATTERY0` IOCTL，WMI 电量计回退）
  - APU / CPU 封装、CPU、核显 GPU、NPU、System Power（原生 EMI V2 优先，WMI Energy Meter 回退）
  - NVIDIA 独显功率与 GPU 利用率（NVML 直连）
- **估算数据**（均以 `≈` 标识）
  - 适配器输出功率
  - 整机负载与其余硬件总功耗
  - 显示面板、内存 / SSD / 网络 / 风扇等、未实测独显的估算拆分
- **原生 WinUI 3 交互**：Fluent 标题栏、Mica 背景、原生 ToggleButton 置顶、系统托盘图标与右键菜单（打开设置）、单实例唤回。
- **高 DPI 与缩放适配**：`PerMonitorV2`，文字保持 DIP 字号，中间色带列随窗口拉伸，放大缩小仍可读。
- **纯本地**：不联网、无遥测、不需要管理员权限。

## 截图里的一组真实读数

以下对应预览截图（外接原装电源、电池已满、未充电）的时刻，数值会实时变化：

| 项目 | 读数 | 性质 |
|---|---:|---|
| 电池充电功率 | +0.0 W | 实测（电池已充满） |
| APU 封装 | 21.8 W | 实测（CPU 9.8 / 核显 7.3 / NPU 0.0 W，EMI 原生） |
| 整机负载 | ≈ 29.7 W | 估算 |
| 其余硬件 | ≈ 7.9 W | 估算（显示 ≈4.6 / 内存·SSD·网络·风扇等 ≈1.4 / NVIDIA 独显实测 1.9 W） |
| 原装适配器输出 | ≈ 29.7 W | 估算，未充电时无充电转换损耗 |

## 数据口径：哪些是实测，哪些是估算

### 实测

| 指标 | 来源 | 说明 |
|---|---|---|
| 电池充放电功率、电压、电流、剩余容量 | `BATTERY0` 设备接口 `IOCTL_BATTERY_QUERY_STATUS` | 原生 Rate（mW）；电流 = 电池功率 / 电压；回退 `root\WMI` → `BatteryStatus` |
| 设计/满充容量、循环次数、电量百分比、健康度 | `IOCTL_BATTERY_QUERY_TAG` / `QUERY_INFORMATION` | 电量 % = `RemainingCapacity / FullChargedCapacity`，不再优先使用 `Win32_Battery` 的整数百分比；健康度 = 满充 / 设计；回退 `BatteryFullChargedCapacity` |
| CPU / 核显 / NPU / APU / System Power | `GUID_DEVICE_ENERGY_METER` EMI V2：`IOCTL_EMI_GET_METADATA` / `IOCTL_EMI_GET_MEASUREMENT` | `EMI_METADATA_V2` 提供通道名与厂商/型号字段；`AbsoluteEnergy` 单位 pWh、`AbsoluteTime` 单位 100 ns，功率换算 `W = 0.036 × ΔE / ΔT`；回退 `Win32_PerfRawData_PowerMeterCounter_EnergyMeter` |
| NVIDIA 独显功率与利用率 | 直连 `nvml.dll` | 优先 `nvmlDeviceGetTotalEnergyConsumption`（mJ 累计量差分，与采样间隔无关），回退 `nvmlDeviceGetPowerUsage`；利用率来自 `nvmlDeviceGetUtilizationRates` |

本机实测可枚举到 **9 个 EMI 设备、15 个通道**；AMD 平台包含 `Socket Power` / `Apu Power` / `System Power` / `GPU Power` / `NPU Power` / `CPU Power` 以及 `RAPL_Package0_*` 通道。电池侧本机实测设计容量 **73.0 Wh**、满充 **61.5 Wh**、健康度 **84.3%**，右下角显示健康度、满充/设计容量与循环次数。

用电池时，**放电功率就是整机的实测输入功率**。此时“其余系统”= 放电功率 − 处理器封装功耗，也是一个实测差值。

### 估算模型

Windows 没有把适配器的实际输入功率、屏幕和硬盘等外设的独立功耗暴露给普通应用，所以这部分必须建模。`src/estimator.rs` 的模型针对作者这台 **ASUS TX Air FA401KM** 调校，并支持在其他机型上自校准：

1. **非 APU 基线自校准**  
   用电池供电且满足「独显未工作，或独显功率已由 NVML 实测」时，`observed_rest = 整机放电功率 − 处理器封装功耗 − 独显实测功率`。程序用按观测功率自适应的 EWMA 更新基线，并保存到 `%LOCALAPPDATA%\PowerLens\estimator_state.txt`（连同亮度斜率与观测样本）。是否允许校准不再按 `Win32_VideoController` 名称是否含 "NVIDIA" 判断，因此 Intel + RTX 机型也能校准。
2. **显示面板随亮度变化**  
   通过 `WmiMonitorBrightness` 读取实际亮度百分比（例如 56%），模型为：
   `显示 ≈ 2.2 W + 亮度斜率 × 亮度 / 100`  
   亮度斜率默认 4.0 W/100%（范围 1.5–7.0），由放电观测值做线性回归拟合后持久化到 `estimator_state.txt`；非 APU 基线随亮度与参考亮度（56%）的偏差调整。
3. **独显**  
   由 NVML 实测功率与 GPU 利用率判断独显是否实际工作（`功率 > 0.7 W` 或 `GPU 利用率 ≥ 3%`），休眠时计 0 W；唤醒且 NVML 已给出功率时按实测计入，无法读取功率时退回约 3.5 W 的待机估算并标为估算。
4. **分段充电效率与适配器输出**  
   按充电功率分段取效率：>50 W 为 95.0%、>30 W 为 95.5%、其余 94.0%：
   `适配器输出估算 ≈ (处理器实测 + 其余硬件估算) + 电池充电功率 / 效率`  
   两者之差为估算的充电转换损耗。这里的适配器输出是交给笔记本的直流输出估算，不是墙插端输入；墙插功耗还要加适配器自身损耗，通常会更高。
5. **平滑与采样**  
   采样线程每 1 s 运行一次；电池与芯片通道按实际采样间隔 Δt 计算 EWMA 系数，源值未变化时跳过重复平滑，避免 EC 约 1 Hz 更新造成假衰减。

### 精度边界

- 这是监控与学习用途的估算，不是电表，不适合计费、硬件保护或功耗合规测试。
- 在本机正常办公 / 充电工况下，适配器输出总估算的经验误差目标约为 ±2–3 W；首次运行、尚未积累电池模式样本时使用内置基线（非 APU ≈10.8 W、亮度斜率 4.0 W/100%）。
- 分项拆分（显示面板、内存 / SSD / 网络 / 风扇等）是按硬件模型和实测余量做的分配；分项精度低于总量。
- 不同机型的 EMI 通道命名可能不同；若映射不到处理器封装通道，仍可读取电池与 NVML 实测项，但估算精度下降。可用 `POWERLENS_LOG` 收集日志中的通道名称。
- 独显处于高负载但 NVML 不可用或驱动拒绝查询时，估算误差会明显增大。
- 内置参数针对 ASUS TX Air FA401KM；其他机型仍能读取实测项并自校准，但估算精度不作保证。

## 构建

### 环境

- Windows 11 x64
- Rust stable，MSVC 工具链（`x86_64-pc-windows-msvc`；测试版本 Rust 1.101.0，依赖要求 ≥1.88）
- Windows SDK 10（`rc.exe` 用于编译图标和版本资源；找不到时仍可编译，但可执行文件没有自定义图标）
- **Windows App Runtime 1.8**（Windows App SDK 运行时）。本程序使用系统已安装的框架包，不分发运行时 DLL。

`build.rs` 会在 `C:`–`H:` 的 Windows Kits 目录、`WindowsSdkDir` 环境变量指向的 `bin` 目录以及 `RC` 环境变量指定的路径中搜索 `rc.exe`，以适配 SDK 不在 C 盘的环境。

### 命令

```powershell
.\build.ps1
```

脚本调用 `cargo build --release`，然后把可执行文件和 `Assets\` 复制到 `dist\`，直接运行 `dist\PowerLens.exe` 即可。也可以用：

```powershell
cargo build --release
Copy-Item .\Assets -Destination .\target\release\Assets -Recurse
.\target\release\PowerLens.exe
```

首次构建需要从 crates.io 下载依赖（`windows` 0.62、`naui-winui3` 0.21 等）。国内网络可在自己的 Cargo 配置中使用镜像，仓库本身不包含任何私有源或凭据。

### 诊断日志

设置 `POWERLENS_LOG` 环境变量后，程序会把启动、EMI 通道名、电池 IOCTL 容量与 NVML 连接情况追加写入 `%LOCALAPPDATA%\PowerLens\powerlens.log`（无 `LOCALAPPDATA` 时写到临时目录）：

```powershell
$env:POWERLENS_LOG = "1"
.\dist\PowerLens.exe
```

便于在不同机型上收集计数器名称与排查传感器兼容问题；未设置该变量时不写日志。

## 项目结构

| 文件 | 作用 |
|---|---|
| `src/main.rs` | 入口：DPI 感知、单实例、窗口尺寸、一次性加载 XAML、1 s UI 定时器、托盘与界面事件绑定 |
| `src/app.rs` | 用 `naui-winui3::Compose` 在 Rust 中继承 WinUI 3 `Application`（COM 聚合） |
| `src/sampler.rs` | 后台线程：电池 IOCTL / EMI V2 / NVML 与 WMI 回退读取、自适应平滑、发布 1 s 快照 |
| `src/emi.rs` | 枚举 `GUID_DEVICE_ENERGY_METER` 设备，解析 `EMI_METADATA_V2` 通道名，通过 IOCTL 差分计算原生芯片通道功率 |
| `src/battery_ioctl.rs` | 通过 `BATTERY0` 设备 IOCTL 读取设计/满充容量、循环次数与原生充放电速率 |
| `src/nvml.rs` | 直连 `nvml.dll`，读取独显累计能耗差分、即时功率与 GPU 利用率 |
| `src/source.rs` | 任务栏电池提示、PowerSupplyStatus 和自动推断 |
| `src/winio.rs` | 设备接口枚举、`CreateFileW` / `DeviceIoControl` 封装与 `POWERLENS_LOG` 诊断日志 |
| `src/estimator.rs` | 可自校准的功率去向估算模型、亮度斜率线性回归与状态持久化 |
| `src/ui.rs`、`src/shell.xaml` | 主界面：动态功率导管、32 段实时功率波形、视觉电池胶囊、设置抽屉 |
| `src/theme.rs` | 主题与高对比度节日皮肤系统（曜石暗影 / 深空靛蓝 / 森墨青岩 / 暖炭石墨 / 圣诞冬夜 / 新春赤金） |
| `src/flyout.rs`、`src/flyout.xaml` | Windows 11 系统托盘紧凑信息浮窗（多屏/高 DPI 吸附、失焦自动收起、快捷操作栏） |
| `src/tray.rs` | Win32 系统托盘图标、左/右键呼出浮窗、双击唤回主窗口、窗口可见性钩子与零唤醒单实例监听 |
| `build.rs` | 跨盘符 / 环境变量搜索 `rc.exe` 并嵌入图标与版本资源 |
| `Assets/` | 应用图标（ICO 用于 exe/托盘，PNG 用于界面） |
| `app.rc`、`app.manifest` | 图标/版本信息与 Per-Monitor V2 DPI、长路径声明 |
| `Preview.png` | 实机界面截图 |

## 交互

- **置顶**：标题栏图标按钮或托盘浮窗「置顶」，将窗口设为 `WS_EX_TOPMOST` 并双向同步状态。
- **设置**：点击标题栏齿轮图标或托盘浮窗「设置」滑出设置抽屉，可切换日常主题、圣诞/春节节日皮肤、电流粒子开关、关闭至托盘及后台节能策略；配置保存在 `%LOCALAPPDATA%\PowerLens`。
- **托盘信息浮窗**：左键或右键单击右下角托盘图标弹出紧凑实时信息浮窗（失焦或按 `Esc` 自动隐藏），双击托盘图标直接唤回主窗口。
- **后台低功耗**：默认点击关闭按钮时隐藏至托盘；隐藏后自动停止 UI 定时器与动画，启用 EcoQoS 能效调度并跳过 WMI / NVML / UIA。
- **单实例**：再次启动只会唤回已有窗口。窗口最小尺寸为 860 × 540 DIP，受屏幕可用空间限制。
- 算法与 UI 均为本仓库源码，没有下载或调用闭源组件。

## 已知限制

- 接电时如任务栏电池提示慢速充电或 Windows 报告供电不足，显示 USB-C PD。供电充足时显示原装适配器，信号未知时显示外接电源。该规则可能误判高功率 PD 或低功率非 PD 设备，无法测量墙上输入功率。
- 放电时电池速率是最可信的整机真值；充电时适配器输出只能依据实测电池充电功率与整机负载估算，或依赖厂商 EC 私有接口 / 外接功率计。
- 屏幕 / SSD 等独立功耗无法从普通 Windows 接口直接取得，界面已用 `≈` 与实测项区分。
- WinUI 3 运行时由系统框架包提供；在没有 Windows App Runtime 1.8 的机器上需要在系统安装该运行时。
- “整机待机基线”与亮度斜率需要电池模式的真实样本才能适配到其他机型或显著不同的亮度 / 外设环境。
- 没有 NVIDIA 独显、NVML 不可用或驱动拒绝查询时，独显只能按待机估算；EMI 通道命名与硬件实现因厂商而异。

## English overview

**Power Lens** 4.0.0 is a native Windows 11 desktop power telemetry app written in Rust with WinUI 3. It combines a proportional glowing power-flow diagram, a 32-second dual-layer live power waveform, battery endurance/charge-time estimation, a Windows 11 system tray flyout info popup (left/right-click tray icon), 4 daily dark themes plus high-contrast Christmas & Spring Festival holiday skins, and an ultra-low-power EcoQoS background mode that stops UI timers and skips WMI/NVML/UIA when hidden. Local-only, MIT licensed.
