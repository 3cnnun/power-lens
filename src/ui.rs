use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::ToggleButton;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, UIElement, Visibility};
use windows::UI::Color;
use windows_core::{HSTRING, Interface};

use crate::sampler::{PowerMode, PowerSnapshot};

/// Fixed, responsive WinUI 3 tree. No Viewbox uniform scaling: text keeps its
/// DIP size while the center ribbon column stretches with the window.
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
    <RowDefinition Height="48" />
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
           BorderThickness="1" CornerRadius="20" Padding="18,14">
    <ScrollViewer VerticalScrollBarVisibility="Auto" HorizontalScrollBarVisibility="Disabled"
                  VerticalScrollMode="Auto" HorizontalScrollMode="Disabled">
      <Grid x:Name="FlowRoot" MinHeight="360">
      <Grid.RowDefinitions>
        <RowDefinition Height="Auto" />
        <RowDefinition Height="*" />
      </Grid.RowDefinitions>

      <Border Grid.Row="0" CornerRadius="10" Background="#99152336" Padding="14,7" Margin="0,0,0,12">
        <StackPanel Orientation="Horizontal" Spacing="9" VerticalAlignment="Center">
          <Border x:Name="BadgeDot" Width="8" Height="8" CornerRadius="4" Background="#46E8B8" VerticalAlignment="Center" />
          <TextBlock x:Name="BadgeText" Text="正在初始化" FontFamily="Microsoft YaHei UI" FontSize="13"
                     Foreground="#A4B7CF" TextWrapping="Wrap" />
        </StackPanel>
      </Border>

      <Grid Grid.Row="1" ColumnSpacing="14">
        <Grid.ColumnDefinitions>
          <ColumnDefinition Width="1.5*" MinWidth="190" />
          <ColumnDefinition Width="1.1*" MinWidth="110" />
          <ColumnDefinition Width="1.9*" MinWidth="240" />
        </Grid.ColumnDefinitions>

        <!-- Source node -->
        <Border x:Name="SourceCard" Grid.Column="0" CornerRadius="14" Background="#F3132136"
                BorderBrush="#6656C8FF" BorderThickness="1.2" Padding="16,12" VerticalAlignment="Center">
          <StackPanel>
            <TextBlock x:Name="SourceTitle" Text="电源来源" FontFamily="Microsoft YaHei UI" FontSize="12.5" Foreground="#A4B7CF" TextWrapping="Wrap" />
            <TextBlock x:Name="SourceValue" Text="--" FontFamily="Microsoft YaHei UI" FontWeight="SemiBold" FontSize="27" Foreground="#88D6FF" Margin="0,3,0,0" TextWrapping="Wrap" />
            <TextBlock x:Name="SourceSub" Text="" FontFamily="Microsoft YaHei UI" FontSize="11" Foreground="#8AA3BE" Margin="0,4,0,0" TextWrapping="Wrap" />
          </StackPanel>
        </Border>

        <!-- Flow band + bus node -->
        <Grid Grid.Column="1" VerticalAlignment="Center">
          <Grid.RowDefinitions>
            <RowDefinition Height="Auto" />
            <RowDefinition Height="Auto" />
            <RowDefinition Height="Auto" />
            <RowDefinition Height="Auto" />
            <RowDefinition Height="Auto" />
          </Grid.RowDefinitions>
          <Border x:Name="RibbonInput" Grid.Row="0" Height="18" CornerRadius="8" Margin="0,0,0,8" HorizontalAlignment="Stretch">
            <Border.Background><LinearGradientBrush StartPoint="0,0" EndPoint="1,0"><GradientStop Color="#6656C8FF" Offset="0"/><GradientStop Color="#56C8FF" Offset="1"/></LinearGradientBrush></Border.Background>
          </Border>
          <Border x:Name="BusCard" Grid.Row="1" CornerRadius="14" Background="#F3132136"
                  BorderBrush="#6656C8FF" BorderThickness="1.2" Padding="14,11">
            <StackPanel>
              <TextBlock x:Name="BusTitle" Text="主机负载" FontFamily="Microsoft YaHei UI" FontSize="12.2" Foreground="#A4B7CF" TextWrapping="Wrap" />
              <TextBlock x:Name="BusValue" Text="--" FontFamily="Microsoft YaHei UI" FontWeight="SemiBold" FontSize="25" Foreground="#88D6FF" Margin="0,2,0,0" TextWrapping="Wrap" />
              <TextBlock x:Name="BusSub" Text="" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#8AA3BE" Margin="0,2,0,0" TextWrapping="Wrap" />
            </StackPanel>
          </Border>
          <Border x:Name="RibbonCharge" Grid.Row="2" Height="16" CornerRadius="8" Margin="0,10,0,0" HorizontalAlignment="Stretch">
            <Border.Background><LinearGradientBrush StartPoint="0,0" EndPoint="1,0"><GradientStop Color="#6646E8B8" Offset="0"/><GradientStop Color="#46E8B8" Offset="1"/></LinearGradientBrush></Border.Background>
          </Border>
          <Border x:Name="RibbonPackage" Grid.Row="3" Height="16" CornerRadius="8" Margin="0,6,0,0" HorizontalAlignment="Stretch">
            <Border.Background><LinearGradientBrush StartPoint="0,0" EndPoint="1,0"><GradientStop Color="#6665BEFF" Offset="0"/><GradientStop Color="#65BEFF" Offset="1"/></LinearGradientBrush></Border.Background>
          </Border>
          <Border x:Name="RibbonRest" Grid.Row="4" Height="12" CornerRadius="8" Margin="0,6,0,0" HorizontalAlignment="Stretch">
            <Border.Background><LinearGradientBrush StartPoint="0,0" EndPoint="1,0"><GradientStop Color="#6688A3C4" Offset="0"/><GradientStop Color="#88A3C4" Offset="1"/></LinearGradientBrush></Border.Background>
          </Border>
        </Grid>

        <!-- Destinations -->
        <StackPanel Grid.Column="2" Spacing="10" VerticalAlignment="Center">
          <Border x:Name="Dest1Card" CornerRadius="14" Background="#F3132136" BorderBrush="#6646E8B8"
                  BorderThickness="1.2" Padding="15,11">
            <StackPanel>
              <TextBlock x:Name="Dest1Title" Text="去向 1" FontFamily="Microsoft YaHei UI" FontSize="12.2" Foreground="#A4B7CF" TextWrapping="Wrap" />
              <TextBlock x:Name="Dest1Value" Text="--" FontFamily="Microsoft YaHei UI" FontWeight="SemiBold" FontSize="26" Foreground="#7BF2D5" Margin="0,2,0,0" TextWrapping="Wrap" />
              <TextBlock x:Name="Dest1Sub" Text="" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#8AA3BE" Margin="0,3,0,0" TextWrapping="Wrap" />
            </StackPanel>
          </Border>
          <Border x:Name="Dest2Card" CornerRadius="14" Background="#F3132136" BorderBrush="#6665BEFF"
                  BorderThickness="1.2" Padding="15,11">
            <StackPanel>
              <TextBlock x:Name="Dest2Title" Text="去向 2" FontFamily="Microsoft YaHei UI" FontSize="12.2" Foreground="#A4B7CF" TextWrapping="Wrap" />
              <TextBlock x:Name="Dest2Value" Text="--" FontFamily="Microsoft YaHei UI" FontWeight="SemiBold" FontSize="26" Foreground="#88D6FF" Margin="0,2,0,0" TextWrapping="Wrap" />
              <TextBlock x:Name="Dest2Sub" Text="" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#8AA3BE" Margin="0,3,0,0" TextWrapping="Wrap" />
            </StackPanel>
          </Border>
          <Border x:Name="Dest3Card" CornerRadius="14" Background="#F3132136" BorderBrush="#6688A3C4"
                  BorderThickness="1.2" Padding="15,11">
            <StackPanel>
              <TextBlock x:Name="Dest3Title" Text="去向 3" FontFamily="Microsoft YaHei UI" FontSize="12.2" Foreground="#A4B7CF" TextWrapping="Wrap" />
              <TextBlock x:Name="Dest3Value" Text="--" FontFamily="Microsoft YaHei UI" FontWeight="SemiBold" FontSize="26" Foreground="#E6EFFB" Margin="0,2,0,0" TextWrapping="Wrap" />
              <Grid Margin="0,5,0,0" ColumnSpacing="8">
                <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
                <TextBlock Text="显示面板" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#9FB4CD" />
                <TextBlock x:Name="RowDisplay" Text="--" FontFamily="Bahnschrift SemiBold" FontSize="11" Foreground="#D7E4F3" Grid.Column="1" />
              </Grid>
              <Grid Margin="0,3,0,0" ColumnSpacing="8">
                <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
                <TextBlock Text="内存/SSD/网络/风扇等" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#9FB4CD" />
                <TextBlock x:Name="RowPlatform" Text="--" FontFamily="Bahnschrift SemiBold" FontSize="11" Foreground="#D7E4F3" Grid.Column="1" />
              </Grid>
              <Grid Margin="0,3,0,0" ColumnSpacing="8">
                <Grid.ColumnDefinitions><ColumnDefinition Width="*"/><ColumnDefinition Width="Auto"/></Grid.ColumnDefinitions>
                <TextBlock x:Name="RowDgpuLabel" Text="NVIDIA 独显" FontFamily="Microsoft YaHei UI" FontSize="10.8" Foreground="#9FB4CD" />
                <TextBlock x:Name="RowDgpu" Text="--" FontFamily="Bahnschrift SemiBold" FontSize="11" Foreground="#D7E4F3" Grid.Column="1" />
              </Grid>
            </StackPanel>
          </Border>
        </StackPanel>
      </Grid>
      </Grid>
    </ScrollViewer>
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
    <StackPanel Grid.Row="1" Orientation="Horizontal" Spacing="18">
      <TextBlock Text="口径：充放电、处理器封装/CPU/GPU/NPU 为实测；≈ 为估算，适配器输出按实测充电与整机负载推算。"
                 FontFamily="Microsoft YaHei UI" FontSize="11" Foreground="#6B84A0" />
      <TextBlock x:Name="FooterHealthText" Text="" FontFamily="Microsoft YaHei UI" FontSize="11" Foreground="#A4B7CF" HorizontalAlignment="Right" />
    </StackPanel>
  </Grid>
