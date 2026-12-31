//! GDI+ renderer for the standalone Win32 layered flyout (Card / Compact / Bubble).
//!
//! Everything is drawn into a 32bpp premultiplied-alpha DIB and pushed to the
//! window via `UpdateLayeredWindow`, which gives us real rounded corners and
//! per-pixel transparency without relying on WinUI's XAML island.

use std::ffi::c_void;
use std::ptr;
use std::result::Result::{Err, Ok};
use std::sync::Once;

use windows::core::{PCWSTR, w};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HDC,
    HGDIOBJ, ReleaseDC, SelectObject,
};
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::WindowsAndMessaging::{ULW_ALPHA, UpdateLayeredWindow};

use crate::flyout::{ButtonId, DockEdge, FlyForm};
use crate::sampler::{PowerMode, PowerSnapshot};
use crate::theme::{FestiveKind, ThemePalette, format_duration_hours, load_color_for, load_tier_label};

pub const CARD_W_DIP: f32 = 344.0;
pub const CARD_H_DIP: f32 = 434.0;
pub const COMPACT_W_DIP: f32 = 240.0;
pub const COMPACT_H_DIP: f32 = 60.0;
pub const BUBBLE_DIP: f32 = 56.0;

/// Virtual (Card canvas) button rectangles: x, y, w, h in DIP.
pub const CARD_BTN_RECTS: [(ButtonId, f32, f32, f32, f32); 4] = [
    (ButtonId::OpenMain, 14.0, 394.0, 87.65, 30.0),
    (ButtonId::Pin, 107.65, 394.0, 70.12, 30.0),
    (ButtonId::Settings, 183.77, 394.0, 70.12, 30.0),
    (ButtonId::Exit, 259.89, 394.0, 70.11, 30.0),
];

pub struct FlyView<'a> {
    pub form: FlyForm,
    pub width_px: i32,
    pub height_px: i32,
    pub dpi: i32,
    pub theme: ThemePalette,
    pub snap: Option<&'a PowerSnapshot>,
    pub pinned: bool,
    pub hover: Option<ButtonId>,
    pub pressed: Option<ButtonId>,
    pub dock: DockEdge,
}

/// Uniform transform that maps the 344 x 434 virtual Card canvas into the window.
pub fn card_transform(w_px: i32, h_px: i32) -> (f32, f32, f32) {
    let k = (w_px as f32 / CARD_W_DIP)
        .min(h_px as f32 / CARD_H_DIP)
        .max(0.05);
    let ox = (w_px as f32 - CARD_W_DIP * k) * 0.5;
    let oy = (h_px as f32 - CARD_H_DIP * k) * 0.5;
    (k, ox, oy)
}

/// Which Card action button (if any) is under a client-space pixel point.
pub fn card_button_at(w_px: i32, h_px: i32, x_px: i32, y_px: i32) -> Option<ButtonId> {
    let (k, ox, oy) = card_transform(w_px, h_px);
    let vx = (x_px as f32 - ox) / k;
    let vy = (y_px as f32 - oy) / k;
    for (id, x, y, w, h) in CARD_BTN_RECTS {
        if vx >= x && vx <= x + w && vy >= y && vy <= y + h {
            return Some(id);
        }
    }
    None
}

#[inline]
fn pa(color: u32, alpha: u8) -> u32 {
    (color & 0x00FF_FFFF) | ((alpha as u32) << 24)
}

static GDI_INIT: Once = Once::new();

fn ensure_gdiplus() {
    GDI_INIT.call_once(|| unsafe {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: false.into(),
            SuppressExternalCodecs: false.into(),
        };
        let mut token: usize = 0;
        // The token is intentionally never shut down: GDI+ stays alive for the process lifetime.
        let _ = GdiplusStartup(&mut token, &input, ptr::null_mut());
    });
}

// ---------------------------------------------------------------------------
// Data projection
// ---------------------------------------------------------------------------

struct UiData {
    live: bool,
    status_text: &'static str,
    mode_color: u32,
    hero_w: f64,
    load_color: u32,
    tier_label: &'static str,
    hero_label: &'static str,
    hero_watts: String,
    charger_text: String,
    gauge_frac: f32,
    time_text: String,

    batt_pct: f64,
    batt_col: u32,
    batt_charging: bool,
    batt_main: String,
    batt_sub: String,
    batt_rate: String,
    batt_rate_color: u32,

    pkg_label: String,
    pkg_val: String,
    pkg_frac: f32,
    rest_val: String,
    rest_frac: f32,
    dgpu_label: String,
    dgpu_val: String,
    dgpu_frac: f32,

    wave_stats: String,
    bars: Vec<(f32, u32)>,

    cpu_w: f64,
    gpu_w: f64,
}

const FLY_BARS: usize = 16;

