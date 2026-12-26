# Power Lens

一个用 **Rust + 原生 WinUI 3** 编写的 Windows 11 实时功耗监控小工具。它不以折线图为中心，而是把当前功率画成一张 **Sankey 功率去向图**：从哪里取电、有多少瓦进入电池或 SoC、还有多少来自估算。

![Power Lens 界面截图](Preview.webp)

界面截图摄于 175% 缩放的 2560×1600 屏幕。应用声明 Per-Monitor V2 DPI 感知，所有文字、色带和节点都是原生矢量 XAML。

## 功能

- **功率去向图**：电池 / PD 适配器 → 主机负载 → 电池充电、APU 封装、其余硬件。
- **实测数据**
  - 电池充电功率、放电功率、电流、电压、电量、剩余 / 满充容量（WMI 电量计 `BatteryStatus`）
  - APU 封装功耗、CPU、核显 GPU、NPU 功耗（Windows Energy Meter 原始累计能量计数器差分）
- **估算数据**（均以 `≈` 标识）
  - PD 适配器输出功率
  - 整机负载与其余硬件总功耗
  - 显示面板、内存 / SSD / 网络 / 风扇等、NVIDIA 独显的估算拆分
- **原生 WinUI 3 交互**：Fluent 标题栏、Mica 背景、原生 ToggleButton 置顶、系统托盘图标与右键菜单、单实例唤回。
- **高 DPI 清晰渲染**：`PerMonitorV2`，在 175% 缩放的 2560×1600 屏幕上按物理像素绘制，不经过位图拉伸。
- **纯本地**：不联网、无遥测、不需要管理员权限。

## 截图里的一组真实读数

以下只是某个充电时刻的示例，数值会实时变化：

| 项目 | 读数 | 性质 |
|---|---:|---|
| 电池充电功率 | +27.7 W | 实测 |
| APU 封装 | 26.8 W | 实测（CPU 15.3 / 核显 6.6 / NPU 0.0 W） |
| 整机负载 | ≈ 37.6 W | 估算 |
| 其余硬件 | ≈ 10.8 W | 估算（显示 ≈4.4 / 内存·SSD·网络·风扇等 ≈6.4 / 独显休眠 ≈0.0 W） |
| PD 适配器输出 | ≈ 67.1 W | 估算，含充电转换损耗 ≈1.77 W |

## 数据口径：哪些是实测，哪些是估算

### 实测

| 指标 | 来源 | 说明 |
|---|---|---|
| 电池充电 / 放电功率 | `root\WMI` → `BatteryStatus.ChargeRate / DischargeRate` | 电量计在电池端测得的功率，单位 mW，平滑后显示 |
| 电池电压、电流、容量 | `BatteryStatus`、`BatteryFullChargedCapacity`、`Win32_Battery` | 电流 = 电池功率 / 电压 |
| CPU / 核显 / NPU / APU | `Win32_PerfRawData_PowerMeterCounter_EnergyMeter` | 对累计能量计数器做时间差分换算为瓦；APU/Socket 为封装级功耗 |

用电池时，**放电功率就是整机的实测输入功率**。此时“其余系统”= 放电功率 − APU 功耗，也是一个实测差值。

### 估算模型

Windows 没有把 PD 适配器的实际输入功率、屏幕和硬盘等外设的独立功耗暴露给普通应用，所以这部分必须建模。`src/estimator.rs` 的模型专门针对作者这台 **ASUS TX Air FA401KM** 调校：

1. **非 APU 基线自校准**  
   用电池供电时，`observed_rest = 整机放电功率 − APU 功耗`。这是一个真实观测值。程序用指数滑动平均更新基线，并保存到：
   `%LOCALAPPDATA%\PowerLens\estimator_state.txt`  
   下次插电时，用这个基线估算“其余硬件”。基线只在独显休眠、观测值合理时更新。
2. **显示面板随亮度变化**  
   通过 `WmiMonitorBrightness` 读取实际亮度百分比（例如 56%），模型为：
   `显示 ≈ 2.2 W + 4.0 W × 亮度 / 100`  
   非 APU 基线随亮度与参考亮度（56%）的偏差调整。
3. **独显**  
   枚举 `Win32_VideoController` 判断 NVIDIA 独显是否唤醒；休眠时计 0 W。唤醒后优先运行本机的 `nvidia-smi` 读取实际功耗；若没有权限读取，则退回约 3.5 W 的待机估算并明确标为估算。