</Grid>
"##;

pub struct UiHandles {
    pub drag_region: UIElement,
    pub pin_button: ToggleButton,
    pub status_pill: Border,
    pub status_dot: Border,
    pub status_text: TextBlock,
    pub badge_dot: Border,
    pub badge_text: TextBlock,
    pub source_card: Border,
    pub source_title: TextBlock,
    pub source_value: TextBlock,
    pub source_sub: TextBlock,
    pub bus_card: Border,
    pub bus_title: TextBlock,
    pub bus_value: TextBlock,
    pub bus_sub: TextBlock,
    pub dest1_title: TextBlock,
    pub dest1_value: TextBlock,
    pub dest1_sub: TextBlock,
    pub dest2_title: TextBlock,
    pub dest2_value: TextBlock,
    pub dest2_sub: TextBlock,
    pub dest3_title: TextBlock,
    pub dest3_value: TextBlock,
    pub row_display: TextBlock,
    pub row_platform: TextBlock,
    pub row_dgpu_label: TextBlock,
    pub row_dgpu: TextBlock,
    pub ribbon_input: Border,
    pub ribbon_charge: Border,
    pub ribbon_package: Border,
    pub ribbon_rest: Border,
    pub footer_dot: Border,
    pub footer_live: TextBlock,
    pub footer_battery: TextBlock,
    pub footer_updated: TextBlock,
    pub footer_health: TextBlock,
}