fn derive(snap: Option<&PowerSnapshot>, theme: &ThemePalette) -> UiData {
    let s = match snap {
        Some(s) if s.battery_available || s.chip_available || s.samples > 0 => s,
        _ => return placeholder(theme),
    };
    let est = &s.estimate;
    let mode_color = crate::ui::mode_color(s.mode);
    let discharging = matches!(s.mode, PowerMode::Discharging | PowerMode::Hybrid);
    let system_load_w = if discharging { s.discharge_w } else { est.system_load_w };
    let hero_w = if discharging { s.discharge_w } else { est.adapter_output_w };
    let l_color = load_color_for(system_load_w, theme.is_light);

    let (hero_label, hero_watts, charger_text) = if discharging {
        (
            "整机实时输出（电池实测）",
            format!("−{:.1} W", s.discharge_w),
            "电池直供".to_string(),
        )
    } else {
        (
            "适配器输出 / 主机负载",
            format!("≈{:.1} W", est.adapter_output_w),
            format!("{} · 主机 ≈{:.1} W", s.charger.short_label(), est.system_load_w),
        )
    };

    let time_text = match s.mode {
        PowerMode::Discharging | PowerMode::Hybrid => {
            if s.discharge_w > 0.5 && s.remaining_wh > 0.1 {
                format!(
                    "预计续航约 {}",
                    format_duration_hours(s.remaining_wh / s.discharge_w)
                )
            } else {
                "正在计算剩余续航…".to_string()
            }
        }
        PowerMode::Charging => {
            let to_full = (s.full_wh - s.remaining_wh).max(0.0);
            if s.charge_w > 1.0 && to_full > 0.2 {
                format!(
                    "预计 {} 充满 · 充电 +{:.1} W",
                    format_duration_hours(to_full / s.charge_w * 1.12),
                    s.charge_w
                )
            } else {
                "即将充满 · 涓流维护中".to_string()
            }
        }
        PowerMode::PluggedIdle => {
            if system_load_w > 0.5 && s.remaining_wh > 0.1 {
                format!(
                    "已满电 · 断电约续航 {}",
                    format_duration_hours(s.remaining_wh / system_load_w)
                )
            } else {
                "外接电源供电 · 电池已充满".to_string()
            }
        }
        PowerMode::Unknown => "正在连接传感器…".to_string(),
    };

    let pct = s.battery_percent.clamp(0.0, 100.0);
    let batt_col = if s.mode == PowerMode::Charging {
        theme.accent_battery
    } else if pct < 15.0 {
        0xFFD87E88
    } else if pct < 30.0 {
        0xFFDCA15D
    } else {
        theme.accent_battery
    };
    let batt_rate = match s.mode {
        PowerMode::Charging => format!("+{:.1} W", s.charge_w),
        PowerMode::Discharging | PowerMode::Hybrid => format!("−{:.1} W", s.discharge_w),
        PowerMode::PluggedIdle => "满电".to_string(),
        PowerMode::Unknown => "--".to_string(),
    };
    let batt_rate_color = if discharging {
        if theme.is_light { 0xFFC27E3A } else { 0xFFDCA15D }
    } else {
        theme.accent_battery
    };

    let denom = system_load_w.max(s.package_w + est.rest_w).max(0.1);
    let non_dgpu_rest = (est.rest_w - est.dgpu_w).max(0.0);
    let pkg_label = format!(
        "{}（CPU {:.1} / 核显 {:.1}）",
        s.platform.label(),
        s.cpu_w,
        s.gpu_w
    );
    let pkg_val = format!("{:.1} W", s.package_w);
    let pkg_frac = (s.package_w / denom).clamp(0.0, 1.0) as f32;
    let rest_val = format!("≈{:.1} W", non_dgpu_rest);
    let rest_frac = (non_dgpu_rest / denom).clamp(0.0, 1.0) as f32;
    let (dgpu_label, dgpu_val, dgpu_frac) = if s.dgpu_active {
        (
            format!("NVIDIA 独显（负载 {}%）", s.dgpu_util),
            if est.dgpu_measured {
                format!("实测 {:.1} W", est.dgpu_w)
            } else {
                format!("≈{:.1} W", est.dgpu_w)
            },
            (est.dgpu_w / denom).clamp(0.0, 1.0) as f32,
        )
    } else {
        (
            "NVIDIA 独显（深度休眠）".to_string(),
            "0.0 W".to_string(),
            0.0,
        )
    };

    let hist = &s.history;
    let max_v = hist.iter().map(|p| p.total_w).fold(0.0f32, f32::max);
    let scale = if max_v > 65.0 {
        100.0
    } else if max_v > 38.0 {
        65.0
    } else {
        42.0
    };
    let n = hist.len();
    let start = n.saturating_sub(FLY_BARS);
    let slice = &hist[start..];
    let pad = FLY_BARS.saturating_sub(slice.len());
    let mut bars = Vec::with_capacity(FLY_BARS);
    for i in 0..FLY_BARS {
        if i < pad {
            bars.push((2.0, pa(theme.accent_primary, 0x44)));
        } else {
            let w = slice[i - pad].total_w;
            let h = ((w / scale).clamp(0.0, 1.0) * 20.0).max(2.5);
            let col = load_color_for(w as f64, theme.is_light);
            bars.push((h, col));
        }
    }

    let gpu_w = s.gpu_w + if s.dgpu_active { est.dgpu_w } else { 0.0 };

    UiData {
        live: true,
        status_text: match s.mode {
            PowerMode::Charging => "充电中",
            PowerMode::Discharging => "电池供电",
            PowerMode::Hybrid => "混合补电",
            PowerMode::PluggedIdle => "已接通",
            PowerMode::Unknown => "连接中",
        },
        mode_color,
        hero_w,
        load_color: l_color,
        tier_label: load_tier_label(system_load_w),
        hero_label,
        hero_watts,
        charger_text,
        gauge_frac: (hero_w / 100.0).clamp(0.0, 1.0) as f32,
        time_text,
        batt_pct: pct,
        batt_col,
        batt_charging: s.mode == PowerMode::Charging,
        batt_main: format!("{:.1}%  ·  {:.1} / {:.1} Wh", pct, s.remaining_wh, s.full_wh),
        batt_sub: format!(
            "{:.2} V · {:.2} A · 健康 {:.1}%",
            s.voltage_v, s.battery_current_a, s.health_percent
        ),
        batt_rate,
        batt_rate_color,
        pkg_label,
        pkg_val,
        pkg_frac,
        rest_val,
        rest_frac,
        dgpu_label,
        dgpu_val,
        dgpu_frac,
        wave_stats: format!("峰值 {:.1} W · 均值 {:.1} W", s.peak_w, s.avg_w),
        bars,
        cpu_w: s.cpu_w,
        gpu_w,
    }
}

