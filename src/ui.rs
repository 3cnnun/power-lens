use crate::sampler::{PowerMode, PowerSnapshot};
use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::ToggleButton;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, ContentControl, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, UIElement};
use windows::UI::Color;
use windows_core::{HSTRING, Interface};

pub const SHELL_XAML: &str = r##"
<Grid xmlns="http://schemas.microsoft.com/winfx/2006/xaml/presentation"
      xmlns:x="http://schemas.microsoft.com/winfx/2006/xaml"
      RequestedTheme="Dark">
  <Grid.Background>
    <LinearGradientBrush StartPoint="0,0" EndPoint="1,1">
      <GradientStop Color="#FF0E1829" Offset="0" />
      <GradientStop Color="#FF080F1C" Offset="1" />
    </LinearGradientBrush>
  </Grid.Background>
  <Grid.RowDefinitions>
    <RowDefinition Height="54" />
    <RowDefinition Height="*" />
    <RowDefinition Height="44" />
  </Grid.RowDefinitions>

  <Grid x:Name="DragRegion" Grid.Row="0" Margin="24,0,152,0" Background="Transparent">
    <Grid.ColumnDefinitions>
      <ColumnDefinition Width="Auto" />
      <ColumnDefinition Width="*" />
      <ColumnDefinition Width="Auto" />
      <ColumnDefinition Width="Auto" />
    </Grid.ColumnDefinitions>
    <Image Grid.Column="0" Source="Assets/AppIcon.png" Width="34" Height="34" VerticalAlignment="Center" Margin="0,0,12,0" />
    <StackPanel Grid.Column="1" VerticalAlignment="Center">
      <TextBlock Text="Power Lens" FontFamily="Segoe UI Variable Display" FontSize="21" FontWeight="SemiBold" Foreground="#F0F7FF" />
      <TextBlock Text="功率去向监控 · Rust / WinUI 3" FontFamily="Microsoft YaHei UI" FontSize="11" Foreground="#6B84A0" Margin="0,-3,0,0" />
    </StackPanel>
    <Border x:Name="StatusPill" Grid.Column="2" CornerRadius="15" Padding="13,6" Margin="0,0,10,0"
            Background="#1A46E8B8" BorderBrush="#6646E8B8" BorderThickness="1" VerticalAlignment="Center">
      <StackPanel Orientation="Horizontal" Spacing="7">
        <Border x:Name="StatusDot" Width="7" Height="7" CornerRadius="4" Background="#46E8B8" VerticalAlignment="Center" />
        <TextBlock x:Name="StatusText" Text="正在读取电量计" FontFamily="Microsoft YaHei UI" FontSize="12.5" Foreground="#7BF2D5" />
      </StackPanel>
    </Border>
    <ToggleButton x:Name="PinButton" Grid.Column="3" Content="置顶" MinWidth="64" MinHeight="30"
                  Padding="12,4" CornerRadius="9" FontFamily="Microsoft YaHei UI" FontSize="12"
                  VerticalAlignment="Center" />
  </Grid>

  <Border Grid.Row="1" Margin="22,0,22,10" Background="#E0121E32" BorderBrush="#2A405B"
          BorderThickness="1" CornerRadius="20">
    <ContentControl x:Name="FlowHost" HorizontalAlignment="Stretch" VerticalAlignment="Stretch" />
  </Border>

  <Grid Grid.Row="2" Margin="28,0,28,8">
    <Grid.RowDefinitions>
      <RowDefinition Height="Auto" />
      <RowDefinition Height="Auto" />
    </Grid.RowDefinitions>
    <StackPanel Grid.Row="0" Orientation="Horizontal" Spacing="8" VerticalAlignment="Center" Margin="0,0,0,3">
      <Border x:Name="FooterDot" Width="5.5" Height="5.5" CornerRadius="3" Background="#65BEFF" VerticalAlignment="Center" />
      <TextBlock x:Name="FooterLiveText" Text="正在连接传感器…" FontFamily="Microsoft YaHei UI" FontSize="11.6" Foreground="#A4B7CF" />
    </StackPanel>
    <StackPanel Grid.Row="0" Orientation="Horizontal" Spacing="22" HorizontalAlignment="Right" VerticalAlignment="Center" Margin="0,0,0,3">
      <TextBlock x:Name="FooterBatteryText" Text="" FontFamily="Microsoft YaHei UI" FontSize="11.6" Foreground="#A4B7CF" />
      <TextBlock x:Name="FooterUpdatedText" Text="" FontFamily="Microsoft YaHei UI" FontSize="11.6" Foreground="#6B84A0" />
    </StackPanel>
    <TextBlock Grid.Row="1" Text="口径：充放电、处理器封装/CPU/GPU/NPU 为实测；≈ 为估算（PD输出≈整机负载估算+充电+转换损耗；显示按亮度建模，其余按本机电池基线校准）。"
               FontFamily="Microsoft YaHei UI" FontSize="11" Foreground="#6B84A0" />
  </Grid>