impl UiHandles {
    pub fn from_root(root: FrameworkElement) -> windows_core::Result<Self> {
        macro_rules! find {
            ($name:literal, $ty:ty) => {
                root.FindName(&HSTRING::from($name))?.cast::<$ty>()?
            };
        }
        Ok(Self {
            drag_region: find!("DragRegion", UIElement),
            pin_button: find!("PinButton", ToggleButton),
            status_pill: find!("StatusPill", Border),
            status_dot: find!("StatusDot", Border),
            status_text: find!("StatusText", TextBlock),
            badge_dot: find!("BadgeDot", Border),
            badge_text: find!("BadgeText", TextBlock),
            source_card: find!("SourceCard", Border),
            source_title: find!("SourceTitle", TextBlock),
            source_value: find!("SourceValue", TextBlock),
            source_sub: find!("SourceSub", TextBlock),
            bus_card: find!("BusCard", Border),
            bus_title: find!("BusTitle", TextBlock),
            bus_value: find!("BusValue", TextBlock),
            bus_sub: find!("BusSub", TextBlock),
            dest1_title: find!("Dest1Title", TextBlock),
            dest1_value: find!("Dest1Value", TextBlock),
            dest1_sub: find!("Dest1Sub", TextBlock),
            dest2_title: find!("Dest2Title", TextBlock),
            dest2_value: find!("Dest2Value", TextBlock),
            dest2_sub: find!("Dest2Sub", TextBlock),
            dest3_title: find!("Dest3Title", TextBlock),
            dest3_value: find!("Dest3Value", TextBlock),
            row_display: find!("RowDisplay", TextBlock),
            row_platform: find!("RowPlatform", TextBlock),
            row_dgpu_label: find!("RowDgpuLabel", TextBlock),
            row_dgpu: find!("RowDgpu", TextBlock),
            ribbon_input: find!("RibbonInput", Border),
            ribbon_charge: find!("RibbonCharge", Border),
            ribbon_package: find!("RibbonPackage", Border),
            ribbon_rest: find!("RibbonRest", Border),
            footer_dot: find!("FooterDot", Border),
            footer_live: find!("FooterLiveText", TextBlock),
            footer_battery: find!("FooterBatteryText", TextBlock),
            footer_updated: find!("FooterUpdatedText", TextBlock),
            footer_health: find!("FooterHealthText", TextBlock),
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

    pub fn set_card_border(border: &Border, argb: u32) {
        if let Ok(brush) = SolidColorBrush::new() {
            let _ = brush.SetColor(argb_to_color(argb));
            let _ = border.SetBorderBrush(&brush);
        }
    }

    pub fn update(&self, s: &PowerSnapshot, live: bool) {
        let est = &s.estimate;
        let color = mode_color(s.mode);
        let pkg = s.platform.label();

        Self::set_border_color(&self.status_dot, color);
        Self::set_border_color(&self.footer_dot, color);
        Self::set_border_color(&self.status_pill, (color & 0x00FF_FFFF) | 0x1A00_0000);
        Self::set_text(&self.status_text, mode_label(s.mode));
        Self::set_border_color(&self.badge_dot, color);
        Self::set_card_border(&self.source_card, color);
        Self::set_card_border(&self.bus_card, color);

        let charger = s.charger.label();
        let source_name = if s.mode == PowerMode::Discharging || s.mode == PowerMode::Hybrid {
            "电池".to_string()
        } else {
            charger.to_string()
        };
        Self::set_text(&self.source_title, &format!("电源来源 · {source_name}"));

        let badge = match s.mode {
            PowerMode::Charging => format!(
                "实测：{}充电 +{:.1} W · {} {:.1} W ｜ 估算：{}输出 ≈{:.1} W",
                if s.charger.is_pd() { "PD " } else { "" },
                s.charge_w, pkg, s.package_w, s.charger.short_label(), est.adapter_output_w
            ),
            PowerMode::PluggedIdle => format!("实测：{} {:.1} W ｜ 估算：整机负载 ≈{:.1} W", pkg, s.package_w, est.system_load_w),
            PowerMode::Discharging => format!("实测：整机放电 {:.1} W · {} {:.1} W（电量计真值）", s.discharge_w, pkg, s.package_w),
            PowerMode::Hybrid => format!("实测：电池补电 {:.1} W · {} {:.1} W", s.discharge_w, pkg, s.package_w),
            PowerMode::Unknown => "等待电量计读数".to_string(),
        };
        Self::set_text(&self.badge_text, &badge);

        let ribbons = ribbon_metrics(s);
        self.ribbon_input.SetHeight(ribbons.input).ok();
        self.ribbon_charge.SetHeight(ribbons.charge).ok();
        self.ribbon_package.SetHeight(ribbons.package).ok();
        self.ribbon_rest.SetHeight(ribbons.rest).ok();
        self.ribbon_charge.SetVisibility(if ribbons.charge > 0.0 { Visibility::Visible } else { Visibility::Collapsed }).ok();

        match s.mode {
            PowerMode::Discharging | PowerMode::Hybrid => {
                let rest = (s.discharge_w - s.package_w).max(0.0);
                Self::set_text(&self.source_value, &format!("−{:.1} W", s.discharge_w));
                Self::set_text(&self.source_sub, "整机功耗 · 电量计实测");
                Self::set_text(&self.bus_title, "主机供电母线");
                Self::set_text(&self.bus_value, &format!("{:.1} W", s.discharge_w));
                Self::set_text(&self.bus_sub, "电池实际输出总功率");
                Self::set_text(&self.dest1_title, &format!("去向 1 · {pkg}（实测）"));
                Self::set_text(&self.dest1_value, &format!("{:.1} W", s.package_w));
                Self::set_text(&self.dest1_sub, &format!("CPU {:.1} · 核显 {:.1} · NPU {:.1} W", s.cpu_w, s.gpu_w, s.npu_w));
                Self::set_text(&self.dest2_title, "去向 2 · 电池充电");
                Self::set_text(&self.dest2_value, "0.0 W");
                Self::set_text(&self.dest2_sub, "电池模式未充电");
                Self::set_text(&self.dest3_title, "去向 3 · 其余硬件（实测差值分解）");
                Self::set_text(&self.dest3_value, &format!("{:.1} W", rest));
                self.set_breakdown(s, est);
            }
            _ => {
                let is_pd = s.charger.is_pd();
                Self::set_text(&self.source_value, &format!("≈{:.1} W", est.adapter_output_w));
                Self::set_text(&self.source_sub, &format!("{}输出估算 · 充电损耗≈{:.2} W", s.charger.short_label(), est.charge_loss_w));
                Self::set_text(&self.bus_title, "主机负载（估算）");
                Self::set_text(&self.bus_value, &format!("≈{:.1} W", est.system_load_w));
                Self::set_text(&self.bus_sub, "处理器实测 + 其余硬件估算");
                Self::set_text(&self.dest1_title, "去向 1 · 电池充电（实测）");
                Self::set_text(&self.dest1_value, &format!("+{:.1} W", s.charge_w));
                Self::set_text(&self.dest1_sub, &format!("充入电池 · 估算充电效率 {:.1}%", est.charge_efficiency * 100.0));
                Self::set_text(&self.dest2_title, &format!("去向 2 · {pkg}（实测）"));
                Self::set_text(&self.dest2_value, &format!("{:.1} W", s.package_w));
                Self::set_text(&self.dest2_sub, &format!("CPU {:.1} · 核显 {:.1} · NPU {:.1} W · {}", s.cpu_w, s.gpu_w, s.npu_w, s.chip_source));
                Self::set_text(&self.dest3_title, "去向 3 · 其余硬件（估算）");
                Self::set_text(&self.dest3_value, &format!("≈{:.1} W", est.rest_w));
                self.set_breakdown(s, est);
                if is_pd {
                    Self::set_text(&self.source_sub, &format!("USB-C PD 输出估算 · 损耗≈{:.2} W", est.charge_loss_w));
                }
            }
        }

        Self::set_text(
            &self.footer_live,
            if live { "实时采样中 · 原生 EMI/IOCTL" } else if !s.error.is_empty() { &s.error } else { "正在连接传感器…" },
        );
        Self::set_text(
            &self.footer_battery,
            &format!("电量 {:.1}% · {:.2} V · {:.2} A · 余量 {:.1} Wh",
                s.battery_percent, s.voltage_v, s.battery_current_a, s.remaining_wh),
        );
        Self::set_text(&self.footer_updated, &format!("更新于 {}", crate::chrono_local_hhmmss()));
        let health = if s.health_percent > 0.0 {
            format!("电池健康 {:.1}% · 满充/设计 {:.1}/{:.1} Wh · 循环 {} 次",
                s.health_percent, s.full_wh, s.design_wh, s.cycle_count)
        } else {
            "电池容量信息不可用".to_string()
        };
        Self::set_text(&self.footer_health, &health);
    }

    fn set_breakdown(&self, s: &PowerSnapshot, est: &crate::estimator::PowerEstimate) {
        let measured_suffix = if s.mode == PowerMode::Discharging || s.mode == PowerMode::Hybrid { "" } else { "≈" };
        Self::set_text(&self.row_display, &format!("{}{:.1} W", measured_suffix, est.display_w));
        Self::set_text(&self.row_platform, &format!("{}{:.1} W", measured_suffix, est.platform_w));
        let label = if s.dgpu_active { "NVIDIA 独显（唤醒）" } else { "NVIDIA 独显（休眠）" };
        Self::set_text(&self.row_dgpu_label, label);
        let dgpu = if est.dgpu_measured {
            format!("实测 {:.1} W", est.dgpu_w)
        } else {
            format!("≈{:.1} W", est.dgpu_w)
        };
        Self::set_text(&self.row_dgpu, &dgpu);
    }
}

struct RibbonMetrics {
    input: f64,
    charge: f64,
    package: f64,
    rest: f64,
}

fn ribbon_metrics(s: &PowerSnapshot) -> RibbonMetrics {
    let charge = s.charge_w.max(0.0);
    let package = s.package_w.max(0.0);
    let rest = s.estimate.rest_w.max(0.0);
    let total = match s.mode {
        PowerMode::Charging | PowerMode::PluggedIdle => s.estimate.adapter_output_w.max(1.0),
        PowerMode::Discharging | PowerMode::Hybrid => s.discharge_w.max(1.0),
        _ => 1.0,
    };
    let scale = |w: f64| -> f64 {
        if w <= 0.05 { 0.0 } else { (w / total * 42.0).clamp(6.0, 48.0) }
    };
    let charge_h = scale(charge);
    let package_h = scale(package);
    let rest_h = scale(rest);
    RibbonMetrics {
        input: if s.mode == PowerMode::Discharging || s.mode == PowerMode::Hybrid {
            scale(s.discharge_w)
        } else {
            (charge_h + package_h + rest_h).clamp(18.0, 64.0)
        },
        charge: charge_h,
        package: package_h,
        rest: rest_h,
    }
}

pub fn argb_to_color(argb: u32) -> Color {
    Color { A: (argb >> 24) as u8, R: (argb >> 16) as u8, G: (argb >> 8) as u8, B: argb as u8 }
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