fn placeholder(theme: &ThemePalette) -> UiData {
    let mut bars = Vec::with_capacity(FLY_BARS);
    for _ in 0..FLY_BARS {
        bars.push((2.0, pa(theme.accent_primary, 0x44)));
    }
    UiData {
        live: false,
        status_text: "连接中",
        mode_color: 0xFF64748B,
        hero_w: 0.0,
        load_color: 0xFF2DD4BF,
        tier_label: "检测中",
        hero_label: "整机实时功率",
        hero_watts: "-- W".to_string(),
        charger_text: String::new(),
        gauge_frac: 0.0,
        time_text: "正在估算续航与状态…".to_string(),
        batt_pct: 0.0,
        batt_col: 0xFF34D399,
        batt_charging: false,
        batt_main: "--% · -- / -- Wh".to_string(),
        batt_sub: "-- V · -- A · 健康 --%".to_string(),
        batt_rate: "--".to_string(),
        batt_rate_color: 0xFF34D399,
        pkg_label: "处理器封装".to_string(),
        pkg_val: "-- W".to_string(),
        pkg_frac: 0.0,
        rest_val: "-- W".to_string(),
        rest_frac: 0.0,
        dgpu_label: "NVIDIA 独显".to_string(),
        dgpu_val: "休眠".to_string(),
        dgpu_frac: 0.0,
        wave_stats: "峰值 -- W".to_string(),
        bars,
        cpu_w: 0.0,
        gpu_w: 0.0,
    }
}

// ---------------------------------------------------------------------------
// GDI+ painter helpers
// ---------------------------------------------------------------------------

struct Painter {
    g: *mut GpGraphics,
    k: f32,
    ox: f32,
    oy: f32,
    family: *mut GpFontFamily,
}

unsafe fn rrect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut GpPath {
    let mut path: *mut GpPath = ptr::null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path).0 != 0 {
        return ptr::null_mut();
    }
    if w <= 0.0 || h <= 0.0 {
        return path;
    }
    let r = radius.max(0.0).min(w * 0.5).min(h * 0.5);
    if r <= 0.01 {
        GdipAddPathLine(path, x, y, x + w, y);
        GdipAddPathLine(path, x + w, y, x + w, y + h);
        GdipAddPathLine(path, x + w, y + h, x, y + h);
        GdipAddPathLine(path, x, y + h, x, y);
        GdipClosePathFigure(path);
    } else {
        GdipAddPathArc(path, x, y, r * 2.0, r * 2.0, 180.0, 90.0);
        GdipAddPathArc(path, x + w - r * 2.0, y, r * 2.0, r * 2.0, 270.0, 90.0);
        GdipAddPathArc(
            path,
            x + w - r * 2.0,
            y + h - r * 2.0,
            r * 2.0,
            r * 2.0,
            0.0,
            90.0,
        );
        GdipAddPathArc(path, x, y + h - r * 2.0, r * 2.0, r * 2.0, 90.0, 90.0);
        GdipClosePathFigure(path);
    }
    path
}

impl Painter {
    #[inline]
    fn mx(&self, x: f32) -> f32 {
        self.ox + x * self.k
    }
    #[inline]
    fn my(&self, y: f32) -> f32 {
        self.oy + y * self.k
    }

    unsafe fn solid(&self, color: u32) -> *mut GpSolidFill {
        let mut brush: *mut GpSolidFill = ptr::null_mut();
        if GdipCreateSolidFill(color, &mut brush).0 != 0 {
            return ptr::null_mut();
        }
        brush
    }

    unsafe fn fill_path(&self, path: *mut GpPath, color: u32) {
        if path.is_null() {
            return;
        }
        let brush = self.solid(color);
        if !brush.is_null() {
            GdipFillPath(self.g, brush as *mut GpBrush, path);
            GdipDeleteBrush(brush as *mut GpBrush);
        }
        GdipDeletePath(path);
    }

    unsafe fn stroke_path(&self, path: *mut GpPath, width: f32, color: u32) {
        if path.is_null() {
            return;
        }
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(color, width.max(0.5), UnitPixel, &mut pen).0 == 0 {
            GdipSetPenLineJoin(pen, LineJoinRound);
            GdipDrawPath(self.g, pen, path);
            GdipDeletePen(pen);
        }
        GdipDeletePath(path);
    }

    unsafe fn fill_rrect_abs(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        let path = rrect_path(x, y, w, h, r);
        self.fill_path(path, color);
    }

    unsafe fn stroke_rrect_abs(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        color: u32,
    ) {
        let path = rrect_path(x, y, w, h, r);
        self.stroke_path(path, width, color);
    }