</Grid>
"##;

pub struct UiHandles {
    pub drag_region: UIElement,
    pub flow_host: ContentControl,
    pub pin_button: ToggleButton,
    pub status_pill: Border,
    pub status_dot: Border,
    pub status_text: TextBlock,
    pub footer_dot: Border,
    pub footer_live: TextBlock,
    pub footer_battery: TextBlock,
    pub footer_updated: TextBlock,
}

impl UiHandles {
    pub fn from_root(root: FrameworkElement) -> windows_core::Result<Self> {
        let get = |name: &str| -> windows_core::Result<windows_core::IInspectable> {
            root.FindName(&HSTRING::from(name))
        };
        let drag_region = get("DragRegion")?.cast::<UIElement>()?;
        let flow_host = get("FlowHost")?.cast::<ContentControl>()?;
        let pin_button = get("PinButton")?.cast::<ToggleButton>()?;
        let status_pill = get("StatusPill")?.cast::<Border>()?;
        let status_dot = get("StatusDot")?.cast::<Border>()?;
        let status_text = get("StatusText")?.cast::<TextBlock>()?;
        let footer_dot = get("FooterDot")?.cast::<Border>()?;
        let footer_live = get("FooterLiveText")?.cast::<TextBlock>()?;
        let footer_battery = get("FooterBatteryText")?.cast::<TextBlock>()?;
        let footer_updated = get("FooterUpdatedText")?.cast::<TextBlock>()?;
        Ok(Self {
            drag_region,
            flow_host,
            pin_button,
            status_pill,
            status_dot,
            status_text,
            footer_dot,
            footer_live,
            footer_battery,
            footer_updated,
        })
    }

    pub fn set_text(block: &TextBlock, text: &str) {
        let _ = block.SetText(&HSTRING::from(text));
    }

    pub fn set_border_color(border: &Border, argb: u32) {
        if let Ok(brush) = SolidColorBrush::new() {
            let _ = brush.SetColor(argb_to_color(argb));
            let _ = border.SetBackground(&brush);
        }
    }
}

pub fn argb_to_color(argb: u32) -> Color {
    Color {
        A: (argb >> 24) as u8,
        R: (argb >> 16) as u8,
        G: (argb >> 8) as u8,
        B: argb as u8,
    }
}

pub fn mode_color(mode: PowerMode) -> u32 {
    match mode {
        PowerMode::Charging => 0xFF46E8B8,
        PowerMode::Discharging => 0xFFFFAB5E,
        PowerMode::Hybrid => 0xFFFF8471,
        PowerMode::PluggedIdle => 0xFF65BEFF,
        PowerMode::Unknown => 0xFF6B84A0,
    }
}

pub fn mode_label(mode: PowerMode) -> &'static str {
    match mode {
        PowerMode::Charging => "外接电源 · 充电中",
        PowerMode::Discharging => "电池供电中",
        PowerMode::Hybrid => "外接电源 · 电池补电",
        PowerMode::PluggedIdle => "外接电源 · 未充电",
        PowerMode::Unknown => "正在读取电量计",
    }
}

