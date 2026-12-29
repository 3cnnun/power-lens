use naui_winui3::Microsoft::UI::Xaml::Controls::Primitives::ToggleButton;
use naui_winui3::Microsoft::UI::Xaml::Controls::{Border, TextBlock};
use naui_winui3::Microsoft::UI::Xaml::Media::SolidColorBrush;
use naui_winui3::Microsoft::UI::Xaml::{FrameworkElement, UIElement, Visibility};
use windows::UI::Color;
use windows_core::{HSTRING, Interface};

use crate::sampler::{PowerMode, PowerSnapshot};

use naui_winui3::Microsoft::UI::{Dispatching::{DispatcherQueue, DispatcherQueueTimer}, Xaml::{Controls::{Button, ToggleSwitch}, RoutedEventHandler}};
use windows::Foundation::{TypedEventHandler, TimeSpan};
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

pub const SHELL_XAML: &str = include_str!("shell.xaml");

fn preference(key: &str) -> std::path::PathBuf {
    let dir = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join("PowerLens");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(key)
}

// Follow the same cubic as the battery branch in shell.xaml.
fn point(p: f32, discharge: bool) -> (f32,f32) {
    if discharge { return (p*82.,180.); }
    if p >= 0.66 { return (220.+(p-0.66)*285.,62.); }
    let t=p/0.66;
    let q=1.-t;
    (86.*q*q*q + 480.*q*q*t + 375.*q*t*t + 220.*t*t*t, 180.-118.*t*t*(3.-2.*t))
}