    /// Filled rounded rectangle in virtual DIP coordinates.
    unsafe fn fill_rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: u32) {
        self.fill_rrect_abs(
            self.mx(x),
            self.my(y),
            w * self.k,
            h * self.k,
            r * self.k,
            color,
        );
    }

    unsafe fn stroke_rrect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        width: f32,
        color: u32,
    ) {
        self.stroke_rrect_abs(
            self.mx(x),
            self.my(y),
            w * self.k,
            h * self.k,
            r * self.k,
            width * self.k,
            color,
        );
    }

    unsafe fn fill_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, color: u32) {
        let brush = self.solid(color);
        if brush.is_null() {
            return;
        }
        GdipFillEllipse(
            self.g,
            brush as *mut GpBrush,
            self.mx(cx - rx),
            self.my(cy - ry),
            rx * 2.0 * self.k,
            ry * 2.0 * self.k,
        );
        GdipDeleteBrush(brush as *mut GpBrush);
    }

    unsafe fn stroke_ellipse(&self, cx: f32, cy: f32, rx: f32, ry: f32, width: f32, color: u32) {
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(color, width * self.k, UnitPixel, &mut pen).0 != 0 {
            return;
        }
        GdipDrawEllipse(
            self.g,
            pen,
            self.mx(cx - rx),
            self.my(cy - ry),
            rx * 2.0 * self.k,
            ry * 2.0 * self.k,
        );
        GdipDeletePen(pen);
    }

    unsafe fn draw_arc(
        &self,
        cx: f32,
        cy: f32,
        radius: f32,
        start: f32,
        sweep: f32,
        width: f32,
        color: u32,
    ) {
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(color, width * self.k, UnitPixel, &mut pen).0 != 0 {
            return;
        }
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipDrawArc(
            self.g,
            pen,
            self.mx(cx - radius),
            self.my(cy - radius),
            radius * 2.0 * self.k,
            radius * 2.0 * self.k,
            start,
            sweep,
        );
        GdipDeletePen(pen);
    }

    unsafe fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: u32) {
        let mut pen: *mut GpPen = ptr::null_mut();
        if GdipCreatePen1(color, width * self.k, UnitPixel, &mut pen).0 != 0 {
            return;
        }
        GdipSetPenStartCap(pen, LineCapRound);
        GdipSetPenEndCap(pen, LineCapRound);
        GdipDrawLine(self.g, pen, self.mx(x1), self.my(y1), self.mx(x2), self.my(y2));
        GdipDeletePen(pen);
    }

    unsafe fn fill_polygon(&self, pts: &[(f32, f32)], color: u32) {
        let brush = self.solid(color);
        if brush.is_null() {
            return;
        }
        let mapped: Vec<PointF> = pts
            .iter()
            .map(|(x, y)| PointF {
                X: self.mx(*x),
                Y: self.my(*y),
            })
            .collect();
        GdipFillPolygon(
            self.g,
            brush as *mut GpBrush,
            mapped.as_ptr(),
            mapped.len() as i32,
            FillModeAlternate,
        );
        GdipDeleteBrush(brush as *mut GpBrush);
    }

    unsafe fn make_font(&self, size: f32, bold: bool) -> *mut GpFont {
        if self.family.is_null() {
            return ptr::null_mut();
        }
        let mut font: *mut GpFont = ptr::null_mut();
        let style = if bold {
            FontStyleBold.0
        } else {
            FontStyleRegular.0
        };
        if GdipCreateFont(self.family, (size * self.k).max(1.0), style, UnitPixel, &mut font).0 != 0
        {
            return ptr::null_mut();
        }
        font
    }

    unsafe fn make_format(&self, align: StringAlignment) -> *mut GpStringFormat {
        let mut fmt: *mut GpStringFormat = ptr::null_mut();
        if GdipCreateStringFormat(0, 0, &mut fmt).0 != 0 {
            return ptr::null_mut();
        }
        GdipSetStringFormatAlign(fmt, align);
        GdipSetStringFormatLineAlign(fmt, StringAlignmentCenter);
        GdipSetStringFormatFlags(fmt, StringFormatFlagsNoWrap.0);
        GdipSetStringFormatTrimming(fmt, StringTrimmingEllipsisCharacter);
        fmt
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn text(
        &self,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        bold: bool,
        color: u32,
        align: StringAlignment,
    ) {
        if text.is_empty() || self.family.is_null() {
            return;
        }
        let font = self.make_font(size, bold);
        if font.is_null() {
            return;
        }
        let fmt = self.make_format(align);
        let brush = self.solid(color);
        if !fmt.is_null() && !brush.is_null() {
            let wide: Vec<u16> = text.encode_utf16().collect();
            let rect = RectF {
                X: self.mx(x),
                Y: self.my(y),
                Width: (w * self.k).max(1.0),
                Height: (h * self.k).max(1.0),
            };
            GdipDrawString(
                self.g,
                PCWSTR::from_raw(wide.as_ptr()),
                wide.len() as i32,
                font,
                &rect,
                fmt,
                brush as *const GpBrush,
            );
        }
        if !brush.is_null() {
            GdipDeleteBrush(brush as *mut GpBrush);
        }
        if !fmt.is_null() {
            GdipDeleteStringFormat(fmt);
        }
        GdipDeleteFont(font);
    }

    unsafe fn measure(&self, text: &str, size: f32, bold: bool) -> f32 {
        if text.is_empty() || self.family.is_null() {
            return 0.0;
        }
        let font = self.make_font(size, bold);
        if font.is_null() {
            return 0.0;
        }
        let fmt = self.make_format(StringAlignmentNear);
        let mut width = 0.0f32;
        if !fmt.is_null() {
            let wide: Vec<u16> = text.encode_utf16().collect();
            let layout = RectF {
                X: 0.0,
                Y: 0.0,
                Width: 2000.0 * self.k,
                Height: 200.0 * self.k,
            };
            let mut bounding = RectF::default();
            let mut fitted = 0i32;
            let mut lines = 0i32;
            GdipSetStringFormatTrimming(fmt, StringTrimmingNone);
            if GdipMeasureString(
                self.g,
                PCWSTR::from_raw(wide.as_ptr()),
                wide.len() as i32,
                font,
                &layout,
                fmt,
                &mut bounding,
                &mut fitted,
                &mut lines,
            )
            .0 == 0
            {
                width = bounding.Width / self.k;
            }
        }
        if !fmt.is_null() {
            GdipDeleteStringFormat(fmt);
        }
        GdipDeleteFont(font);
        width
    }

    /// A small lightning-bolt glyph used by the app badge and battery icon.
    unsafe fn bolt(&self, cx: f32, cy: f32, height: f32, color: u32) {
        let s = height;
        let pts = [
            (cx + 0.06 * s, cy - 0.50 * s),
            (cx - 0.34 * s, cy + 0.08 * s),
            (cx - 0.02 * s, cy + 0.08 * s),
            (cx - 0.10 * s, cy + 0.50 * s),
            (cx + 0.34 * s, cy - 0.10 * s),
            (cx + 0.02 * s, cy - 0.10 * s),
        ];
        self.fill_polygon(&pts, color);
    }

    unsafe fn clock_icon(&self, cx: f32, cy: f32, r: f32, color: u32) {
        self.stroke_ellipse(cx, cy, r, r, 1.1, color);
        self.draw_line(cx, cy, cx, cy - r * 0.55, 1.1, color);
        self.draw_line(cx, cy, cx + r * 0.45, cy + r * 0.2, 1.1, color);
    }
}