4. **充电转换损耗与适配器输出**  
   假设电池充电链路效率约 94%：
   `PD 输出估算 ≈ (APU 实测 + 其余硬件估算) + 电池充电功率 / 0.94`  
   两者之差为估算的充电转换损耗。这里的 PD 输出是适配器交给笔记本的直流输出估算，不是墙插端输入；墙插功耗还要加适配器自身损耗，通常会更高。

### 精度边界

- 这是监控与学习用途的估算，不是电表，不适合计费、硬件保护或功耗合规测试。
- 在本机正常办公 / 充电工况下，PD 输出总估算的经验误差目标约为 ±2–3 W；首次运行、尚未积累电池模式样本时使用内置基线（非 APU ≈10.8 W）。
- 分项拆分（显示面板、内存 / SSD / 网络 / 风扇等）是按硬件模型和实测余量做的分配；分项精度低于总量。
- 独显处于高负载但驱动拒绝提供功耗时，估算误差会明显增大。
- 内置参数针对 ASUS TX Air FA401KM；其他机型仍能读取实测项并自校准，但估算精度不作保证。

## 构建

### 环境

- Windows 11 x64
- Rust stable，MSVC 工具链（`x86_64-pc-windows-msvc`；测试版本 Rust 1.101.0，依赖要求 ≥1.88）
- Windows SDK 10（`rc.exe` 用于编译图标和版本资源；找不到时仍可编译，但可执行文件没有自定义图标）
- **Windows App Runtime 1.8**（Windows App SDK 运行时）。本程序使用系统已安装的框架包，不分发运行时 DLL。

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

## 项目结构

| 文件 | 作用 |
|---|---|
| `src/main.rs` | 入口：DPI 感知、单实例、窗口尺寸、采样计时器、托盘与界面事件绑定 |
| `src/app.rs` | 用 `naui-winui3::Compose` 在 Rust 中继承 WinUI 3 `Application`（COM 聚合） |
| `src/sampler.rs` | 后台线程：COM/WMI 读取电量计与 Energy Meter 累计能量，平滑、换算、发布快照 |
| `src/estimator.rs` | 可自校准的功率去向估算模型与状态持久化 |
| `src/ui.rs` | WinUI 3 XAML 外壳与每次采样生成的矢量 Sankey 图 |
| `src/tray.rs` | Win32 系统托盘图标、上下文菜单、置顶、窗口子类化与单实例事件 |
| `Assets/` | 应用图标（ICO 用于 exe/托盘，PNG 用于界面） |
| `app.rc`、`app.manifest` | 图标/版本信息与 Per-Monitor V2 DPI、长路径声明 |
| `Preview.webp` | 实机界面截图 |

## 交互

- **置顶**：标题栏按钮，将窗口设为 `WS_EX_TOPMOST`。
- **托盘**：双击托盘图标恢复窗口；右键可显示主窗口、切换置顶或退出。
- **单实例**：再次启动只会唤回已有窗口。最小化按钮会把窗口隐藏到托盘。
- 算法与 UI 均为本仓库源码，没有下载或调用闭源组件。

## 已知限制

- 适配器实际输入功率、屏幕 / SSD 等独立功耗无法从普通 Windows 接口直接取得，界面已用 `≈` 与实测项区分。
- WinUI 3 运行时由系统框架包提供；在没有 Windows App Runtime 1.8 的机器上需要在系统安装该运行时。
- “整机待机基线”需要电池模式的真实样本才能适配到其他机型或显著不同的亮度 / 外设环境。
- 独显处于混合输出或驱动拒绝查询时只能给保守待机估算。

## English overview

**Power Lens** is a native Windows 11 desktop monitor written in Rust with a real WinUI 3 UI. Instead of plotting a power history graph, it renders a live vector Sankey diagram of where power goes. Battery/APU rail measurements come from WMI; unexposed parts (PD adapter output, display, platform peripherals, idle discrete GPU) are estimated with a self-calibrating model. The app is Per-Monitor V2 DPI aware, local-only, and licensed under MIT.

## License

[MIT](LICENSE) © 2026 3cnnun.

Third-party dependencies remain under their respective licenses. WinUI 3 bindings are provided by [`naui-winui3`](https://crates.io/crates/naui-winui3), built on the [`windows`](https://crates.io/crates/windows) crate.