pub struct UiHandles {
    last_color: std::sync::atomic::AtomicU32,
    pub settings: UIElement,
    motion: ToggleSwitch,
    particles: UIElement,
    battery_input: UIElement,
    animation: DispatcherQueueTimer,
    discharge: Arc<AtomicBool>,
    meters: [Border;3],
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
    pub ribbon_input: UIElement,
    pub ribbon_charge: UIElement,
    pub ribbon_package: UIElement,
    pub ribbon_rest: UIElement,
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
        let settings = find!("Settings", UIElement);
        for (button, visibility) in [(find!("OpenSettings", Button),Visibility::Visible),(find!("CloseSettings", Button),Visibility::Collapsed)] {
            let page = settings.clone();
            button.Click(&RoutedEventHandler::new(move |_,_| page.SetVisibility(visibility)))?;
        }
        let saved=std::fs::read_to_string(preference("palette")).unwrap_or_default();
        for (name,color) in [("Ocean",0xff122239),("Pine",0xff103832),("Slate",0xff30313a)] {
            let surface=find!("Surface", Border);
            if saved == name { Self::set_border_color(&surface,color); }
            root.FindName(&HSTRING::from(name))?.cast::<Button>()?.Click(&RoutedEventHandler::new(move |_,_| {
                Self::set_border_color(&surface,color);
                let _=std::fs::write(preference("palette"),name);
                Ok(())
            }))?;
        }
        let motion=find!("Motion",ToggleSwitch);
        motion.SetIsOn(std::fs::read_to_string(preference("motion")).unwrap_or_default()!="off")?;
        let toggle=motion.clone();
        motion.Toggled(&RoutedEventHandler::new(move |_,_| {
            let _=std::fs::write(preference("motion"), if toggle.IsOn()? {"on"} else {"off"});
            Ok(())
        }))?;
        let animation=DispatcherQueue::GetForCurrentThread()?.CreateTimer()?;
        animation.SetInterval(TimeSpan {Duration: 800_000})?;
        let dots=[find!("Dot0",UIElement),find!("Dot1",UIElement),find!("Dot2",UIElement),find!("Dot3",UIElement)];
        let discharge=Arc::new(AtomicBool::new(false));
        let direction=discharge.clone();
        let start=std::time::Instant::now();
        animation.Tick(&TypedEventHandler::new(move |_,_| {
            let out=direction.load(Ordering::Relaxed);
            let phase=(start.elapsed().as_secs_f64()/if out {2.} else {3.5}).fract() as f32;
            for (i,dot) in dots.iter().enumerate() {
                let (x,y)=point((phase+i as f32*0.25).fract(),out);
                let mut v=dot.Translation()?;
                v.X=x-2.5;
                v.Y=y-2.5;
                dot.SetTranslation(v)?;
            }
            Ok(())
        }))?;
        Ok(Self {
            last_color: std::sync::atomic::AtomicU32::new(0),
            settings, motion, animation, discharge,
            meters:[find!("Meter1",Border),find!("Meter2",Border),find!("Meter3",Border)],
            particles:find!("Particles",UIElement),
            battery_input:find!("BatteryInput",UIElement),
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
            ribbon_input: find!("RibbonInput", UIElement),
            ribbon_charge: find!("RibbonCharge", UIElement),
            ribbon_package: find!("RibbonPackage", UIElement),
            ribbon_rest: find!("RibbonRest", UIElement),
            footer_dot: find!("FooterDot", Border),
            footer_live: find!("FooterLiveText", TextBlock),
            footer_battery: find!("FooterBatteryText", TextBlock),
            footer_updated: find!("FooterUpdatedText", TextBlock),
            footer_health: find!("FooterHealthText", TextBlock),
        })
    }

    pub fn set_text(block: &TextBlock, text: &str) {
        let value=HSTRING::from(text);
        if block.Text().ok().as_ref()!=Some(&value) { let _=block.SetText(&value); }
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

    pub fn stop_motion(&self) {
        if self.animation.IsRunning().unwrap_or(false) { let _=self.animation.Stop(); }
        let _=self.particles.SetVisibility(Visibility::Collapsed);
    }

    pub fn update(&self, s: &PowerSnapshot, live: bool) {
        let est = &s.estimate;
        let color = mode_color(s.mode);
        let pkg = s.platform.label();

        if self.last_color.swap(color,Ordering::Relaxed)!=color {
        Self::set_border_color(&self.status_dot, color);
        Self::set_border_color(&self.footer_dot, color);
        Self::set_border_color(&self.status_pill, (color & 0x00FF_FFFF) | 0x1A00_0000);
        Self::set_text(&self.status_text, mode_label(s.mode));
        Self::set_border_color(&self.badge_dot, color);
        Self::set_card_border(&self.source_card, color);
        Self::set_card_border(&self.bus_card, color);
        }

        let charger = s.charger.label();
        let source_name = if s.mode == PowerMode::Discharging || s.mode == PowerMode::Hybrid {
            "电池".to_string()
        } else {
            charger.to_string()
        };
        Self::set_text(&self.source_title, &format!("电源来源 · {source_name}"));

        Self::set_text(&self.badge_text, "绿色  电池充放电      蓝色  硬件用电      ·      横条表示功率占比");
        let out=matches!(s.mode,PowerMode::Discharging|PowerMode::Hybrid);
        self.discharge.store(out,Ordering::Relaxed);
        let charge=if s.mode==PowerMode::Charging {s.charge_w.max(0.)} else {0.};
        let rest=est.rest_w;
        let total=(charge+s.package_w+rest).max(0.1);
        for ((meter,line),watts) in self.meters.iter().zip([&self.ribbon_charge,&self.ribbon_package,&self.ribbon_rest]).zip([charge,s.package_w,rest]) {
            let share=(watts/total).clamp(0.,1.);
            meter.SetWidth(share*180.).ok();
            line.SetOpacity(if watts>0.05 {0.55+share*0.45} else {0.}).ok();
        }
        self.battery_input.SetOpacity(if out {1.} else {0.}).ok();
        self.ribbon_input.SetOpacity(if out {0.} else {1.}).ok();
        if live && self.motion.IsOn().unwrap_or(false) && self.settings.Visibility().ok()==Some(Visibility::Collapsed)
            && (charge>0.05 || (out && s.discharge_w>0.05)) {
            self.particles.SetVisibility(Visibility::Visible).ok();
            if !self.animation.IsRunning().unwrap_or(false) { self.animation.Start().ok(); }
        } else { self.stop_motion(); }

        match s.mode {
            PowerMode::Discharging | PowerMode::Hybrid => {
                Self::set_text(&self.source_value,&format!("−{:.1} W",s.discharge_w));
                Self::set_text(&self.source_sub,"电池输出 · 实测");
                Self::set_text(&self.bus_title,if s.mode==PowerMode::Hybrid {s.charger.label()} else {"剩余电量"});
                Self::set_text(&self.bus_value,&format!("{:.0}%",s.battery_percent));
                Self::set_text(&self.bus_sub,"电池供电");
                Self::set_text(&self.dest1_title,"电池充电");
                Self::set_text(&self.dest1_value,"未充电");
                Self::set_text(&self.dest1_sub,"");
                Self::set_text(&self.dest2_title,&format!("{pkg}（实测）"));
                Self::set_text(&self.dest2_value,&format!("{:.1} W",s.package_w));
                Self::set_text(&self.dest2_sub,&format!("CPU {:.1} · 核显 {:.1} · NPU {:.1} W",s.cpu_w,s.gpu_w,s.npu_w));
                Self::set_text(&self.dest3_title,"其余硬件（估算）");
                Self::set_text(&self.dest3_value,&format!("≈{rest:.1} W"));
                self.set_breakdown(s, est);
            }
            _ => {
                let is_pd = s.charger.is_pd();
                Self::set_text(&self.source_value, &format!("≈{:.1} W", est.adapter_output_w));
                Self::set_text(&self.source_sub, &format!("{}输出估算 · 充电损耗≈{:.2} W", s.charger.short_label(), est.charge_loss_w));
                Self::set_text(&self.bus_title, "主机负载（估算）");
                Self::set_text(&self.bus_value, &format!("≈{:.1} W", est.system_load_w));
                Self::set_text(&self.bus_sub, "处理器实测 + 其余硬件估算");
                Self::set_text(&self.dest1_title, "电池充电（实测）");
                Self::set_text(&self.dest1_value, &format!("+{:.1} W", s.charge_w));
                Self::set_text(&self.dest1_sub, &format!("估算充电效率 {:.1}%", est.charge_efficiency * 100.0));
                Self::set_text(&self.dest2_title, &format!("{pkg}（实测）"));
                Self::set_text(&self.dest2_value, &format!("{:.1} W", s.package_w));
                Self::set_text(&self.dest2_sub, &format!("CPU {:.1} · 核显 {:.1} · NPU {:.1} W · {}", s.cpu_w, s.gpu_w, s.npu_w, s.chip_source));
                Self::set_text(&self.dest3_title, "其余硬件（估算）");
                Self::set_text(&self.dest3_value, &format!("≈{:.1} W", est.rest_w));
                self.set_breakdown(s, est);
                if is_pd {
                    Self::set_text(&self.source_sub, &format!("USB-C PD 输出估算 · 损耗≈{:.2} W", est.charge_loss_w));
                }
            }
        }

        Self::set_text(
            &self.footer_live,
            if live { "实时采样 · 1 秒" } else if !s.error.is_empty() { &s.error } else { "正在连接传感器…" },
        );
        Self::set_text(
            &self.footer_battery,
            &format!("电量 {:.1}% · {:.2} V · {:.2} A · 余量 {:.1} Wh",
                s.battery_percent, s.voltage_v, s.battery_current_a, s.remaining_wh),
        );
        Self::set_text(&self.footer_updated, &format!("更新于 {}", crate::chrono_local_hhmmss()));
        let health = if s.health_percent > 0.0 {
            format!("电池健康 {:.1}% · 满充/设计 {:.1}/{:.1} Wh",
                s.health_percent, s.full_wh, s.design_wh)
        } else {
            "电池容量信息不可用".to_string()
        };
        let health=with_cycles(health,s.cycle_count);
        Self::set_text(&self.footer_health, &health);
    }

    fn set_breakdown(&self, s: &PowerSnapshot, est: &crate::estimator::PowerEstimate) {
        let measured_suffix = "≈";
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

fn with_cycles(health:String, count:u32)->String {
    if (1..u32::MAX).contains(&count) {format!("{health} · 循环 {count} 次")} else {health}
}

#[test]
fn skip_unavailable_cycles(){
    assert_eq!(with_cycles("健康".into(),0),"健康");
    assert_eq!(with_cycles("健康".into(),u32::MAX),"健康");
    assert_eq!(with_cycles("健康".into(),42),"健康 · 循环 42 次");
}

#[test]
fn flow_stays_in_canvas(){
    for out in [true,false] {
        let mut prev=-1.;
        for i in 0..100 {
            let (x,y)=point(i as f32/100.,out);
            assert!(x>prev && x<=320. && (61.9..=180.1).contains(&y));
            prev=x;
        }
    }
}