// ---------------------------------------------------------------------------
// Card
// ---------------------------------------------------------------------------

unsafe fn draw_card(p: &Painter, v: &FlyView, d: &UiData) {
    let pal = &v.theme;
    let sc = v.dpi as f32 / 96.0;
    let wpx = v.width_px as f32;
    let hpx = v.height_px as f32;

    // Window background (physical pixels).
    p.fill_rrect_abs(0.0, 0.0, wpx, hpx, 12.0 * sc, pal.flyout_bg);
    p.stroke_rrect_abs(
        0.5 * sc,
        0.5 * sc,
        (wpx - sc).max(0.0),
        (hpx - sc).max(0.0),
        11.6 * sc,
        1.0 * sc,
        pal.flyout_border,
    );

    // Festive top hairline
    match pal.festive {
        FestiveKind::None => {}
        FestiveKind::Christmas => {
            p.fill_rrect(16.0, 4.0, 312.0, 2.0, 1.0, 0xAAF4C97A);
        }
        FestiveKind::SpringFestival => {
            p.fill_rrect(16.0, 4.0, 312.0, 2.0, 1.0, 0xCCF7CA72);
        }
    }

    // ---- Header (y 12..34) — minimalist white macOS squircle badge ----
    p.fill_rrect(14.0, 13.0, 20.0, 20.0, 5.5, 0xFFFAFAFC);
    p.stroke_rrect(14.0, 13.0, 20.0, 20.0, 5.5, 0.8, 0xFFD8DEE6);
    p.draw_arc(24.0, 23.0, 6.8, -135.0, 250.0, 1.8, 0xFF4F7694);
    p.bolt(24.0, 23.0, 9.2, 0xFF232B35);
    p.text("Power Lens", 38.0, 13.0, 96.0, 20.0, 14.5, true, pal.text_primary, StringAlignmentNear);

    if pal.festive != FestiveKind::None {
        let (label, col) = match pal.festive {
            FestiveKind::Christmas => ("❄ 圣诞", 0xFFE8CC94),
            _ => ("🏮 新春", 0xFFEDD08F),
        };
        let tw = p.measure(label, 9.5, true);
        let pill_w = tw + 10.0;
        let x = 38.0 + 82.0;
        p.fill_rrect(x, 15.0, pill_w, 16.0, 8.0, pa(0xFFE2C181, 0x26));
        p.text(label, x + 5.0, 15.0, pill_w - 10.0, 16.0, 9.5, true, col, StringAlignmentCenter);
    }

    // status pill
    let status_w = p.measure(d.status_text, 10.8, true);
    let pill_w = 8.0 + 6.0 + 5.0 + status_w + 8.0;
    let pill_x = 330.0 - pill_w;
    p.fill_rrect(pill_x, 13.0, pill_w, 20.0, 10.0, pal.card_bg);
    p.stroke_rrect(pill_x, 13.0, pill_w, 20.0, 10.0, 1.0, pal.card_border);
    p.fill_ellipse(pill_x + 8.0 + 3.0, 23.0, 3.0, 3.0, d.mode_color);
    p.text(
        d.status_text,
        pill_x + 8.0 + 6.0 + 5.0,
        13.0,
        status_w + 2.0,
        20.0,
        10.8,
        true,
        pal.text_primary,
        StringAlignmentNear,
    );

    // ---- Hero card (14,42,316,108) ----
    p.fill_rrect(14.0, 42.0, 316.0, 108.0, 11.0, pal.card_bg);
    p.stroke_rrect(14.0, 42.0, 316.0, 108.0, 11.0, 1.0, pal.card_border);

    p.text(d.hero_label, 26.0, 52.0, 200.0, 14.0, 11.0, false, pal.text_secondary, StringAlignmentNear);
    let tier_w = p.measure(d.tier_label, 10.0, true) + 12.0;
    p.fill_rrect(318.0 - tier_w, 51.0, tier_w, 16.0, 7.0, pa(d.load_color, 0x1E));
    p.text(d.tier_label, 318.0 - tier_w + 6.0, 51.0, tier_w - 12.0, 16.0, 10.0, true, d.load_color, StringAlignmentCenter);

    p.text(&d.hero_watts, 26.0, 68.0, 190.0, 36.0, 28.0, true, pal.text_primary, StringAlignmentNear);
    p.text(&d.charger_text, 160.0, 86.0, 158.0, 16.0, 10.8, false, pal.text_secondary, StringAlignmentFar);

    let gauge_w = 292.0;
    p.fill_rrect(26.0, 108.0, gauge_w, 6.0, 3.0, pal.track_bg);
    let fill_w = (d.gauge_frac * gauge_w).max(if d.live { 4.0 } else { 0.0 });
    if fill_w > 0.0 {
        p.fill_rrect(26.0, 108.0, fill_w, 6.0, 3.0, d.load_color);
    }

    p.clock_icon(31.0, 126.5, 4.6, pal.accent_primary);
    p.text(&d.time_text, 40.0, 118.0, 278.0, 16.0, 11.0, true, pal.text_primary, StringAlignmentNear);

    // ---- Battery card (14,158,316,50) ----
    p.fill_rrect(14.0, 158.0, 316.0, 50.0, 10.0, pal.card_bg);
    p.stroke_rrect(14.0, 158.0, 316.0, 50.0, 10.0, 1.0, pal.card_border);

    let bx = 25.0;
    let by = 174.0;
    p.fill_rrect(bx, by, 38.0, 18.0, 4.0, pal.battery_shell_bg);
    p.stroke_rrect(bx, by, 38.0, 18.0, 4.0, 1.4, pal.battery_shell_border);
    let inner_w = 31.0f32;
    let batt_fill_w = (((d.batt_pct / 100.0) * inner_w as f64) as f32)
        .clamp(if d.live { 2.0 } else { 0.0 }, inner_w);
    if batt_fill_w > 0.0 {
        p.fill_rrect(bx + 3.4, by + 3.4, batt_fill_w, 11.2, 2.0, d.batt_col);
    }
    if d.batt_charging {
        p.bolt(bx + 19.0, by + 9.0, 10.0, 0xFFFFFFFF);
    }
    p.fill_rrect(bx + 39.5, by + 5.0, 2.5, 8.0, 1.2, pal.battery_shell_border);

    p.text(&d.batt_main, 74.0, 167.0, 168.0, 15.0, 11.5, true, pal.text_primary, StringAlignmentNear);
    p.text(&d.batt_sub, 74.0, 182.0, 168.0, 13.0, 10.0, false, pal.text_secondary, StringAlignmentNear);
    p.text(&d.batt_rate, 246.0, 171.0, 73.0, 24.0, 12.0, true, d.batt_rate_color, StringAlignmentFar);

    // ---- Breakdown card (14,216,316,114) ----
    p.fill_rrect(14.0, 216.0, 316.0, 114.0, 10.0, pal.card_bg);
    p.stroke_rrect(14.0, 216.0, 316.0, 114.0, 10.0, 1.0, pal.card_border);

    let bar_x = 25.0;
    let bar_max = 294.0;
    let row_colors = [pal.accent_primary, pal.accent_rest, if pal.is_light { 0xFFA46380 } else { 0xFFCC8CA8 }];
    let rows = [
        (d.pkg_label.as_str(), d.pkg_val.as_str(), d.pkg_frac),
        ("其余硬件（屏幕/平台）", d.rest_val.as_str(), d.rest_frac),
        (d.dgpu_label.as_str(), d.dgpu_val.as_str(), d.dgpu_frac),
    ];
    for (i, (label, val, frac)) in rows.iter().enumerate() {
        let y = 230.0 + i as f32 * 31.0;
        p.text(label, bar_x, y, 220.0, 14.0, 11.0, false, pa(pal.text_primary, 0xDD), StringAlignmentNear);
        p.text(val, 220.0, y, 99.0, 14.0, 11.2, true, row_colors[i], StringAlignmentFar);
        let ty = y + 18.0;
        p.fill_rrect(bar_x, ty, bar_max, 4.0, 2.0, pal.track_bg);
        let w = ((*frac).clamp(0.0, 1.0) * bar_max).max(if *frac > 0.005 { 3.0 } else { 0.0 });
        if w > 0.0 {
            p.fill_rrect(bar_x, ty, w, 4.0, 2.0, row_colors[i]);
        }
    }

    // ---- Wave card (14,338,316,48) ----
    p.fill_rrect(14.0, 338.0, 316.0, 48.0, 9.0, pal.subcard_bg);
    p.stroke_rrect(14.0, 338.0, 316.0, 48.0, 9.0, 1.0, pal.surface_border);
    let muted = pa(pal.text_secondary, 0xCC);
    p.text("近期功率波动", 24.0, 343.0, 120.0, 12.0, 10.0, false, muted, StringAlignmentNear);
    p.text(&d.wave_stats, 150.0, 343.0, 170.0, 12.0, 10.0, false, muted, StringAlignmentFar);

    let area_x = 24.0;
    let area_w = 296.0;
    let gap = 2.5;
    let bar_w = (area_w - gap * (FLY_BARS as f32 - 1.0)) / FLY_BARS as f32;
    let baseline = 380.0;
    for (i, (bh, color)) in d.bars.iter().enumerate() {
        let x = area_x + i as f32 * (bar_w + gap);
        let h = bh.min(20.0).max(2.0);
        p.fill_rrect(x, baseline - h, bar_w, h, 1.8, *color);
    }

    // ---- Action buttons (y 394..424) ----
    for (id, x, y, w, h) in CARD_BTN_RECTS {
        let hovered = v.hover == Some(id);
        let pressed = v.pressed == Some(id);
        let active = hovered || pressed;
        let (fill, border, text_color, label) = match id {
            ButtonId::OpenMain => (
                pa(
                    pal.accent_primary,
                    if pressed {
                        0x38
                    } else if hovered {
                        0x30
                    } else {
                        0x22
                    },
                ),
                pa(pal.accent_primary, if active { 0x88 } else { 0x55 }),
                pal.text_primary,
                "主窗口",
            ),
            ButtonId::Pin => {
                if v.pinned {
                    (
                        pa(
                            pal.accent_primary,
                            if pressed {
                                0x38
                            } else if hovered {
                                0x32
                            } else {
                                0x26
                            },
                        ),
                        pa(pal.accent_primary, if active { 0x99 } else { 0x66 }),
                        pal.accent_primary,
                        "已置顶",
                    )
                } else {
                    (
                        if pressed || hovered { pal.button_hover_bg } else { pal.button_bg },
                        pal.button_border,
                        pal.text_primary,
                        "置顶",
                    )
                }
            }
            ButtonId::Settings => (
                if pressed || hovered { pal.button_hover_bg } else { pal.button_bg },
                pal.button_border,
                pal.text_primary,
                "设置",
            ),
            ButtonId::Exit => (
                pa(
                    0xFFD87E88,
                    if pressed {
                        0x38
                    } else if hovered {
                        0x2E
                    } else {
                        0x20
                    },
                ),
                pa(0xFFD87E88, if active { 0x80 } else { 0x55 }),
                if pal.is_light { 0xFFB84A58 } else { 0xFFE89CA4 },
                "退出",
            ),
        };
        p.fill_rrect(x, y, w, h, 8.0, fill);
        p.stroke_rrect(x, y, w, h, 8.0, 1.0, border);
        p.text(
            label,
            x,
            y,
            w,
            h,
            11.2,
            matches!(id, ButtonId::OpenMain | ButtonId::Pin),
            text_color,
            StringAlignmentCenter,
        );
    }
}