fn fmt(v: f64, decimals: usize) -> String {
    format!("{:.*}", decimals, v.max(0.0))
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn ribbon(x1: f64, y1: f64, x2: f64, y2: f64, thickness: f64, c1: &str, c2: &str) -> String {
    let t = thickness.max(6.0);
    let dx = (x2 - x1) * 0.52;
    let top = format!(
        "M {:.1},{:.1} C {:.1},{:.1} {:.1},{:.1} {:.1},{:.1}",
        x1, y1 - t / 2.0, x1 + dx, y1 - t / 2.0, x2 - dx, y2 - t / 2.0, x2, y2 - t / 2.0
    );
    let bottom = format!(
        " L {:.1},{:.1} C {:.1},{:.1} {:.1},{:.1} {:.1},{:.1} Z",
        x2, y2 + t / 2.0, x2 - dx, y2 + t / 2.0, x1 + dx, y1 + t / 2.0, x1, y1 + t / 2.0
    );
    format!(
        concat!(
            "<Path Data=\"{}{}\" StrokeThickness=\"0\">",
            "<Path.Fill><LinearGradientBrush StartPoint=\"0,0\" EndPoint=\"1,0\">",
            "<GradientStop Color=\"{}\" Offset=\"0\"/><GradientStop Color=\"{}\" Offset=\"1\"/>",
            "</LinearGradientBrush></Path.Fill></Path>"
        ),
        top, bottom, c1, c2
    )
}

fn node(x: f64, y: f64, w: f64, h: f64, _border: &str, glow: &str, title: &str, value: &str, sub: &str, accent: &str) -> String {
    let value_size = if value.ends_with(" W") { 31 } else { 20 };
    format!(
        concat!(
            "<Border Canvas.Left=\"{:.1}\" Canvas.Top=\"{:.1}\" Width=\"{:.1}\" Height=\"{:.1}\" ",
            "CornerRadius=\"14\" Background=\"#F3132136\" BorderBrush=\"{}\" BorderThickness=\"1.2\" Padding=\"16,10\">",
            "<StackPanel VerticalAlignment=\"Center\">",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"12.5\" Foreground=\"#A4B7CF\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontWeight=\"SemiBold\" FontSize=\"{}\" Foreground=\"{}\" Margin=\"0,2,0,0\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"10.8\" Foreground=\"#8AA3BE\" TextTrimming=\"CharacterEllipsis\" Margin=\"0,2,0,0\"/>",
            "</StackPanel></Border>"
        ),
        x, y, w, h, glow, esc(title), esc(value), value_size, accent, esc(sub)
    )
}

fn node_rich(
    x: f64, y: f64, w: f64, h: f64, _border: &str, glow: &str,
    title: &str, value: &str, sub: &str, accent: &str,
    bars: Option<[(f64, &str, &str); 3]>,
) -> String {
    let mut s = format!(
        concat!(
            "<Border Canvas.Left=\"{:.1}\" Canvas.Top=\"{:.1}\" Width=\"{:.1}\" Height=\"{:.1}\" ",
            "CornerRadius=\"14\" Background=\"#F3132136\" BorderBrush=\"{}\" BorderThickness=\"1.2\" Padding=\"15,12\">",
            "<StackPanel VerticalAlignment=\"Center\">",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"12.5\" Foreground=\"#A4B7CF\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Bahnschrift SemiBold\" FontSize=\"29\" Foreground=\"{}\" Margin=\"0,1,0,0\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"10.5\" Foreground=\"#8AA3BE\" Margin=\"0,1,0,0\"/>"
        ),
        x, y, w, h, glow, esc(title), esc(value), accent, esc(sub)
    );
    if let Some(items) = bars {
        s.push_str("<StackPanel Margin=\"0,7,0,0\">");
        for (frac, label, color) in items {
            let width = (frac * (w - 34.0)).clamp(2.0, w - 34.0);
            s.push_str(&format!(
                concat!(
                    "<Grid Margin=\"0,2,0,0\"><Grid.ColumnDefinitions>",
                    "<ColumnDefinition Width=\"34\"/><ColumnDefinition Width=\"*\"/>",
                    "</Grid.ColumnDefinitions>",
                    "<TextBlock Text=\"{}\" FontFamily=\"Segoe UI Variable Display\" FontSize=\"10.5\" Foreground=\"#A4B7CF\" VerticalAlignment=\"Center\"/>",
                    "<Border Grid.Column=\"1\" Height=\"5\" CornerRadius=\"2.5\" Background=\"#1D3049\" VerticalAlignment=\"Center\">",
                    "<Border Width=\"{:.1}\" Height=\"5\" CornerRadius=\"2.5\" Background=\"{}\" HorizontalAlignment=\"Left\"/>",
                    "</Border></Grid>"
                ),
                label, width, color
            ));
        }
        s.push_str("</StackPanel>");
    }
    s.push_str("</StackPanel></Border>");
    s
}

fn breakdown_row(label: &str, value: &str) -> String {
    format!(
        concat!(
            "<Grid Margin=\"0,2,0,0\"><Grid.ColumnDefinitions>",
            "<ColumnDefinition Width=\"*\"/><ColumnDefinition Width=\"Auto\"/>",
            "</Grid.ColumnDefinitions>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"10.4\" Foreground=\"#9FB4CD\"/>",
            "<TextBlock Grid.Column=\"1\" Text=\"{}\" FontFamily=\"Bahnschrift SemiBold\" FontSize=\"10.8\" Foreground=\"#D7E4F3\"/>",
            "</Grid>"
        ),
        esc(label),
        esc(value)
    )
}

fn node_breakdown(
    x: f64, y: f64, w: f64, h: f64, glow: &str,
    title: &str, value: &str, accent: &str,
    rows: &[(String, String)],
) -> String {
    let mut s = format!(
        concat!(
            "<Border Canvas.Left=\"{:.1}\" Canvas.Top=\"{:.1}\" Width=\"{:.1}\" Height=\"{:.1}\" ",
            "CornerRadius=\"14\" Background=\"#F3132136\" BorderBrush=\"{}\" BorderThickness=\"1.2\" Padding=\"15,10\">",
            "<StackPanel VerticalAlignment=\"Center\">",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"12.2\" Foreground=\"#A4B7CF\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontWeight=\"SemiBold\" FontSize=\"29\" Foreground=\"{}\" Margin=\"0,1,0,0\"/>"
        ),
        x, y, w, h, glow, esc(title), esc(value), accent
    );
    for (label, val) in rows {
        s.push_str(&breakdown_row(label, val));
    }
    s.push_str("</StackPanel></Border>");
    s
}

fn header_badge(mode: PowerMode, summary: &str) -> String {
    let color = match mode {
        PowerMode::Charging => "#46E8B8",
        PowerMode::Discharging => "#FFAB5E",
        PowerMode::Hybrid => "#FF8471",
        PowerMode::PluggedIdle => "#65BEFF",
        PowerMode::Unknown => "#6B84A0",
    };
    format!(
        concat!(
            "<StackPanel Orientation=\"Horizontal\" Spacing=\"9\" VerticalAlignment=\"Center\">",
            "<Ellipse Width=\"8\" Height=\"8\" Fill=\"{}\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"13\" Foreground=\"#A4B7CF\"/>",
            "<TextBlock Text=\"{}\" FontFamily=\"Microsoft YaHei UI\" FontSize=\"12\" Foreground=\"{}\"/>",
            "</StackPanel>"
        ),
        color, esc(mode_label(mode)), esc(summary), color
    )
}

/// Generate a fresh vector XAML flow diagram from the latest measured snapshot.
/// All values are formatted locally (no external input), so the markup is safe.
pub fn build_flow_xaml(s: &PowerSnapshot) -> String {
    let est = &s.estimate;
    let canvas_height = if matches!(s.mode, PowerMode::Charging | PowerMode::PluggedIdle) { 470 } else { 404 };
    let mut xaml = String::new();
    xaml.push_str(&format!(
        concat!(
            "<Viewbox xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" ",
            "Stretch=\"Uniform\" HorizontalAlignment=\"Stretch\" VerticalAlignment=\"Center\">",
            "<Canvas Width=\"1080\" Height=\"{}\">"
        ),
        canvas_height
    ));

    let total = match s.mode {
        PowerMode::Discharging => s.discharge_w,
        PowerMode::Charging => s.charge_w + s.package_w,
        PowerMode::Hybrid => s.discharge_w,
        _ => 1.0,
    }.max(1.0);

    let package = s.package_w;
    let other = if s.mode == PowerMode::Discharging {
        (s.discharge_w - package).max(0.0)
    } else {
        0.0
    };

    let pkg_label = s.platform.label();
    let summary = match s.mode {
        PowerMode::Discharging => format!("整机放电 {} W（电量计实测）", fmt(s.discharge_w, 1)),
        PowerMode::Charging => format!("实测：电池充电 +{} W · {} {} W ｜ 估算：PD 输出 ≈{} W", fmt(s.charge_w, 1), pkg_label, fmt(package, 1), fmt(est.adapter_output_w, 1)),
        PowerMode::Hybrid => format!("整机由电池补电 {} W", fmt(s.discharge_w, 1)),
        PowerMode::PluggedIdle => format!("实测：{} {} W ｜ 估算：整机负载 ≈{} W", pkg_label, fmt(package, 1), fmt(est.system_load_w, 1)),
        PowerMode::Unknown => "等待电量计读数".to_string(),
    };
    xaml.push_str(&format!(
        "<Border Canvas.Left=\"0\" Canvas.Top=\"0\" Width=\"1080\" Height=\"36\" CornerRadius=\"10\" Background=\"#99152336\" Padding=\"16,6\">{}</Border>",
        header_badge(s.mode, &summary)
    ));

    let bars: [(f64, &str, &str); 3] = [
        (if package > 0.01 { (s.cpu_w / package).clamp(0.0, 1.0) } else { 0.0 }, "CPU", "#7098FF"),
        (if package > 0.01 { (s.gpu_w / package).clamp(0.0, 1.0) } else { 0.0 }, "核显", "#FFB75C"),
        (if package > 0.01 { (s.npu_w / package).clamp(0.0, 1.0) } else { 0.0 }, "NPU", "#CA9AFF"),
    ];
    let package_sub = format!("CPU {} · 核显 {} · NPU {} W", fmt(s.cpu_w, 1), fmt(s.gpu_w, 1), fmt(s.npu_w, 1));

    match s.mode {
        PowerMode::Discharging => {
            // Source -> Bus -> two destinations (package + rest of system).
            let total_t = 40.0;
            let package_t = (package / total * total_t).clamp(6.0, total_t);
            let other_t = (other / total * total_t).clamp(6.0, total_t);
            xaml.push_str(&ribbon(224.0, 210.0, 420.0, 210.0, total_t, "#66FFAB5E", "#FFAB5E"));
            xaml.push_str(&ribbon(620.0, 188.0, 800.0, 128.0, package_t, "#6665BEFF", "#65BEFF"));
            xaml.push_str(&ribbon(620.0, 234.0, 800.0, 296.0, other_t, "#6688A3C4", "#88A3C4"));

            xaml.push_str(&node(
                24.0, 155.0, 200.0, 110.0, "#FFAB5E", "#66FFAB5E",
                "电源来源 · 电池", &format!("−{} W", fmt(s.discharge_w, 1)), "整机功耗 · 电量计实测", "#FFAB5E",
            ));
            xaml.push_str(&node(
                420.0, 155.0, 200.0, 110.0, "#65BEFF", "#6665BEFF",
                "主机供电母线", &format!("{} W", fmt(s.discharge_w, 1)), "电池实际输出总功率", "#88D6FF",
            ));
            xaml.push_str(&node_rich(
                800.0, 66.0, 256.0, 136.0, "#65BEFF", "#6665BEFF",
                &format!("去向 1 · {}", pkg_label), &format!("{} W", fmt(package, 1)), &package_sub, "#88D6FF", Some(bars),
            ));
            let gpu_label = if est.dgpu_active { "NVIDIA 独显（唤醒）" } else { "NVIDIA 独显（休眠）" };
            let gpu_value = if est.dgpu_measured { format!("实测 {} W", fmt(est.dgpu_w, 1)) } else { format!("≈{} W", fmt(est.dgpu_w, 1)) };
            xaml.push_str(&node_breakdown(
                800.0, 224.0, 256.0, 144.0, "#6688A3C4",
                "去向 2 · 其余系统（估算分解）", &format!("{} W", fmt(other, 1)), "#E6EFFB",
                &[
                    ("显示面板".to_string(), format!("≈{} W", fmt(est.display_w, 1))),
                    ("内存/SSD/网络/风扇等".to_string(), format!("≈{} W", fmt(est.platform_w, 1))),
                    (gpu_label.to_string(), gpu_value),
                ],
            ));
        }
        PowerMode::Charging | PowerMode::PluggedIdle => {
            let charge = s.charge_w;
            let adapter_total = est.adapter_output_w.max(1.0);
            let package_ref = package.max(0.0);
            let charge_branch = est.charge_branch_w.max(0.0);
            let rest_est = est.rest_w.max(0.0);
            let band = 64.0;
            let charge_t = if charge_branch > 0.05 { (charge_branch / adapter_total * band).max(6.0) } else { 0.0 };
            let package_t = (package_ref / adapter_total * band).max(6.0);
            let rest_t = (rest_est / adapter_total * band).max(6.0);
            let total_t = (charge_t + package_t + rest_t).max(24.0);

            // Incoming PD power (estimated) -> system bus.
            xaml.push_str(&ribbon(244.0, 205.0, 412.0, 205.0, total_t, "#6656C8FF", "#56C8FF"));
            // Bus -> destinations, stacked proportionally to estimated adapter output.
            let mut cursor = 205.0 - total_t / 2.0;
            if charge_t > 0.0 {
                let sy = cursor + charge_t / 2.0;
                xaml.push_str(&ribbon(620.0, sy, 800.0, 96.0, charge_t, "#6646E8B8", "#46E8B8"));
                cursor += charge_t;
            }
            let sy = cursor + package_t / 2.0;
            xaml.push_str(&ribbon(620.0, sy, 800.0, 238.0, package_t, "#6665BEFF", "#65BEFF"));
            cursor += package_t;
            let sy = cursor + rest_t / 2.0;
            xaml.push_str(&ribbon(620.0, sy, 800.0, 392.0, rest_t, "#6688A3C4", "#88A3C4"));

            xaml.push_str(&node(
                24.0, 140.0, 220.0, 130.0, "#56C8FF", "#6656C8FF",
                "电源来源 · PD 适配器", &format!("≈{} W", fmt(est.adapter_output_w, 1)),
                &format!("输出估算 · 损耗≈{} W", fmt(est.charge_loss_w, 2)), "#88D6FF",
            ));
            xaml.push_str(&node(
                412.0, 143.0, 208.0, 124.0, "#56C8FF", "#6656C8FF",
                "主机负载（估算）", &format!("≈{} W", fmt(est.system_load_w, 1)),
                "封装实测 + 其余硬件估算", "#88D6FF",
            ));
            xaml.push_str(&node(
                800.0, 44.0, 256.0, 104.0, "#46E8B8", "#6646E8B8",
                "去向 1 · 电池充电", &format!("+{} W", fmt(charge, 1)), "充入电池 · 电量计实测", "#7BF2D5",
            ));
            xaml.push_str(&node_rich(
                800.0, 164.0, 256.0, 148.0, "#65BEFF", "#6665BEFF",
                &format!("去向 2 · {}（实测）", pkg_label), &format!("{} W", fmt(package, 1)), &package_sub, "#88D6FF", Some(bars),
            ));
            let gpu_label = if est.dgpu_active { "NVIDIA 独显（唤醒）" } else { "NVIDIA 独显（休眠）" };
            let gpu_value = if est.dgpu_measured { format!("实测 {} W", fmt(est.dgpu_w, 1)) } else { format!("≈{} W", fmt(est.dgpu_w, 1)) };
            xaml.push_str(&node_breakdown(
                800.0, 320.0, 256.0, 144.0, "#6688A3C4",
                "去向 3 · 其余硬件估算", &format!("≈{} W", fmt(rest_est, 1)), "#E6EFFB",
                &[
                    ("显示面板".to_string(), format!("≈{} W", fmt(est.display_w, 1))),
                    ("内存/SSD/网络/风扇等".to_string(), format!("≈{} W", fmt(est.platform_w, 1))),
                    (gpu_label.to_string(), gpu_value),
                ],
            ));
        }
        PowerMode::Hybrid => {
            let t = 36.0;
            let package_t = (package / total * t).clamp(6.0, t);
            let rest_t = ((s.discharge_w - package).max(0.0) / total * t).clamp(6.0, t);
            xaml.push_str(&ribbon(224.0, 150.0, 420.0, 195.0, 18.0, "#6656C8FF", "#56C8FF"));
            xaml.push_str(&ribbon(224.0, 270.0, 420.0, 225.0, 28.0, "#66FFAB5E", "#FFAB5E"));
            xaml.push_str(&ribbon(620.0, 185.0, 800.0, 128.0, package_t, "#6665BEFF", "#65BEFF"));
            xaml.push_str(&ribbon(620.0, 235.0, 800.0, 288.0, rest_t, "#6688A3C4", "#88A3C4"));

            xaml.push_str(&node(
                24.0, 96.0, 200.0, 104.0, "#56C8FF", "#6656C8FF",
                "来源 A · PD 适配器", "输入未公开", "外接供电中", "#88D6FF",
            ));
            xaml.push_str(&node(
                24.0, 220.0, 200.0, 104.0, "#FFAB5E", "#66FFAB5E",
                "来源 B · 电池补电", &format!("{} W", fmt(s.discharge_w, 1)), "适配器不足时电池补充", "#FFAB5E",
            ));
            xaml.push_str(&node(
                420.0, 150.0, 200.0, 110.0, "#FF8471", "#66FF8471",
                "混合供电母线", &format!("{} W", fmt(s.discharge_w, 1)), "电池补电部分为整机实测", "#FFB3A6",
            ));
            xaml.push_str(&node_rich(
                800.0, 66.0, 256.0, 136.0, "#65BEFF", "#6665BEFF",
                &format!("去向 1 · {}", pkg_label), &format!("{} W", fmt(package, 1)), &package_sub, "#88D6FF", Some(bars),
            ));
            xaml.push_str(&node(
                800.0, 224.0, 256.0, 106.0, "#88A3C4", "#6688A3C4",
                "去向 2 · 其余系统", &format!("{} W", fmt(other, 1)), "屏幕 · 独显 · 内存 · 存储 · 主板（差值）", "#C6D7EC",
            ));
        }
        PowerMode::Unknown => {
            xaml.push_str(&node(
                420.0, 145.0, 240.0, 110.0, "#6B84A0", "#666B84A0",
                "正在初始化", "--", "等待电量计与能耗计数器", "#A4B7CF",
            ));
        }
    }

    xaml.push_str("</Canvas></Viewbox>");
    xaml
}