// ---------------------------------------------------------------------------
// Compact capsule
// ---------------------------------------------------------------------------

unsafe fn draw_compact(p: &Painter, v: &FlyView, d: &UiData) {
    let pal = &v.theme;
    let sc = v.dpi as f32 / 96.0;
    let wpx = v.width_px as f32;
    let hpx = v.height_px as f32;
    let h_dip = hpx / sc;
    let radius = (h_dip * 0.5 - 1.0).min(24.0);

    p.fill_rrect_abs(0.0, 0.0, wpx, hpx, radius * sc, pal.flyout_bg);
    p.stroke_rrect_abs(
        0.5 * sc,
        0.5 * sc,
        (wpx - sc).max(0.0),
        (hpx - sc).max(0.0),
        (radius - 0.5).max(0.0) * sc,
        1.0 * sc,
        pal.flyout_border,
    );

    let cy = 30.0;
    let w_dip = (wpx / sc).max(96.0);
    // Status glow + dot
    p.fill_ellipse(17.0, cy, 7.0, 7.0, pa(d.mode_color, 0x26));
    p.fill_ellipse(17.0, cy, 4.0, 4.0, d.mode_color);

    let total_w_text = if d.live {
        format!("{:.1}W", d.hero_w.abs())
    } else {
        "--".to_string()
    };
    let total_box_w = if w_dip < 130.0 { (w_dip - 34.0).max(48.0) } else { 72.0 };
    p.text(&total_w_text, 27.0, 14.0, total_box_w, 32.0, 16.5, true, pal.text_primary, StringAlignmentNear);

    if w_dip >= 145.0 {
        // vertical divider (theme-aware!)
        p.draw_line(102.0, 16.0, 102.0, 44.0, 1.0, pal.divider);

        let cpu_text = if d.live {
            format!("{:.1}W", d.cpu_w)
        } else {
            "--".to_string()
        };
        let gpu_text = if d.live {
            format!("{:.1}W", d.gpu_w)
        } else {
            "--".to_string()
        };

        if w_dip >= 205.0 {
            let col_w = ((w_dip - 118.0) * 0.5).max(44.0);
            p.text("CPU", 110.0, 12.0, col_w, 12.0, 9.0, false, pal.text_secondary, StringAlignmentNear);
            p.text(&cpu_text, 110.0, 26.0, col_w, 22.0, 12.5, true, pal.accent_primary, StringAlignmentNear);

            let gx = 114.0 + col_w;
            p.text("GPU", gx, 12.0, col_w, 12.0, 9.0, false, pal.text_secondary, StringAlignmentNear);
            p.text(&gpu_text, gx, 26.0, col_w, 22.0, 12.5, true, pal.accent_rest, StringAlignmentNear);
        } else {
            let col_w = (w_dip - 118.0).max(32.0);
            p.text("CPU", 110.0, 12.0, col_w, 12.0, 9.0, false, pal.text_secondary, StringAlignmentNear);
            p.text(&cpu_text, 110.0, 26.0, col_w, 22.0, 12.5, true, pal.accent_primary, StringAlignmentNear);
        }
    }
}

// ---------------------------------------------------------------------------
// Bubble
// ---------------------------------------------------------------------------

unsafe fn draw_bubble(p: &Painter, v: &FlyView, d: &UiData) {
    let pal = &v.theme;
    let sc = v.dpi as f32 / 96.0;
    let wpx = v.width_px as f32;
    let hpx = v.height_px as f32;
    let r_dip = 28.0;

    p.fill_rrect_abs(0.0, 0.0, wpx, hpx, r_dip * sc, pal.flyout_bg);
    p.stroke_rrect_abs(
        0.7 * sc,
        0.7 * sc,
        (wpx - 1.4 * sc).max(0.0),
        (hpx - 1.4 * sc).max(0.0),
        (r_dip - 0.7) * sc,
        1.4 * sc,
        pal.flyout_border,
    );

    // Ring track + load arc
    let ring_r = 22.5;
    p.draw_arc(28.0, 28.0, ring_r, 0.0, 359.99, 3.0, pa(pal.track_bg, 0xFF));
    if d.live {
        let sweep = (d.gauge_frac * 359.99).max(6.0);
        p.draw_arc(28.0, 28.0, ring_r, -90.0, sweep, 3.2, d.load_color);
    }

    if v.dock == DockEdge::None {
        let num = if d.live {
            format!("{:.1}", d.hero_w.abs())
        } else {
            "--".to_string()
        };
        p.text(&num, 4.0, 13.0, 48.0, 20.0, 14.5, true, pal.text_primary, StringAlignmentCenter);
        p.text("W", 4.0, 32.0, 48.0, 11.0, 8.5, false, pal.text_secondary, StringAlignmentCenter);
    } else {
        // Half tucked off-screen: show the real-time power number on the visible half.
        let num = if d.live {
            format!("{:.1}", d.hero_w.abs())
        } else {
            "--".to_string()
        };
        // Docked left => visible half is bubble x in [28, 56]; docked right => [0, 28].
        let text_x = if v.dock == DockEdge::Left { 28.0 } else { 0.0 };
        p.text(&num, text_x, 14.0, 28.0, 16.0, 11.0, true, pal.text_primary, StringAlignmentCenter);
        p.text("W", text_x, 30.0, 28.0, 11.0, 8.0, false, pal.text_secondary, StringAlignmentCenter);
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

unsafe fn create_family() -> *mut GpFontFamily {
    for name in [
        w!("Microsoft YaHei UI"),
        w!("Microsoft YaHei"),
        w!("Segoe UI"),
        w!("Arial"),
    ] {
        let mut fam: *mut GpFontFamily = ptr::null_mut();
        if GdipCreateFontFamilyFromName(name, ptr::null_mut(), &mut fam).0 == 0 && !fam.is_null() {
            return fam;
        }
    }
    ptr::null_mut()
}

/// Renders the flyout into a fresh layered-window surface and updates the window.
pub fn render(hwnd: HWND, view: &FlyView) -> bool {
    let w = view.width_px.max(1);
    let h = view.height_px.max(1);
    ensure_gdiplus();

    unsafe {
        let screen_dc: HDC = GetDC(None);
        if screen_dc.0.is_null() {
            return false;
        }

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [Default::default()],
        };
        let mut bits: *mut c_void = ptr::null_mut();
        let hbmp = match CreateDIBSection(Some(screen_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
        {
            Ok(b) => b,
            Err(_) => {
                ReleaseDC(None, screen_dc);
                return false;
            }
        };
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            ReleaseDC(None, screen_dc);
            return false;
        }

        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let old = SelectObject(mem_dc, HGDIOBJ(hbmp.0));

        // Wrap the DIB memory in a premultiplied 32bpp GDI+ bitmap.
        let mut bitmap: *mut GpBitmap = ptr::null_mut();
        let pix_fmt_pargb: i32 = 0x000E_200B; // PixelFormat32bppPARGB
        let status = GdipCreateBitmapFromScan0(
            w,
            h,
            w * 4,
            pix_fmt_pargb,
            Some(bits as *const u8),
            &mut bitmap,
        );
        if status.0 != 0 || bitmap.is_null() {
            SelectObject(mem_dc, old);
            let _ = DeleteDC(mem_dc);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            ReleaseDC(None, screen_dc);
            return false;
        }

        let mut g: *mut GpGraphics = ptr::null_mut();
        let g_status = GdipGetImageGraphicsContext(bitmap as *mut GpImage, &mut g);
        if g_status.0 != 0 || g.is_null() {
            GdipDisposeImage(bitmap as *mut GpImage);
            SelectObject(mem_dc, old);
            let _ = DeleteDC(mem_dc);
            let _ = DeleteObject(HGDIOBJ(hbmp.0));
            ReleaseDC(None, screen_dc);
            return false;
        }

        GdipGraphicsClear(g, 0x0000_0000);
        GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
        GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);

        let family = create_family();
        let (k, ox, oy) = match view.form {
            FlyForm::Card => card_transform(w, h),
            _ => (view.dpi.max(96) as f32 / 96.0, 0.0, 0.0),
        };
        let painter = Painter {
            g,
            k,
            ox,
            oy,
            family,
        };

        let data = derive(view.snap, &view.theme);
        match view.form {
            FlyForm::Card => draw_card(&painter, view, &data),
            FlyForm::Compact => draw_compact(&painter, view, &data),
            FlyForm::Bubble => draw_bubble(&painter, view, &data),
        }

        GdipFlush(g, FlushIntentionFlush);
        if !family.is_null() {
            GdipDeleteFontFamily(family);
        }
        GdipDeleteGraphics(g);
        GdipDisposeImage(bitmap as *mut GpImage);

        let size = SIZE { cx: w, cy: h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let updated = UpdateLayeredWindow(
            hwnd,
            Some(screen_dc),
            None,
            Some(&size),
            Some(mem_dc),
            Some(&src),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        )
        .is_ok();

        SelectObject(mem_dc, old);
        let _ = DeleteDC(mem_dc);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        ReleaseDC(None, screen_dc);
        updated
    }
}
