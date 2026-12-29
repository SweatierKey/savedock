use std::cell::RefCell;
use std::f32::consts::PI;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_BEZIER_SEGMENT, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_CAP_STYLE_ROUND, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_GAMMA_2_2, D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_PRESENT_OPTIONS_NONE, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1_SWEEP_DIRECTION_CLOCKWISE,
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory, ID2D1HwndRenderTarget, ID2D1LinearGradientBrush,
    ID2D1RadialGradientBrush, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dwm::{
    DWM_WINDOW_CORNER_PREFERENCE, DWMWA_BORDER_COLOR, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND, DwmSetWindowAttribute,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, VIRTUAL_KEY, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NEXT, VK_PRIOR, VK_R,
    VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP, VK_X, VK_Y,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetForegroundWindow, HTCAPTION, ICON_BIG, ICON_SMALL, IDC_ARROW, IDC_HAND, IMAGE_ICON,
    LR_LOADFROMFILE, LWA_ALPHA, LoadCursorW, LoadIconW, LoadImageW, MSG, PM_REMOVE, PeekMessageW,
    PostQuitMessage, RegisterClassExW, SW_SHOW, SendMessageW, SetCursor, SetForegroundWindow,
    SetLayeredWindowAttributes, ShowWindow, TranslateMessage, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCLBUTTONDOWN,
    WM_SETICON, WNDCLASSEXW, WS_EX_APPWINDOW, WS_EX_LAYERED, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, w};
use windows_numerics::Vector2 as D2D_POINT_2F;

use crate::archive::SaveStats;
use crate::config::{AppConfig, ThemeConfig, ThemePalette, parse_hex_color};
use crate::i18n::Strings;
use crate::input::{GamepadPoller, InputMode, UiAction};
use crate::profiles::{self, DEFAULT_PROFILE_COLORS, ProfileEntry, ProfileSummary};
use crate::sync::{self, SnapshotMeta, SyncOutcome, format_bytes, format_local_time};
use crate::vault::Vault;

const WIN_W: f32 = 1040.0;
const WIN_H: f32 = 620.0;
const HERO_H: f32 = 236.0;
const DOCK_Y: f32 = 536.0;

const COL_TEXT: D2D1_COLOR_F = rgba(0xFF, 0xF8, 0xF4, 1.0);
const COL_TEXT_SUB: D2D1_COLOR_F = rgba(0xBC, 0xAC, 0xD0, 1.0);
const COL_TEXT_MUTED: D2D1_COLOR_F = rgba(0x83, 0x72, 0x99, 1.0);
const COL_BORDER: D2D1_COLOR_F = rgba(0xFF, 0xFF, 0xFF, 0.10);
const COL_PEACH: D2D1_COLOR_F = rgba(0xFF, 0xB5, 0x6B, 1.0);
const COL_XBOX_A: D2D1_COLOR_F = rgba(0x4A, 0xDE, 0x80, 1.0);
const COL_XBOX_B: D2D1_COLOR_F = rgba(0xFB, 0x71, 0x85, 1.0);
const COL_XBOX_X: D2D1_COLOR_F = rgba(0x38, 0xBD, 0xF8, 1.0);
const COL_XBOX_Y: D2D1_COLOR_F = rgba(0xFB, 0xBF, 0x24, 1.0);

const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a.clamp(0.0, 1.0);
    c
}

#[derive(Debug, Clone)]
pub enum LauncherResult {
    LaunchTarget {
        active_cfg: AppConfig,
        prelaunch_blake3: String,
        history: Vec<SnapshotMeta>,
        cloud_active: bool,
    },
    Exit,
}

#[derive(Debug, Clone)]
pub enum WorkerMsg {
    Progress(f32, String),
    CloudProfiles(Vec<ProfileEntry>),
    PrelaunchDone(SyncOutcome),
    SwitchProfileDone(Result<(AppConfig, SyncOutcome, Vec<ProfileEntry>), String>),
    AuthDone(Result<(), String>),
    RestoreDone(Result<(SnapshotMeta, SaveStats, Vec<SnapshotMeta>, bool), (bool, String)>),
    ResolveLocalDone(Result<(SnapshotMeta, SaveStats, Vec<SnapshotMeta>), (bool, String)>),
    PostUploadDone(Result<SnapshotMeta, (bool, String)>),
}

#[derive(Debug, Clone)]
enum ProfilesReturn {
    Ready {
        headline: String,
        badge: String,
        latest: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        local_stats: SaveStats,
    },
}

#[derive(Debug, Clone)]
enum TimelineReturn {
    Ready {
        headline: String,
        badge: String,
        latest: SnapshotMeta,
    },
    Conflict {
        cloud_latest: SnapshotMeta,
        focus_cloud: bool,
    },
}

#[derive(Debug, Clone)]
enum Screen {
    Busy {
        title: String,
        subtitle: String,
        progress: f32,
        display_progress: f32,
        is_upload: bool,
    },
    Ready {
        headline: String,
        badge: String,
        latest: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        local_stats: SaveStats,
        countdown: f32,
        countdown_paused: bool,
    },
    Timeline {
        history: Vec<SnapshotMeta>,
        active_blake3: String,
        local_stats: SaveStats,
        selected: usize,
        scroll_y: f32,
        scroll_target: f32,
        return_to: TimelineReturn,
    },
    Profiles {
        items: Vec<ProfileSummary>,
        selected: usize,
        scroll_y: f32,
        scroll_target: f32,
        return_to: ProfilesReturn,
    },
    Conflict {
        local_stats: SaveStats,
        cloud_latest: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        focus_cloud: bool,
    },
    Setup {
        local_stats: SaveStats,
        error_note: Option<String>,
        detected_json: Option<String>,
        has_cached_app: bool,
        last_scan: f32,
    },
    Error {
        title: String,
        detail: String,
        auth_expired: bool,
        can_launch_offline: bool,
        local_stats: Option<SaveStats>,
        is_post_upload: bool,
    },
    UploadDone {
        meta: SnapshotMeta,
        remaining: f32,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnStyle {
    Primary,
    Secondary,
    Ghost,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnAction {
    LaunchNow,
    OpenTimeline,
    OpenProfiles,
    BackFromProfiles,
    SelectProfile,
    EditProfile,
    OpenCreateProfile,
    CloseApp,
    RestoreAndLaunch,
    RestoreOnly,
    BackToOrigin,
    ConfirmConflictChoice,
    UseCloud,
    UseLocal,
    RetrySync,
    LaunchOffline,
    AuthorizeGoogle,
    OpenGoogleConsole,
    RetryUpload,
}

struct DockButton {
    action: BtnAction,
    gamepad_key: &'static str,
    gamepad_col: D2D1_COLOR_F,
    kb_key: &'static str,
    label: String,
    style: BtnStyle,
    rect: D2D_RECT_F,
}

#[derive(Debug, Clone)]
enum WinEvent {
    KeyDown(u32),
    Char(char),
    MouseMove(f32, f32),
    MouseDown(f32, f32),
    MouseDblClick(f32, f32),
    MouseWheel(i16),
    Close,
}

thread_local! {
    static WIN_EVENTS: RefCell<Vec<WinEvent>> = const { RefCell::new(Vec::new()) };
    static WIN_DPI: RefCell<f32> = const { RefCell::new(96.0) };
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_KEYDOWN => {
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::KeyDown(wparam.0 as u32)));
            LRESULT(0)
        }
        WM_CHAR => {
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::Char(ch)));
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = WIN_DPI.with(|d| *d.borrow() / 96.0);
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::MouseMove(x / scale, y / scale)));
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = WIN_DPI.with(|d| *d.borrow() / 96.0);
            let dx = x / scale;
            let dy = y / scale;
            if dy < HERO_H && !(dx > WIN_W - 56.0 && dy < 56.0) {
                unsafe {
                    let _ = ReleaseCapture();
                    SendMessageW(hwnd, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                }
                return LRESULT(0);
            }
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::MouseDown(dx, dy)));
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let scale = WIN_DPI.with(|d| *d.borrow() / 96.0);
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::MouseDblClick(x / scale, y / scale)));
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::MouseWheel(delta)));
            LRESULT(0)
        }
        WM_CLOSE => {
            WIN_EVENTS.with(|q| q.borrow_mut().push(WinEvent::Close));
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

struct GfxResources {
    d2d: ID2D1Factory,
    rt: ID2D1HwndRenderTarget,
    #[allow(dead_code)]
    dwrite: IDWriteFactory,
    hero_bmp: Option<ID2D1Bitmap>,
    logo_bmp: Option<ID2D1Bitmap>,
    stroke_round: ID2D1StrokeStyle,
    fmt_hero_display: IDWriteTextFormat,
    fmt_title: IDWriteTextFormat,
    fmt_subtitle: IDWriteTextFormat,
    fmt_section: IDWriteTextFormat,
    fmt_card_val: IDWriteTextFormat,
    fmt_body: IDWriteTextFormat,
    fmt_small: IDWriteTextFormat,
    fmt_mono: IDWriteTextFormat,
    fmt_mono_wrap: IDWriteTextFormat,
    fmt_btn: IDWriteTextFormat,
    fmt_glyph: IDWriteTextFormat,
}

impl GfxResources {
    fn new(hwnd: HWND, px_w: u32, px_h: u32, dpi: f32, theme: &ThemeConfig) -> Result<Self, String> {
        let d2d: ID2D1Factory = unsafe {
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                .map_err(|e| format!("D2D1CreateFactory: {e}"))?
        };
        let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: dpi,
            dpiY: dpi,
            ..Default::default()
        };
        let hwnd_props = D2D1_HWND_RENDER_TARGET_PROPERTIES {
            hwnd,
            pixelSize: D2D_SIZE_U { width: px_w, height: px_h },
            presentOptions: D2D1_PRESENT_OPTIONS_NONE,
        };
        let rt = unsafe {
            d2d.CreateHwndRenderTarget(&rt_props, &hwnd_props)
                .map_err(|e| format!("CreateHwndRenderTarget: {e}"))?
        };
        let dwrite: IDWriteFactory = unsafe {
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)
                .map_err(|e| format!("DWriteCreateFactory: {e}"))?
        };
        let stroke_round = unsafe {
            d2d.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )
            .map_err(|e| format!("CreateStrokeStyle: {e}"))?
        };

        let make_fmt = |family: PCWSTR, weight, size: f32, align, valign, wrap: bool| -> Result<IDWriteTextFormat, String> {
            unsafe {
                let f = dwrite
                    .CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-US"))
                    .map_err(|e| format!("CreateTextFormat: {e}"))?;
                let _ = f.SetTextAlignment(align);
                let _ = f.SetParagraphAlignment(valign);
                let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
                if !wrap {
                    let trim = DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        delimiter: 0,
                        delimiterCount: 0,
                    };
                    let _ = f.SetTrimming(&trim, None);
                }
                Ok(f)
            }
        };

        let ui_font = w!("Segoe UI");
        let mono_font = w!("Consolas");

        let fmt_hero_display = make_fmt(ui_font, DWRITE_FONT_WEIGHT_BOLD, 44.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_title = make_fmt(ui_font, DWRITE_FONT_WEIGHT_BOLD, 24.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_subtitle = make_fmt(ui_font, DWRITE_FONT_WEIGHT_NORMAL, 14.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, true)?;
        let fmt_section = make_fmt(ui_font, DWRITE_FONT_WEIGHT_BOLD, 11.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_card_val = make_fmt(ui_font, DWRITE_FONT_WEIGHT_SEMI_BOLD, 17.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_body = make_fmt(ui_font, DWRITE_FONT_WEIGHT_MEDIUM, 14.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_small = make_fmt(ui_font, DWRITE_FONT_WEIGHT_NORMAL, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_mono = make_fmt(mono_font, DWRITE_FONT_WEIGHT_NORMAL, 12.5, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_mono_wrap = make_fmt(mono_font, DWRITE_FONT_WEIGHT_NORMAL, 12.0, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_PARAGRAPH_ALIGNMENT_NEAR, true)?;
        let fmt_btn = make_fmt(ui_font, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.5, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;
        let fmt_glyph = make_fmt(ui_font, DWRITE_FONT_WEIGHT_BOLD, 11.5, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, false)?;

        let hero_bmp = theme
            .hero_path
            .as_deref()
            .and_then(|p| Self::load_image_file(&rt, p).ok());
        let logo_bmp = theme
            .logo_path
            .as_deref()
            .and_then(|p| Self::load_image_file(&rt, p).ok());

        Ok(Self {
            d2d,
            rt,
            dwrite,
            hero_bmp,
            logo_bmp,
            stroke_round,
            fmt_hero_display,
            fmt_title,
            fmt_subtitle,
            fmt_section,
            fmt_card_val,
            fmt_body,
            fmt_small,
            fmt_mono,
            fmt_mono_wrap,
            fmt_btn,
            fmt_glyph,
        })
    }

    fn load_image_file(rt: &ID2D1HwndRenderTarget, path: &Path) -> Result<ID2D1Bitmap, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("read {}: {e}", path.display()))?;
        unsafe {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .map_err(|e| format!("WIC factory: {e}"))?;
            let stream = wic.CreateStream().map_err(|e| format!("WIC stream: {e}"))?;
            stream
                .InitializeFromMemory(&bytes)
                .map_err(|e| format!("WIC memory: {e}"))?;
            let decoder = wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnLoad)
                .map_err(|e| format!("WIC decoder: {e}"))?;
            let frame = decoder.GetFrame(0).map_err(|e| format!("WIC frame: {e}"))?;
            let conv = wic.CreateFormatConverter().map_err(|e| format!("WIC conv: {e}"))?;
            conv.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .map_err(|e| format!("WIC conv init: {e}"))?;
            rt.CreateBitmapFromWicBitmap(&conv, None)
                .map_err(|e| format!("CreateBitmapFromWicBitmap: {e}"))
        }
    }

    fn brush(&self, col: D2D1_COLOR_F) -> ID2D1SolidColorBrush {
        unsafe { self.rt.CreateSolidColorBrush(&col, None).expect("solid brush") }
    }

    fn linear_grad(&self, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, D2D1_COLOR_F)]) -> ID2D1LinearGradientBrush {
        let d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
            .collect();
        unsafe {
            let coll = self
                .rt
                .CreateGradientStopCollection(&d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .expect("grad stops");
            self.rt
                .CreateLinearGradientBrush(
                    &D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F { X: x0, Y: y0 },
                        endPoint: D2D_POINT_2F { X: x1, Y: y1 },
                    },
                    None,
                    &coll,
                )
                .expect("linear grad")
        }
    }

    fn radial_grad(&self, cx: f32, cy: f32, rx: f32, ry: f32, stops: &[(f32, D2D1_COLOR_F)]) -> ID2D1RadialGradientBrush {
        let d_stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
            .collect();
        unsafe {
            let coll = self
                .rt
                .CreateGradientStopCollection(&d_stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .expect("radial stops");
            self.rt
                .CreateRadialGradientBrush(
                    &D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: D2D_POINT_2F { X: cx, Y: cy },
                        gradientOriginOffset: D2D_POINT_2F { X: 0.0, Y: 0.0 },
                        radiusX: rx,
                        radiusY: ry,
                    },
                    None,
                    &coll,
                )
                .expect("radial grad")
        }
    }

    fn draw_text(&self, text: &str, fmt: &IDWriteTextFormat, rect: D2D_RECT_F, col: D2D1_COLOR_F) {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let brush = self.brush(col);
        unsafe {
            self.rt.DrawText(
                &wide,
                fmt,
                &rect,
                &brush,
                windows::Win32::Graphics::Direct2D::D2D1_DRAW_TEXT_OPTIONS_CLIP,
                windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
            );
        }
    }

    fn draw_text_right(&self, text: &str, fmt: &IDWriteTextFormat, rect: D2D_RECT_F, col: D2D1_COLOR_F) {
        unsafe {
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_TRAILING);
            self.draw_text(text, fmt, rect, col);
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    fn draw_text_center(&self, text: &str, fmt: &IDWriteTextFormat, rect: D2D_RECT_F, col: D2D1_COLOR_F) {
        unsafe {
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
            self.draw_text(text, fmt, rect, col);
            let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_LEADING);
        }
    }

    fn fill_rr(&self, r: D2D_RECT_F, rad: f32, col: D2D1_COLOR_F) {
        let b = self.brush(col);
        unsafe {
            self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b);
        }
    }

    fn stroke_rr(&self, r: D2D_RECT_F, rad: f32, col: D2D1_COLOR_F, w: f32) {
        let b = self.brush(col);
        unsafe {
            self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: rad, radiusY: rad }, &b, w, None);
        }
    }

    fn draw_arc(&self, cx: f32, cy: f32, radius: f32, start_rad: f32, sweep_rad: f32, col: D2D1_COLOR_F, width: f32) {
        let p0 = D2D_POINT_2F { X: cx + radius * start_rad.cos(), Y: cy + radius * start_rad.sin() };
        let end_rad = start_rad + sweep_rad;
        let p1 = D2D_POINT_2F { X: cx + radius * end_rad.cos(), Y: cy + radius * end_rad.sin() };
        unsafe {
            let Ok(geo) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(p0, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: p1,
                size: windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: radius, height: radius },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if sweep_rad.abs() > PI { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let b = self.brush(col);
            self.rt.DrawGeometry(&geo, &b, width, &self.stroke_round);
        }
    }

    fn draw_checkmark(&self, cx: f32, cy: f32, scale: f32, col: D2D1_COLOR_F) {
        let b = self.brush(col);
        let p0 = D2D_POINT_2F { X: cx - 7.5 * scale, Y: cy + 0.5 * scale };
        let p1 = D2D_POINT_2F { X: cx - 2.0 * scale, Y: cy + 6.0 * scale };
        let p2 = D2D_POINT_2F { X: cx + 8.5 * scale, Y: cy - 5.5 * scale };
        unsafe {
            self.rt.DrawLine(p0, p1, &b, 2.8 * scale, &self.stroke_round);
            self.rt.DrawLine(p1, p2, &b, 2.8 * scale, &self.stroke_round);
        }
    }

    fn draw_shield(&self, cx: f32, cy: f32, s: f32, col: D2D1_COLOR_F) {
        unsafe {
            let Ok(geo) = self.d2d.CreatePathGeometry() else { return };
            let Ok(sink) = geo.Open() else { return };
            sink.BeginFigure(D2D_POINT_2F { X: cx, Y: cy - 10.0 * s }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLine(D2D_POINT_2F { X: cx + 8.5 * s, Y: cy - 6.5 * s });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { X: cx + 8.5 * s, Y: cy + 3.0 * s },
                point2: D2D_POINT_2F { X: cx + 4.5 * s, Y: cy + 8.0 * s },
                point3: D2D_POINT_2F { X: cx, Y: cy + 10.5 * s },
            });
            sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                point1: D2D_POINT_2F { X: cx - 4.5 * s, Y: cy + 8.0 * s },
                point2: D2D_POINT_2F { X: cx - 8.5 * s, Y: cy + 3.0 * s },
                point3: D2D_POINT_2F { X: cx - 8.5 * s, Y: cy - 6.5 * s },
            });
            sink.AddLine(D2D_POINT_2F { X: cx, Y: cy - 10.0 * s });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            let _ = sink.Close();
            let b = self.brush(col);
            self.rt.DrawGeometry(&geo, &b, 1.9 * s, &self.stroke_round);
        }
    }

    fn draw_warning_icon(&self, cx: f32, cy: f32, s: f32, col: D2D1_COLOR_F) {
        let b = self.brush(col);
        unsafe {
            let p_top = D2D_POINT_2F { X: cx, Y: cy - 11.0 * s };
            let p_r = D2D_POINT_2F { X: cx + 11.5 * s, Y: cy + 9.0 * s };
            let p_l = D2D_POINT_2F { X: cx - 11.5 * s, Y: cy + 9.0 * s };
            self.rt.DrawLine(p_top, p_r, &b, 2.3 * s, &self.stroke_round);
            self.rt.DrawLine(p_r, p_l, &b, 2.3 * s, &self.stroke_round);
            self.rt.DrawLine(p_l, p_top, &b, 2.3 * s, &self.stroke_round);
            self.rt.DrawLine(
                D2D_POINT_2F { X: cx, Y: cy - 3.5 * s },
                D2D_POINT_2F { X: cx, Y: cy + 2.5 * s },
                &b,
                2.3 * s,
                &self.stroke_round,
            );
            self.rt.FillEllipse(
                &D2D1_ELLIPSE {
                    point: D2D_POINT_2F { X: cx, Y: cy + 6.0 * s },
                    radiusX: 1.5 * s,
                    radiusY: 1.5 * s,
                },
                &b,
            );
        }
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}

fn hit(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

fn create_window(cfg: &AppConfig) -> Result<(HWND, u32, u32, f32), String> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let hinst = GetModuleHandleW(None).map_err(|e| format!("GetModuleHandleW: {e}"))?;
        let cls_name = w!("SaveDockLauncherWnd");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: windows::Win32::UI::WindowsAndMessaging::CS_DBLCLKS,
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            hIcon: LoadIconW(Some(hinst.into()), PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: cls_name,
            ..Default::default()
        };
        RegisterClassExW(&wc);

        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let work = mi.rcWork;

        let win_title = HSTRING::from(format!("{} — SaveDock", cfg.title));
        let hwnd = CreateWindowExW(
            WS_EX_APPWINDOW | WS_EX_LAYERED,
            cls_name,
            PCWSTR(win_title.as_ptr()),
            WS_POPUP,
            work.left + 100,
            work.top + 100,
            WIN_W as i32,
            WIN_H as i32,
            None,
            None,
            Some(hinst.into()),
            None,
        )
        .map_err(|e| format!("CreateWindowExW: {e}"))?;

        // Optional runtime theme icon override for window & Windows taskbar
        if let Some(ref ico_path) = cfg.theme.icon_path {
            let wide = HSTRING::from(ico_path.as_os_str());
            if let Ok(big) = LoadImageW(None, PCWSTR(wide.as_ptr()), IMAGE_ICON, 48, 48, LR_LOADFROMFILE) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(big.0 as isize)));
            }
            if let Ok(sm) = LoadImageW(None, PCWSTR(wide.as_ptr()), IMAGE_ICON, 16, 16, LR_LOADFROMFILE) {
                SendMessageW(hwnd, WM_SETICON, Some(WPARAM(ICON_SMALL as usize)), Some(LPARAM(sm.0 as isize)));
            }
        }

        let dpi = (GetDpiForWindow(hwnd) as f32).max(96.0);
        WIN_DPI.with(|d| *d.borrow_mut() = dpi);
        let scale = dpi / 96.0;
        let px_w = (WIN_W * scale).round() as i32;
        let px_h = (WIN_H * scale).round() as i32;
        let x = work.left + ((work.right - work.left) - px_w) / 2;
        let y = work.top + ((work.bottom - work.top) - px_h) / 2;
        let _ = windows::Win32::UI::WindowsAndMessaging::SetWindowPos(
            hwnd,
            None,
            x,
            y,
            px_w,
            px_h,
            windows::Win32::UI::WindowsAndMessaging::SWP_NOZORDER,
        );

        let pref: DWM_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            (&pref as *const DWM_WINDOW_CORNER_PREFERENCE).cast(),
            size_of::<DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let border_bgr = COLORREF(0x0058_2448);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            (&border_bgr as *const COLORREF).cast(),
            size_of::<COLORREF>() as u32,
        );

        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);

        Ok((hwnd, px_w as u32, px_h as u32, dpi))
    }
}

#[derive(Clone)]
enum ConfirmModal {
    Exit,
    Restore {
        target: SnapshotMeta,
        history: Vec<SnapshotMeta>,
        launch_after: bool,
    },
    SwitchProfile {
        target: ProfileEntry,
    },
    CreateProfileMenu {
        focus: usize,
    },
    NameNewProfile {
        source: Option<PathBuf>,
        name: String,
        color_idx: usize,
    },
    EditProfile {
        target: ProfileEntry,
        name: String,
        color_idx: usize,
        can_delete: bool,
    },
    DeleteProfile {
        target: ProfileEntry,
    },
}

struct UiApp {
    cfg: AppConfig,
    pal: ThemePalette,
    i18n: Strings,
    vault: Vault,
    screen: Screen,
    input_mode: InputMode,
    mouse_x: f32,
    mouse_y: f32,
    time: f32,
    window_alpha: f32,
    screen_anim: f32,
    closing_result: Option<LauncherResult>,
    tx: Sender<WorkerMsg>,
    rx: Receiver<WorkerMsg>,
    preview_mode: bool,
    just_authorized: bool,
    request_foreground: bool,
    hwnd: Option<HWND>,
    cloud_profiles: Vec<ProfileEntry>,
    active_modal: Option<ConfirmModal>,
    render_modal_cache: Option<ConfirmModal>,
    modal_anim: f32,
    modal_rect: D2D_RECT_F,
    modal_option_rects: [D2D_RECT_F; 3],
    modal_color_rects: [D2D_RECT_F; 5],
    modal_delete_rect: D2D_RECT_F,
    confirm_cancel_rect: D2D_RECT_F,
    confirm_yes_rect: D2D_RECT_F,
    buttons: Vec<DockButton>,
}

impl UiApp {
    fn new(cfg: AppConfig, i18n: Strings, vault: Vault, initial: Screen, preview_mode: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let pal = cfg.theme.palette;
        let zero = rect(0.0, 0.0, 0.0, 0.0);
        Self {
            cfg,
            pal,
            i18n,
            vault,
            screen: initial,
            input_mode: InputMode::KeyboardMouse,
            mouse_x: -100.0,
            mouse_y: -100.0,
            time: 0.0,
            window_alpha: 0.0,
            screen_anim: 0.0,
            closing_result: None,
            tx,
            rx,
            preview_mode,
            just_authorized: false,
            request_foreground: false,
            hwnd: None,
            cloud_profiles: Vec::new(),
            active_modal: None,
            render_modal_cache: None,
            modal_anim: 0.0,
            modal_rect: zero,
            modal_option_rects: [zero; 3],
            modal_color_rects: [zero; 5],
            modal_delete_rect: zero,
            confirm_cancel_rect: zero,
            confirm_yes_rect: zero,
            buttons: Vec::new(),
        }
    }

    fn set_screen(&mut self, s: Screen) {
        self.screen = s;
        self.screen_anim = 0.0;
    }

    fn open_modal(&mut self, modal: ConfirmModal) {
        self.render_modal_cache = Some(modal.clone());
        self.active_modal = Some(modal);
    }

    fn trigger_create_choice(&mut self, focus: usize) {
        self.active_modal = None;
        let owner = self.hwnd.unwrap_or_default();
        match focus {
            0 => {
                if let Some(src) = profiles::pick_import_source(owner, false, &self.i18n.dialog_pick_archive) {
                    let suggested = profiles::suggest_name_from_path(&src);
                    let color_idx = profiles::merged_profiles(&self.cfg, &self.cloud_profiles).len() % DEFAULT_PROFILE_COLORS.len();
                    self.open_modal(ConfirmModal::NameNewProfile {
                        source: Some(src),
                        name: suggested,
                        color_idx,
                    });
                }
            }
            1 => {
                if let Some(src) = profiles::pick_import_source(owner, true, &self.i18n.dialog_pick_folder) {
                    let suggested = profiles::suggest_name_from_path(&src);
                    let color_idx = profiles::merged_profiles(&self.cfg, &self.cloud_profiles).len() % DEFAULT_PROFILE_COLORS.len();
                    self.open_modal(ConfirmModal::NameNewProfile {
                        source: Some(src),
                        name: suggested,
                        color_idx,
                    });
                }
            }
            _ => {
                let count = profiles::merged_profiles(&self.cfg, &self.cloud_profiles).len();
                let suggested = format!("Playthrough {}", count + 1);
                let color_idx = count % DEFAULT_PROFILE_COLORS.len();
                self.open_modal(ConfirmModal::NameNewProfile {
                    source: None,
                    name: suggested,
                    color_idx,
                });
            }
        }
    }

    fn refresh_profiles_list_and_publish(&mut self, merged: Vec<ProfileEntry>) {
        self.cloud_profiles = merged.clone();
        if let Screen::Profiles { items, selected, .. } = &mut self.screen {
            *items = profiles::summarize_profiles(&self.cfg, &self.cloud_profiles);
            if *selected >= items.len() && !items.is_empty() {
                *selected = items.len() - 1;
            }
        }
        if !self.preview_mode {
            let cfg = self.cfg.clone();
            let vault = self.vault.clone();
            std::thread::spawn(move || {
                let _ = sync::publish_cloud_profiles(&vault, &cfg, &merged);
            });
        }
    }

    fn execute_active_modal(&mut self) {
        let Some(modal) = self.active_modal.take() else { return };
        match modal {
            ConfirmModal::Exit => {
                self.closing_result = Some(LauncherResult::Exit);
            }
            ConfirmModal::Restore { target, history, launch_after } => {
                if self.preview_mode {
                    let t_str = format_local_time(target.created_utc, &self.i18n);
                    let local_stats = match &self.screen {
                        Screen::Timeline { local_stats, .. } => local_stats.clone(),
                        _ => SaveStats {
                            file_count: target.file_count,
                            total_bytes: target.uncompressed_bytes,
                            newest_mtime_utc: target.created_utc,
                            blake3: target.blake3.clone(),
                        },
                    };
                    self.set_screen(Screen::Ready {
                        headline: Strings::fmt(&self.i18n.ready_restored, &[("time", &t_str)]),
                        badge: self.i18n.badge_rollback.clone(),
                        latest: target,
                        history,
                        local_stats,
                        countdown: self.cfg.auto_launch_secs,
                        countdown_paused: true,
                    });
                } else {
                    self.start_restore_worker(target, history, true, launch_after);
                }
            }
            ConfirmModal::SwitchProfile { target } => {
                self.start_switch_profile_worker(target);
            }
            ConfirmModal::CreateProfileMenu { focus } => {
                self.trigger_create_choice(focus);
            }
            ConfirmModal::NameNewProfile { source, name, color_idx } => {
                let clean_name = if name.trim().is_empty() {
                    "Profile".to_string()
                } else {
                    name.trim().to_string()
                };
                let color = DEFAULT_PROFILE_COLORS[color_idx % DEFAULT_PROFILE_COLORS.len()].to_string();
                self.start_create_or_import_worker(source, clean_name, color);
            }
            ConfirmModal::EditProfile { target, name, color_idx, .. } => {
                let clean_name = if name.trim().is_empty() {
                    target.name.clone()
                } else {
                    name.trim().to_string()
                };
                let color = DEFAULT_PROFILE_COLORS[color_idx % DEFAULT_PROFILE_COLORS.len()].to_string();
                if let Ok(merged) = profiles::update_profile_metadata(
                    &mut self.cfg,
                    &self.cloud_profiles,
                    &target.id,
                    &clean_name,
                    &color,
                ) {
                    self.refresh_profiles_list_and_publish(merged);
                }
            }
            ConfirmModal::DeleteProfile { target } => {
                if let Ok(merged) = profiles::delete_profile(&self.cfg, &self.cloud_profiles, &target.id) {
                    self.refresh_profiles_list_and_publish(merged);
                }
            }
        }
    }

    fn request_exit(&mut self) {
        if matches!(self.screen, Screen::UploadDone { .. }) {
            self.closing_result = Some(LauncherResult::Exit);
            return;
        }
        if let Screen::Ready { countdown_paused, .. } = &mut self.screen {
            *countdown_paused = true;
        }
        self.open_modal(ConfirmModal::Exit);
    }

    fn start_prelaunch_worker(&mut self) {
        self.set_screen(Screen::Busy {
            title: self.i18n.busy_sync_title.clone(),
            subtitle: self.i18n.busy_sync_sub.clone(),
            progress: 0.05,
            display_progress: 0.05,
            is_upload: false,
        });
        let tx = self.tx.clone();
        let cfg = self.cfg.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let outcome = sync::run_prelaunch_sync(&vault, &cfg, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(p, msg.to_string()));
            });
            if cfg.profiles_enabled {
                let cp = sync::fetch_cloud_profiles(&vault, &cfg);
                if !cp.is_empty() {
                    let _ = tx.send(WorkerMsg::CloudProfiles(cp));
                }
            }
            let _ = tx.send(WorkerMsg::PrelaunchDone(outcome));
        });
    }

    fn start_switch_profile_worker(&mut self, target: ProfileEntry) {
        self.set_screen(Screen::Busy {
            title: Strings::fmt(&self.i18n.busy_switch_title, &[("name", &target.name)]),
            subtitle: self.i18n.busy_switch_sub.clone(),
            progress: 0.08,
            display_progress: 0.06,
            is_upload: false,
        });
        let tx = self.tx.clone();
        let mut cfg = self.cfg.clone();
        let vault = self.vault.clone();
        let cloud_profiles = self.cloud_profiles.clone();
        std::thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Progress(0.15, "Backing up & swapping local saves…".to_string()));
            if let Err(e) = profiles::switch_profile(&mut cfg, &target) {
                let _ = tx.send(WorkerMsg::SwitchProfileDone(Err(e)));
                return;
            }
            let outcome = sync::run_prelaunch_sync(&vault, &cfg, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(0.25 + p * 0.75, msg.to_string()));
            });
            let mut cp = sync::fetch_cloud_profiles(&vault, &cfg);
            if cp.is_empty() {
                cp = cloud_profiles;
            }
            let _ = tx.send(WorkerMsg::SwitchProfileDone(Ok((cfg, outcome, cp))));
        });
    }

    fn start_create_or_import_worker(&mut self, source: Option<PathBuf>, name: String, color: String) {
        self.set_screen(Screen::Busy {
            title: Strings::fmt(&self.i18n.busy_import_title, &[("name", &name)]),
            subtitle: self.i18n.busy_import_sub.clone(),
            progress: 0.08,
            display_progress: 0.06,
            is_upload: true,
        });
        let tx = self.tx.clone();
        let mut cfg = self.cfg.clone();
        let vault = self.vault.clone();
        let cloud_profiles = self.cloud_profiles.clone();
        std::thread::spawn(move || {
            let _ = tx.send(WorkerMsg::Progress(0.12, "Preparing new profile slot…".to_string()));
            let created = match source {
                Some(ref src) => profiles::create_profile_from_import(&cfg, &cloud_profiles, src, &name, "", &color),
                None => profiles::create_empty_profile(&cfg, &cloud_profiles, &name, "", &color),
            };
            let entry = match created {
                Ok(e) => e,
                Err(e) => {
                    let _ = tx.send(WorkerMsg::SwitchProfileDone(Err(e)));
                    return;
                }
            };
            let _ = tx.send(WorkerMsg::Progress(0.32, "Parking active saves & switching profile…".to_string()));
            if let Err(e) = profiles::switch_profile(&mut cfg, &entry) {
                let _ = tx.send(WorkerMsg::SwitchProfileDone(Err(e)));
                return;
            }
            let merged = profiles::merged_profiles(&cfg, &cloud_profiles);
            let _ = tx.send(WorkerMsg::Progress(0.45, "Updating cloud profile directory…".to_string()));
            let _ = sync::publish_cloud_profiles(&vault, &cfg, &merged);
            let outcome = sync::run_prelaunch_sync(&vault, &cfg, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(0.48 + p * 0.52, msg.to_string()));
            });
            let _ = tx.send(WorkerMsg::SwitchProfileDone(Ok((cfg, outcome, merged))));
        });
    }

    fn start_auth_worker(&mut self) {
        self.set_screen(Screen::Busy {
            title: self.i18n.busy_auth_title.clone(),
            subtitle: self.i18n.busy_auth_sub.clone(),
            progress: 0.35,
            display_progress: 0.15,
            is_upload: false,
        });
        let tx = self.tx.clone();
        let cfg = self.cfg.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let res = vault.authorize_google_drive(&cfg.rclone_exe, &cfg.root);
            let _ = tx.send(WorkerMsg::AuthDone(res));
        });
    }

    fn start_restore_worker(&mut self, target: SnapshotMeta, history: Vec<SnapshotMeta>, promote: bool, launch_after: bool) {
        let t_str = format_local_time(target.created_utc, &self.i18n);
        self.set_screen(Screen::Busy {
            title: Strings::fmt(&self.i18n.busy_restore_title, &[("device", &target.pc_name)]),
            subtitle: Strings::fmt(&self.i18n.busy_restore_sub, &[("time", &t_str)]),
            progress: 0.08,
            display_progress: 0.06,
            is_upload: false,
        });
        let tx = self.tx.clone();
        let cfg = self.cfg.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let res = sync::restore_cloud_snapshot(&vault, &cfg, &target, promote, &history, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(p, msg.to_string()));
            })
            .map(|(stats, hist)| (target, stats, hist, launch_after));
            let _ = tx.send(WorkerMsg::RestoreDone(res));
        });
    }

    fn start_resolve_local_worker(&mut self, history: Vec<SnapshotMeta>) {
        self.set_screen(Screen::Busy {
            title: Strings::fmt(&self.i18n.busy_resolve_local_title, &[("device", &self.cfg.device_name)]),
            subtitle: self.i18n.busy_resolve_local_sub.clone(),
            progress: 0.08,
            display_progress: 0.06,
            is_upload: true,
        });
        let tx = self.tx.clone();
        let cfg = self.cfg.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let res = sync::upload_new_snapshot(&vault, &cfg, &history, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(p, msg.to_string()));
            })
            .map(|(meta, new_hist, stats)| (meta, stats, new_hist));
            let _ = tx.send(WorkerMsg::ResolveLocalDone(res));
        });
    }

    fn start_post_upload_worker(&mut self, history: Vec<SnapshotMeta>) {
        self.set_screen(Screen::Busy {
            title: self.i18n.busy_upload_title.clone(),
            subtitle: self.i18n.busy_upload_sub.clone(),
            progress: 0.08,
            display_progress: 0.06,
            is_upload: true,
        });
        let tx = self.tx.clone();
        let cfg = self.cfg.clone();
        let vault = self.vault.clone();
        std::thread::spawn(move || {
            let res = sync::upload_new_snapshot(&vault, &cfg, &history, |p, msg| {
                let _ = tx.send(WorkerMsg::Progress(p, msg.to_string()));
            })
            .map(|(meta, _, _)| meta);
            let _ = tx.send(WorkerMsg::PostUploadDone(res));
        });
    }

    fn poll_worker(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkerMsg::Progress(p, sub) => {
                    if let Screen::Busy { progress, subtitle, .. } = &mut self.screen {
                        *progress = p.clamp(0.0, 1.0);
                        *subtitle = sub;
                    }
                }
                WorkerMsg::CloudProfiles(list) => {
                    self.cloud_profiles = list;
                }
                WorkerMsg::SwitchProfileDone(res) => match res {
                    Ok((new_cfg, outcome, cp)) => {
                        self.cfg = new_cfg;
                        if !cp.is_empty() {
                            self.cloud_profiles = cp;
                        }
                        let _ = self.tx.send(WorkerMsg::PrelaunchDone(outcome));
                    }
                    Err(detail) => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).ok();
                        self.set_screen(Screen::Error {
                            title: "Profile operation failed".to_string(),
                            detail,
                            auth_expired: false,
                            can_launch_offline: true,
                            local_stats: stats,
                            is_post_upload: false,
                        });
                    }
                },
                WorkerMsg::PrelaunchDone(outcome) => match outcome {
                    SyncOutcome::NotConfigured { local_stats } => {
                        let det = Vault::detect_oauth_json(&self.cfg.root).map(|d| d.filename);
                        let cached = self.vault.has_cached_oauth_app();
                        self.set_screen(Screen::Setup {
                            local_stats,
                            error_note: None,
                            detected_json: det,
                            has_cached_app: cached,
                            last_scan: self.time,
                        });
                    }
                    SyncOutcome::AlreadyUpToDate { latest, history, local_stats } => {
                        let pause = self.preview_mode || self.just_authorized;
                        if self.just_authorized {
                            self.request_foreground = true;
                        }
                        self.set_screen(Screen::Ready {
                            headline: if self.just_authorized {
                                self.i18n.ready_linked.clone()
                            } else {
                                self.i18n.ready_synced.clone()
                            },
                            badge: if self.just_authorized {
                                self.i18n.badge_linked.clone()
                            } else {
                                self.i18n.badge_synced.clone()
                            },
                            latest,
                            history,
                            local_stats,
                            countdown: self.cfg.auto_launch_secs,
                            countdown_paused: pause,
                        });
                    }
                    SyncOutcome::DownloadedNewer { restored, history, local_stats } => {
                        let pause = self.preview_mode || self.just_authorized;
                        if self.just_authorized {
                            self.request_foreground = true;
                        }
                        self.set_screen(Screen::Ready {
                            headline: Strings::fmt(&self.i18n.ready_downloaded, &[("device", &restored.pc_name)]),
                            badge: self.i18n.badge_downloaded.clone(),
                            latest: restored,
                            history,
                            local_stats,
                            countdown: self.cfg.auto_launch_secs,
                            countdown_paused: pause,
                        });
                    }
                    SyncOutcome::UploadedLocal { uploaded, history, local_stats, was_initial } => {
                        let pause = self.preview_mode || self.just_authorized || was_initial;
                        if self.just_authorized || was_initial {
                            self.request_foreground = true;
                        }
                        self.set_screen(Screen::Ready {
                            headline: if was_initial {
                                self.i18n.ready_initial_upload.clone()
                            } else {
                                self.i18n.ready_offline_uploaded.clone()
                            },
                            badge: if was_initial {
                                self.i18n.badge_initial.clone()
                            } else {
                                self.i18n.badge_uploaded.clone()
                            },
                            latest: uploaded,
                            history,
                            local_stats,
                            countdown: self.cfg.auto_launch_secs,
                            countdown_paused: pause,
                        });
                    }
                    SyncOutcome::Conflict { local_stats, cloud_latest, history } => {
                        self.set_screen(Screen::Conflict {
                            local_stats,
                            cloud_latest,
                            history,
                            focus_cloud: true,
                        });
                    }
                    SyncOutcome::AuthExpired { message, detail } => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).ok();
                        self.set_screen(Screen::Error {
                            title: message,
                            detail,
                            auth_expired: true,
                            can_launch_offline: true,
                            local_stats: stats,
                            is_post_upload: false,
                        });
                    }
                    SyncOutcome::OfflineOrError { message, detail } => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).ok();
                        self.set_screen(Screen::Error {
                            title: message,
                            detail,
                            auth_expired: false,
                            can_launch_offline: true,
                            local_stats: stats,
                            is_post_upload: false,
                        });
                    }
                },
                WorkerMsg::AuthDone(res) => match res {
                    Ok(()) => {
                        self.just_authorized = true;
                        self.request_foreground = true;
                        self.start_prelaunch_worker();
                    }
                    Err(e) => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).unwrap_or(SaveStats {
                            blake3: String::new(),
                            file_count: 0,
                            total_bytes: 0,
                            newest_mtime_utc: 0,
                        });
                        let det = Vault::detect_oauth_json(&self.cfg.root).map(|d| d.filename);
                        let cached = self.vault.has_cached_oauth_app();
                        self.set_screen(Screen::Setup {
                            local_stats: stats,
                            error_note: Some(e),
                            detected_json: det,
                            has_cached_app: cached,
                            last_scan: self.time,
                        });
                    }
                },
                WorkerMsg::RestoreDone(res) => match res {
                    Ok((meta, stats, history, launch_after)) => {
                        if launch_after {
                            self.closing_result = Some(LauncherResult::LaunchTarget {
                                active_cfg: self.cfg.clone(),
                                prelaunch_blake3: stats.blake3,
                                history,
                                cloud_active: true,
                            });
                        } else {
                            let t_str = format_local_time(meta.created_utc, &self.i18n);
                            self.set_screen(Screen::Ready {
                                headline: Strings::fmt(&self.i18n.ready_restored, &[("time", &t_str)]),
                                badge: self.i18n.badge_rollback.clone(),
                                latest: meta,
                                history,
                                local_stats: stats,
                                countdown: self.cfg.auto_launch_secs,
                                countdown_paused: true,
                            });
                        }
                    }
                    Err((auth_expired, detail)) => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).ok();
                        self.set_screen(Screen::Error {
                            title: "Snapshot restore failed".to_string(),
                            detail,
                            auth_expired,
                            can_launch_offline: true,
                            local_stats: stats,
                            is_post_upload: false,
                        });
                    }
                },
                WorkerMsg::ResolveLocalDone(res) => match res {
                    Ok((_meta, stats, history)) => {
                        self.closing_result = Some(LauncherResult::LaunchTarget {
                            active_cfg: self.cfg.clone(),
                            prelaunch_blake3: stats.blake3,
                            history,
                            cloud_active: true,
                        });
                    }
                    Err((auth_expired, detail)) => {
                        let stats = crate::archive::scan_saves(&self.cfg.saves_dir).ok();
                        self.set_screen(Screen::Error {
                            title: "Failed to upload local version".to_string(),
                            detail,
                            auth_expired,
                            can_launch_offline: true,
                            local_stats: stats,
                            is_post_upload: false,
                        });
                    }
                },
                WorkerMsg::PostUploadDone(res) => match res {
                    Ok(meta) => {
                        self.set_screen(Screen::UploadDone {
                            meta,
                            remaining: 1.25,
                        });
                    }
                    Err((auth_expired, detail)) => {
                        self.set_screen(Screen::Error {
                            title: "Cloud upload failed".to_string(),
                            detail,
                            auth_expired,
                            can_launch_offline: false,
                            local_stats: None,
                            is_post_upload: true,
                        });
                    }
                },
            }
        }
    }

    fn handle_button(&mut self, act: BtnAction, post_history: &[SnapshotMeta]) {
        match act {
            BtnAction::CloseApp => self.request_exit(),
            BtnAction::LaunchNow => {
                if let Screen::Ready { local_stats, history, .. } = &self.screen {
                    self.closing_result = Some(LauncherResult::LaunchTarget {
                        active_cfg: self.cfg.clone(),
                        prelaunch_blake3: local_stats.blake3.clone(),
                        history: history.clone(),
                        cloud_active: !self.preview_mode,
                    });
                }
            }
            BtnAction::OpenProfiles => {
                if let Screen::Ready { headline, badge, latest, history, local_stats, .. } = &self.screen {
                    let items = profiles::summarize_profiles(&self.cfg, &self.cloud_profiles);
                    let sel = items.iter().position(|p| p.is_active).unwrap_or(0);
                    self.set_screen(Screen::Profiles {
                        items,
                        selected: sel,
                        scroll_y: 0.0,
                        scroll_target: 0.0,
                        return_to: ProfilesReturn::Ready {
                            headline: headline.clone(),
                            badge: badge.clone(),
                            latest: latest.clone(),
                            history: history.clone(),
                            local_stats: local_stats.clone(),
                        },
                    });
                }
            }
            BtnAction::BackFromProfiles => {
                if let Screen::Profiles { return_to, .. } = &self.screen {
                    let ProfilesReturn::Ready { headline, badge, latest, history, local_stats } = return_to.clone();
                    self.set_screen(Screen::Ready {
                        headline,
                        badge,
                        latest,
                        history,
                        local_stats,
                        countdown: self.cfg.auto_launch_secs,
                        countdown_paused: true,
                    });
                }
            }
            BtnAction::OpenCreateProfile => {
                self.open_modal(ConfirmModal::CreateProfileMenu { focus: 0 });
            }
            BtnAction::EditProfile => {
                let modal = if let Screen::Profiles { items, selected, .. } = &self.screen {
                    items.get(*selected).map(|item| {
                        let color_idx = DEFAULT_PROFILE_COLORS
                            .iter()
                            .position(|c| c.eq_ignore_ascii_case(&item.entry.color))
                            .unwrap_or(0);
                        let can_delete = !item.is_active
                            && !item.entry.builtin
                            && item.entry.id != self.cfg.default_profile_id;
                        ConfirmModal::EditProfile {
                            target: item.entry.clone(),
                            name: item.entry.name.clone(),
                            color_idx,
                            can_delete,
                        }
                    })
                } else {
                    None
                };
                if let Some(m) = modal {
                    self.open_modal(m);
                }
            }
            BtnAction::SelectProfile => {
                let pending = if let Screen::Profiles { items, selected, return_to, .. } = &self.screen {
                    if let Some(item) = items.get(*selected) {
                        if item.is_active {
                            let ProfilesReturn::Ready { history, local_stats, .. } = return_to;
                            self.closing_result = Some(LauncherResult::LaunchTarget {
                                active_cfg: self.cfg.clone(),
                                prelaunch_blake3: local_stats.blake3.clone(),
                                history: history.clone(),
                                cloud_active: !self.preview_mode,
                            });
                            None
                        } else {
                            Some(ConfirmModal::SwitchProfile {
                                target: item.entry.clone(),
                            })
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(modal) = pending {
                    self.open_modal(modal);
                }
            }
            BtnAction::OpenTimeline => match &self.screen {
                Screen::Ready { headline, badge, latest, history, local_stats, .. } => {
                    let sel = history
                        .iter()
                        .position(|s| s.blake3 == local_stats.blake3)
                        .unwrap_or(0);
                    self.set_screen(Screen::Timeline {
                        history: history.clone(),
                        active_blake3: local_stats.blake3.clone(),
                        local_stats: local_stats.clone(),
                        selected: sel,
                        scroll_y: 0.0,
                        scroll_target: 0.0,
                        return_to: TimelineReturn::Ready {
                            headline: headline.clone(),
                            badge: badge.clone(),
                            latest: latest.clone(),
                        },
                    });
                }
                Screen::Conflict { local_stats, cloud_latest, history, focus_cloud } => {
                    self.set_screen(Screen::Timeline {
                        history: history.clone(),
                        active_blake3: local_stats.blake3.clone(),
                        local_stats: local_stats.clone(),
                        selected: 0,
                        scroll_y: 0.0,
                        scroll_target: 0.0,
                        return_to: TimelineReturn::Conflict {
                            cloud_latest: cloud_latest.clone(),
                            focus_cloud: *focus_cloud,
                        },
                    });
                }
                _ => {}
            },
            BtnAction::BackToOrigin => {
                if let Screen::Timeline { history, local_stats, return_to, .. } = &self.screen {
                    match return_to.clone() {
                        TimelineReturn::Ready { headline, badge, latest } => {
                            self.set_screen(Screen::Ready {
                                headline,
                                badge,
                                latest,
                                history: history.clone(),
                                local_stats: local_stats.clone(),
                                countdown: self.cfg.auto_launch_secs,
                                countdown_paused: true,
                            });
                        }
                        TimelineReturn::Conflict { cloud_latest, focus_cloud } => {
                            self.set_screen(Screen::Conflict {
                                local_stats: local_stats.clone(),
                                cloud_latest,
                                history: history.clone(),
                                focus_cloud,
                            });
                        }
                    }
                }
            }
            BtnAction::RestoreAndLaunch | BtnAction::RestoreOnly => {
                let launch = act == BtnAction::RestoreAndLaunch;
                let pending = if let Screen::Timeline { history, selected, active_blake3, local_stats, return_to, .. } = &self.screen {
                    if let Some(target) = history.get(*selected).cloned() {
                        let is_already_active = matches!(return_to, TimelineReturn::Ready { .. })
                            && !active_blake3.is_empty()
                            && target.blake3 == *active_blake3;
                        if is_already_active {
                            if launch {
                                self.closing_result = Some(LauncherResult::LaunchTarget {
                                    active_cfg: self.cfg.clone(),
                                    prelaunch_blake3: local_stats.blake3.clone(),
                                    history: history.clone(),
                                    cloud_active: !self.preview_mode,
                                });
                            }
                            None
                        } else {
                            Some(ConfirmModal::Restore {
                                target,
                                history: history.clone(),
                                launch_after: launch,
                            })
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(modal) = pending {
                    self.open_modal(modal);
                }
            }
            BtnAction::ConfirmConflictChoice => {
                if let Screen::Conflict { focus_cloud, .. } = &self.screen {
                    let act = if *focus_cloud { BtnAction::UseCloud } else { BtnAction::UseLocal };
                    self.handle_button(act, post_history);
                }
            }
            BtnAction::UseCloud => {
                if let Screen::Conflict { cloud_latest, history, .. } = &self.screen {
                    self.start_restore_worker(cloud_latest.clone(), history.clone(), false, true);
                }
            }
            BtnAction::UseLocal => {
                if let Screen::Conflict { history, .. } = &self.screen {
                    self.start_resolve_local_worker(history.clone());
                }
            }
            BtnAction::RetrySync => self.start_prelaunch_worker(),
            BtnAction::AuthorizeGoogle => self.start_auth_worker(),
            BtnAction::OpenGoogleConsole => {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("rundll32.exe")
                    .args(["url.dll,FileProtocolHandler", "https://console.cloud.google.com/apis/credentials"])
                    .creation_flags(0x0800_0000)
                    .spawn();
            }
            BtnAction::LaunchOffline => {
                let blake = match &self.screen {
                    Screen::Error { local_stats: Some(s), .. } => s.blake3.clone(),
                    Screen::Setup { local_stats, .. } => local_stats.blake3.clone(),
                    _ => String::new(),
                };
                self.closing_result = Some(LauncherResult::LaunchTarget {
                    active_cfg: self.cfg.clone(),
                    prelaunch_blake3: blake,
                    history: Vec::new(),
                    cloud_active: false,
                });
            }
            BtnAction::RetryUpload => self.start_post_upload_worker(post_history.to_vec()),
        }
    }

    fn handle_action(&mut self, action: UiAction, post_history: &[SnapshotMeta]) {
        if self.closing_result.is_some() {
            return;
        }
        if let Some(ref mut modal) = self.active_modal {
            match modal {
                ConfirmModal::CreateProfileMenu { focus } => match action {
                    UiAction::Up => *focus = focus.saturating_sub(1),
                    UiAction::Down => *focus = (*focus + 1).min(2),
                    UiAction::Confirm => self.execute_active_modal(),
                    UiAction::Back => self.active_modal = None,
                    _ => {}
                },
                ConfirmModal::NameNewProfile { color_idx, .. }
                | ConfirmModal::EditProfile { color_idx, .. } => match action {
                    UiAction::Left => {
                        let n = DEFAULT_PROFILE_COLORS.len();
                        *color_idx = (*color_idx + n - 1) % n;
                    }
                    UiAction::Right => {
                        *color_idx = (*color_idx + 1) % DEFAULT_PROFILE_COLORS.len();
                    }
                    UiAction::Confirm => self.execute_active_modal(),
                    UiAction::Back => self.active_modal = None,
                    _ => {}
                },
                _ => match action {
                    UiAction::Confirm => self.execute_active_modal(),
                    UiAction::Back => self.active_modal = None,
                    _ => {}
                },
            }
            return;
        }
        match &mut self.screen {
            Screen::Busy { .. } => {
                if action == UiAction::Back {
                    self.request_exit();
                }
            }
            Screen::Ready { countdown_paused, .. } => match action {
                UiAction::Confirm => self.handle_button(BtnAction::LaunchNow, post_history),
                UiAction::Timeline => self.handle_button(BtnAction::OpenTimeline, post_history),
                UiAction::AltPrimary if self.cfg.profiles_enabled => self.handle_button(BtnAction::OpenProfiles, post_history),
                UiAction::Back => self.handle_button(BtnAction::CloseApp, post_history),
                UiAction::Up | UiAction::Down | UiAction::Left | UiAction::Right => {
                    *countdown_paused = true;
                }
                _ => {}
            },
            Screen::Profiles { items, selected, scroll_target, .. } => {
                let len = items.len();
                match action {
                    UiAction::Up => {
                        if *selected > 0 {
                            *selected -= 1;
                            ensure_visible_stride(*selected, scroll_target, 62.0, 56.0);
                        }
                    }
                    UiAction::Down => {
                        if *selected + 1 < len {
                            *selected += 1;
                            ensure_visible_stride(*selected, scroll_target, 62.0, 56.0);
                        }
                    }
                    UiAction::Confirm => self.handle_button(BtnAction::SelectProfile, post_history),
                    UiAction::Timeline => self.handle_button(BtnAction::EditProfile, post_history),
                    UiAction::AltPrimary => self.handle_button(BtnAction::OpenCreateProfile, post_history),
                    UiAction::Back => self.handle_button(BtnAction::BackFromProfiles, post_history),
                    _ => {}
                }
            }
            Screen::Timeline { history, selected, scroll_target, .. } => {
                let len = history.len();
                match action {
                    UiAction::Up => {
                        if *selected > 0 {
                            *selected -= 1;
                            ensure_visible(*selected, scroll_target);
                        }
                    }
                    UiAction::Down => {
                        if *selected + 1 < len {
                            *selected += 1;
                            ensure_visible(*selected, scroll_target);
                        }
                    }
                    UiAction::PageUp => {
                        *selected = selected.saturating_sub(4);
                        ensure_visible(*selected, scroll_target);
                    }
                    UiAction::PageDown => {
                        if len > 0 {
                            *selected = (*selected + 4).min(len - 1);
                            ensure_visible(*selected, scroll_target);
                        }
                    }
                    UiAction::Confirm => self.handle_button(BtnAction::RestoreAndLaunch, post_history),
                    UiAction::AltPrimary => self.handle_button(BtnAction::RestoreOnly, post_history),
                    UiAction::Back => self.handle_button(BtnAction::BackToOrigin, post_history),
                    _ => {}
                }
            }
            Screen::Conflict { focus_cloud, .. } => match action {
                UiAction::Left => *focus_cloud = true,
                UiAction::Right => *focus_cloud = false,
                UiAction::Confirm => self.handle_button(BtnAction::ConfirmConflictChoice, post_history),
                UiAction::Timeline => self.handle_button(BtnAction::OpenTimeline, post_history),
                UiAction::Back => self.handle_button(BtnAction::CloseApp, post_history),
                _ => {}
            },
            Screen::Setup { .. } => match action {
                UiAction::Confirm => self.handle_button(BtnAction::AuthorizeGoogle, post_history),
                UiAction::Timeline => self.handle_button(BtnAction::OpenGoogleConsole, post_history),
                UiAction::AltPrimary => self.handle_button(BtnAction::LaunchOffline, post_history),
                UiAction::Back => self.handle_button(BtnAction::CloseApp, post_history),
                _ => {}
            },
            Screen::Error { auth_expired, can_launch_offline, is_post_upload, .. } => {
                let (is_auth, can_off, is_post) = (*auth_expired, *can_launch_offline, *is_post_upload);
                match action {
                    UiAction::Confirm => {
                        if is_post {
                            self.handle_button(BtnAction::RetryUpload, post_history);
                        } else if is_auth {
                            self.handle_button(BtnAction::AuthorizeGoogle, post_history);
                        } else {
                            self.handle_button(BtnAction::RetrySync, post_history);
                        }
                    }
                    UiAction::Timeline if is_auth => self.handle_button(BtnAction::AuthorizeGoogle, post_history),
                    UiAction::AltPrimary if can_off => self.handle_button(BtnAction::LaunchOffline, post_history),
                    UiAction::Back => self.handle_button(BtnAction::CloseApp, post_history),
                    _ => {}
                }
            }
            Screen::UploadDone { .. } => {
                if matches!(action, UiAction::Confirm | UiAction::Back) {
                    self.closing_result = Some(LauncherResult::Exit);
                }
            }
        }
    }

    fn update(&mut self, dt: f32, is_foreground: bool) -> bool {
        self.time += dt;
        self.screen_anim = (self.screen_anim + dt * 4.5).min(1.0);
        if self.active_modal.is_some() {
            self.modal_anim = (self.modal_anim + dt * 7.5).min(1.0);
        } else {
            self.modal_anim = (self.modal_anim - dt * 8.5).max(0.0);
            if self.modal_anim <= 0.005 {
                self.render_modal_cache = None;
            }
        }

        if self.closing_result.is_some() {
            self.window_alpha = (self.window_alpha - dt * 6.5).max(0.0);
            return self.window_alpha <= 0.01;
        } else {
            self.window_alpha = (self.window_alpha + dt * 5.5).min(1.0);
        }

        match &mut self.screen {
            Screen::Busy { progress, display_progress, .. } => {
                let k = 1.0 - (-8.0 * dt).exp();
                *display_progress += (*progress - *display_progress) * k;
            }
            Screen::Ready { countdown, countdown_paused, local_stats, history, .. } => {
                let hover_btn = self.buttons.iter().any(|b| hit(b.rect, self.mouse_x, self.mouse_y));
                if !*countdown_paused && !hover_btn && is_foreground && self.active_modal.is_none() {
                    *countdown -= dt;
                    if *countdown <= 0.0 {
                        self.closing_result = Some(LauncherResult::LaunchTarget {
                            active_cfg: self.cfg.clone(),
                            prelaunch_blake3: local_stats.blake3.clone(),
                            history: history.clone(),
                            cloud_active: !self.preview_mode,
                        });
                    }
                }
            }
            Screen::Timeline { scroll_y, scroll_target, .. }
            | Screen::Profiles { scroll_y, scroll_target, .. } => {
                let k = 1.0 - (-16.0 * dt).exp();
                *scroll_y += (*scroll_target - *scroll_y) * k;
            }
            Screen::Setup { detected_json, has_cached_app, last_scan, .. } => {
                if self.time - *last_scan >= 0.8 {
                    *last_scan = self.time;
                    *detected_json = Vault::detect_oauth_json(&self.cfg.root).map(|d| d.filename);
                    *has_cached_app = self.vault.has_cached_oauth_app();
                }
            }
            Screen::UploadDone { remaining, .. } => {
                *remaining -= dt;
                if *remaining <= 0.0 {
                    self.closing_result = Some(LauncherResult::Exit);
                }
            }
            _ => {}
        }

        false
    }

    fn build_dock_buttons(&mut self) {
        let mut btns: Vec<DockButton> = Vec::new();
        match &self.screen {
            Screen::Busy { .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: self.i18n.btn_cancel.clone(),
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
            }
            Screen::Ready { history, .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: self.i18n.btn_exit.clone(),
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                if !history.is_empty() {
                    btns.push(DockButton {
                        action: BtnAction::OpenTimeline,
                        gamepad_key: "Y",
                        gamepad_col: COL_XBOX_Y,
                        kb_key: "R",
                        label: Strings::fmt(&self.i18n.btn_history_count, &[("count", &history.len().to_string())]),
                        style: BtnStyle::Secondary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
                if self.cfg.profiles_enabled {
                    let count = profiles::merged_profiles(&self.cfg, &self.cloud_profiles).len();
                    let label = if count > 1 {
                        Strings::fmt(&self.i18n.btn_profiles_count, &[("count", &count.to_string())])
                    } else {
                        self.i18n.btn_profiles.clone()
                    };
                    btns.push(DockButton {
                        action: BtnAction::OpenProfiles,
                        gamepad_key: "X",
                        gamepad_col: COL_XBOX_X,
                        kb_key: "X",
                        label,
                        style: BtnStyle::Secondary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
                btns.push(DockButton {
                    action: BtnAction::LaunchNow,
                    gamepad_key: "A",
                    gamepad_col: COL_XBOX_A,
                    kb_key: "ENTER",
                    label: self.i18n.btn_launch_now.clone(),
                    style: BtnStyle::Primary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
            }
            Screen::Profiles { items, selected, .. } => {
                btns.push(DockButton {
                    action: BtnAction::BackFromProfiles,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: self.i18n.btn_back.clone(),
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                btns.push(DockButton {
                    action: BtnAction::OpenCreateProfile,
                    gamepad_key: "X",
                    gamepad_col: COL_XBOX_X,
                    kb_key: "X",
                    label: self.i18n.btn_new_import.clone(),
                    style: BtnStyle::Secondary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                if !items.is_empty() {
                    btns.push(DockButton {
                        action: BtnAction::EditProfile,
                        gamepad_key: "Y",
                        gamepad_col: COL_XBOX_Y,
                        kb_key: "R",
                        label: self.i18n.btn_edit_profile.clone(),
                        style: BtnStyle::Secondary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
                if let Some(sel) = items.get(*selected) {
                    btns.push(DockButton {
                        action: BtnAction::SelectProfile,
                        gamepad_key: "A",
                        gamepad_col: COL_XBOX_A,
                        kb_key: "ENTER",
                        label: if sel.is_active {
                            self.i18n.btn_launch_profile.clone()
                        } else {
                            self.i18n.btn_use_profile.clone()
                        },
                        style: BtnStyle::Primary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
            }
            Screen::Timeline { history, selected, active_blake3, return_to, .. } => {
                btns.push(DockButton {
                    action: BtnAction::BackToOrigin,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: match return_to {
                        TimelineReturn::Conflict { .. } => self.i18n.btn_back_conflict.clone(),
                        TimelineReturn::Ready { .. } => self.i18n.btn_back.clone(),
                    },
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                if let Some(sel) = history.get(*selected) {
                    let is_already_active = matches!(return_to, TimelineReturn::Ready { .. })
                        && !active_blake3.is_empty()
                        && sel.blake3 == *active_blake3;
                    if !is_already_active {
                        btns.push(DockButton {
                            action: BtnAction::RestoreOnly,
                            gamepad_key: "X",
                            gamepad_col: COL_XBOX_X,
                            kb_key: "X",
                            label: self.i18n.btn_restore_only.clone(),
                            style: BtnStyle::Secondary,
                            rect: rect(0.0, 0.0, 0.0, 0.0),
                        });
                    }
                    btns.push(DockButton {
                        action: BtnAction::RestoreAndLaunch,
                        gamepad_key: "A",
                        gamepad_col: COL_XBOX_A,
                        kb_key: "ENTER",
                        label: if is_already_active {
                            self.i18n.btn_launch_this.clone()
                        } else {
                            self.i18n.btn_restore_launch.clone()
                        },
                        style: BtnStyle::Primary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
            }
            Screen::Conflict { focus_cloud, .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: self.i18n.btn_exit.clone(),
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                btns.push(DockButton {
                    action: BtnAction::OpenTimeline,
                    gamepad_key: "Y",
                    gamepad_col: COL_XBOX_Y,
                    kb_key: "R",
                    label: self.i18n.btn_history.clone(),
                    style: BtnStyle::Secondary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                btns.push(DockButton {
                    action: BtnAction::ConfirmConflictChoice,
                    gamepad_key: "A",
                    gamepad_col: COL_XBOX_A,
                    kb_key: "ENTER",
                    label: if *focus_cloud {
                        self.i18n.btn_confirm_cloud.clone()
                    } else {
                        self.i18n.btn_confirm_local.clone()
                    },
                    style: BtnStyle::Primary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
            }
            Screen::Setup { detected_json, has_cached_app, .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: self.i18n.btn_exit.clone(),
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                btns.push(DockButton {
                    action: BtnAction::LaunchOffline,
                    gamepad_key: "X",
                    gamepad_col: COL_XBOX_X,
                    kb_key: "X",
                    label: self.i18n.btn_skip_offline.clone(),
                    style: BtnStyle::Secondary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                if detected_json.is_none() && !*has_cached_app {
                    btns.push(DockButton {
                        action: BtnAction::OpenGoogleConsole,
                        gamepad_key: "Y",
                        gamepad_col: COL_XBOX_Y,
                        kb_key: "R",
                        label: self.i18n.btn_open_gcloud.clone(),
                        style: BtnStyle::Secondary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
                btns.push(DockButton {
                    action: BtnAction::AuthorizeGoogle,
                    gamepad_key: "A",
                    gamepad_col: COL_XBOX_A,
                    kb_key: "ENTER",
                    label: if detected_json.is_some() || *has_cached_app {
                        self.i18n.btn_sign_in_personal.clone()
                    } else {
                        self.i18n.btn_sign_in.clone()
                    },
                    style: BtnStyle::Primary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
            }
            Screen::Error { auth_expired, can_launch_offline, is_post_upload, .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "B",
                    gamepad_col: COL_XBOX_B,
                    kb_key: "ESC",
                    label: if *is_post_upload {
                        self.i18n.btn_close_local_safe.clone()
                    } else {
                        self.i18n.btn_exit.clone()
                    },
                    style: BtnStyle::Ghost,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
                if *can_launch_offline {
                    btns.push(DockButton {
                        action: BtnAction::LaunchOffline,
                        gamepad_key: "X",
                        gamepad_col: COL_XBOX_X,
                        kb_key: "X",
                        label: self.i18n.btn_launch_offline.clone(),
                        style: BtnStyle::Secondary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
                if *auth_expired {
                    btns.push(DockButton {
                        action: BtnAction::AuthorizeGoogle,
                        gamepad_key: "A",
                        gamepad_col: COL_XBOX_A,
                        kb_key: "ENTER",
                        label: self.i18n.btn_relink_google.clone(),
                        style: BtnStyle::Primary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                } else {
                    btns.push(DockButton {
                        action: if *is_post_upload { BtnAction::RetryUpload } else { BtnAction::RetrySync },
                        gamepad_key: "A",
                        gamepad_col: COL_XBOX_A,
                        kb_key: "ENTER",
                        label: if *is_post_upload {
                            self.i18n.btn_retry_upload.clone()
                        } else {
                            self.i18n.btn_retry_sync.clone()
                        },
                        style: BtnStyle::Primary,
                        rect: rect(0.0, 0.0, 0.0, 0.0),
                    });
                }
            }
            Screen::UploadDone { .. } => {
                btns.push(DockButton {
                    action: BtnAction::CloseApp,
                    gamepad_key: "A",
                    gamepad_col: COL_XBOX_A,
                    kb_key: "ENTER",
                    label: self.i18n.btn_close.clone(),
                    style: BtnStyle::Primary,
                    rect: rect(0.0, 0.0, 0.0, 0.0),
                });
            }
        }

        let mut cursor_x = WIN_W - 34.0;
        let btn_h = 44.0;
        let btn_y = DOCK_Y + (WIN_H - DOCK_Y - btn_h) * 0.5;
        for b in btns.iter_mut().rev() {
            let key_w = if self.input_mode == InputMode::Gamepad {
                30.0
            } else {
                (b.kb_key.len() as f32) * 8.0 + 18.0
            };
            let text_w = (b.label.chars().count() as f32) * 8.2;
            let w = (key_w + text_w + 38.0).max(112.0);
            cursor_x -= w;
            b.rect = rect(cursor_x, btn_y, w, btn_h);
            cursor_x -= 12.0;
        }
        self.buttons = btns;
    }

    fn render(&mut self, gfx: &GfxResources) {
        self.build_dock_buttons();

        let ease = 1.0 - (1.0 - self.screen_anim).powi(3);
        let slide_y = (1.0 - ease) * 14.0;

        unsafe {
            gfx.rt.BeginDraw();
            gfx.rt.Clear(Some(&self.pal.bg));
        }

        // 1. Ambient radial glow
        let glow_col = match &self.screen {
            Screen::Ready { .. } | Screen::UploadDone { .. } => with_alpha(self.pal.accent_success, 0.10),
            Screen::Conflict { .. } | Screen::Error { .. } => with_alpha(self.pal.accent_warning, 0.11),
            _ => with_alpha(self.pal.accent_primary, 0.12),
        };
        let amb = gfx.radial_grad(WIN_W * 0.32, HERO_H + 130.0, 460.0, 220.0, &[
            (0.0, glow_col),
            (1.0, with_alpha(self.pal.bg, 0.0)),
        ]);
        unsafe {
            gfx.rt.FillRectangle(&rect(0.0, HERO_H, WIN_W, DOCK_Y - HERO_H), &amb);
        }

        // 2. Top Hero Banner (custom hero.png OR built-in free procedural twilight aurora!)
        self.render_hero(gfx);

        // 3. Content Stage
        match &self.screen {
            Screen::Busy { title, subtitle, display_progress, is_upload, .. } => {
                self.render_busy(gfx, title, subtitle, *display_progress, *is_upload, slide_y, ease);
            }
            Screen::Ready { headline, badge, latest, history, local_stats, countdown, countdown_paused } => {
                self.render_ready(gfx, headline, badge, latest, history, local_stats, *countdown, *countdown_paused, slide_y, ease);
            }
            Screen::Timeline { history, active_blake3, selected, scroll_y, .. } => {
                self.render_timeline(gfx, history, active_blake3, *selected, *scroll_y, slide_y, ease);
            }
            Screen::Profiles { items, selected, scroll_y, .. } => {
                self.render_profiles(gfx, items, *selected, *scroll_y, slide_y, ease);
            }
            Screen::Conflict { local_stats, cloud_latest, focus_cloud, .. } => {
                self.render_conflict(gfx, local_stats, cloud_latest, *focus_cloud, slide_y, ease);
            }
            Screen::Setup { local_stats, error_note, detected_json, has_cached_app, .. } => {
                self.render_setup(gfx, local_stats, error_note.as_deref(), detected_json.as_deref(), *has_cached_app, slide_y, ease);
            }
            Screen::Error { title, detail, auth_expired, is_post_upload, .. } => {
                self.render_error(gfx, title, detail, *auth_expired, *is_post_upload, slide_y, ease);
            }
            Screen::UploadDone { meta, .. } => {
                self.render_upload_done(gfx, meta, slide_y, ease);
            }
        }

        // 4. Action Dock
        self.render_dock(gfx);

        // 5. Confirmation Modal (Exit / Restore)
        if self.modal_anim > 0.01 {
            self.render_confirm_modal(gfx);
        }

        gfx.stroke_rr(rect(0.5, 0.5, WIN_W - 1.0, WIN_H - 1.0), 8.0, with_alpha(self.pal.accent_primary, 0.16), 1.0);

        unsafe {
            let _ = gfx.rt.EndDraw(None, None);
        }
    }

    fn render_hero(&self, gfx: &GfxResources) {
        unsafe {
            gfx.rt.PushAxisAlignedClip(
                &rect(0.0, 0.0, WIN_W, HERO_H),
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        if let Some(hero) = &gfx.hero_bmp {
            let sz = unsafe { hero.GetSize() };
            let aspect = if sz.height > 1.0 { sz.width / sz.height } else { 1920.0 / 620.0 };
            let zoom = 1.02 + 0.014 * (self.time * 0.35).sin();
            let pan_x = 12.0 * (self.time * 0.22).cos();
            let draw_w = WIN_W * zoom;
            let draw_h = (draw_w / aspect).max(HERO_H * zoom);
            let x0 = (WIN_W - draw_w) * 0.5 + pan_x;
            let y0 = (HERO_H - draw_h) * 0.42;
            unsafe {
                gfx.rt.DrawBitmap(
                    hero,
                    Some(&rect(x0, y0, draw_w, draw_h)),
                    0.92,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
            let scrim_h = gfx.linear_grad(0.0, 0.0, WIN_W, 0.0, &[
                (0.0, with_alpha(self.pal.bg, 0.86)),
                (0.32, with_alpha(self.pal.bg, 0.36)),
                (0.68, with_alpha(self.pal.bg, 0.22)),
                (1.0, with_alpha(self.pal.bg, 0.78)),
            ]);
            unsafe { gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &scrim_h); }
        } else {
            // Free built-in procedural aurora twilight backdrop (zero external assets required!)
            let sky = gfx.linear_grad(0.0, 0.0, WIN_W, HERO_H, &[
                (0.0, self.pal.bg),
                (0.45, with_alpha(self.pal.accent_tertiary, 0.26)),
                (0.85, with_alpha(self.pal.accent_primary, 0.22)),
                (1.0, self.pal.bg),
            ]);
            unsafe { gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &sky); }

            let drift = 45.0 * (self.time * 0.30).sin();
            let orb1 = gfx.radial_grad(240.0 + drift, 85.0, 340.0, 170.0, &[
                (0.0, with_alpha(self.pal.accent_tertiary, 0.34)),
                (1.0, with_alpha(self.pal.bg, 0.0)),
            ]);
            let orb2 = gfx.radial_grad(760.0 - drift, 120.0, 320.0, 165.0, &[
                (0.0, with_alpha(self.pal.accent_primary, 0.30)),
                (0.6, with_alpha(self.pal.accent_secondary, 0.14)),
                (1.0, with_alpha(self.pal.bg, 0.0)),
            ]);
            let orb3 = gfx.radial_grad(520.0, 40.0, 260.0, 120.0, &[
                (0.0, with_alpha(self.pal.accent_success, 0.14)),
                (1.0, with_alpha(self.pal.bg, 0.0)),
            ]);
            unsafe {
                gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &orb1);
                gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &orb2);
                gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &orb3);
            }
            // Subtle architectural grid lines
            let grid_b = gfx.brush(rgba(0xFF, 0xFF, 0xFF, 0.035));
            for i in 1..12 {
                let gx = i as f32 * 90.0;
                unsafe {
                    gfx.rt.DrawLine(D2D_POINT_2F { X: gx, Y: 0.0 }, D2D_POINT_2F { X: gx, Y: HERO_H }, &grid_b, 1.0, None);
                }
            }
        }

        // Bottom melt into pal.bg
        let scrim_v = gfx.linear_grad(0.0, 0.0, 0.0, HERO_H, &[
            (0.0, with_alpha(self.pal.bg, 0.22)),
            (0.55, with_alpha(self.pal.bg, 0.18)),
            (0.86, with_alpha(self.pal.bg, 0.84)),
            (1.0, self.pal.bg),
        ]);
        unsafe { gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, HERO_H), &scrim_v); }

        if let Some(logo) = &gfx.logo_bmp {
            let sz = unsafe { logo.GetSize() };
            let aspect = if sz.height > 1.0 { sz.width / sz.height } else { 1.26 };
            let lh = 160.0_f32;
            let lw = (lh * aspect).min(380.0);
            let actual_h = lw / aspect;
            let logo_glow = gfx.radial_grad(34.0 + lw * 0.5, 30.0 + actual_h * 0.5, lw * 0.72, actual_h * 0.65, &[
                (0.0, with_alpha(self.pal.accent_primary, 0.26)),
                (0.55, with_alpha(self.pal.accent_tertiary, 0.14)),
                (1.0, rgba(0, 0, 0, 0.0)),
            ]);
            unsafe {
                gfx.rt.FillRectangle(&rect(0.0, 0.0, lw + 120.0, HERO_H), &logo_glow);
                gfx.rt.DrawBitmap(
                    logo,
                    Some(&rect(34.0, 30.0 + (lh - actual_h) * 0.5, lw, actual_h)),
                    1.0,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        } else {
            // Free built-in geometric emblem + crisp typographic title
            let ex = 64.0;
            let ey = 96.0;
            let eb = gfx.brush(with_alpha(self.pal.accent_tertiary, 0.22));
            unsafe {
                gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: ex, Y: ey }, radiusX: 28.0, radiusY: 28.0 }, &eb);
            }
            gfx.draw_arc(ex, ey, 28.0, -PI * 0.75, PI * 1.35, self.pal.accent_success, 2.4);
            gfx.draw_arc(ex, ey, 28.0, PI * 0.65, PI * 0.55, self.pal.accent_primary, 2.4);
            gfx.draw_shield(ex, ey, 1.25, COL_TEXT);

            gfx.draw_text(&self.cfg.title, &gfx.fmt_hero_display, rect(108.0, 56.0, 560.0, 58.0), COL_TEXT);
            if !self.cfg.subtitle.is_empty() {
                gfx.draw_text(&self.cfg.subtitle, &gfx.fmt_body, rect(110.0, 114.0, 520.0, 26.0), COL_TEXT_SUB);
            }
        }

        unsafe { gfx.rt.PopAxisAlignedClip(); }

        // Accent hairline divider
        let hairline = gfx.linear_grad(0.0, HERO_H, WIN_W, HERO_H, &[
            (0.0, with_alpha(self.pal.accent_tertiary, 0.0)),
            (0.18, with_alpha(self.pal.accent_tertiary, 0.75)),
            (0.50, with_alpha(self.pal.accent_primary, 0.95)),
            (0.82, with_alpha(self.pal.accent_secondary, 0.80)),
            (1.0, with_alpha(self.pal.accent_secondary, 0.0)),
        ]);
        unsafe { gfx.rt.FillRectangle(&rect(0.0, HERO_H - 1.0, WIN_W, 2.0), &hairline); }

        self.render_hero_pills(gfx);
    }

    fn render_hero_pills(&self, gfx: &GfxResources) {
        let close_r = rect(WIN_W - 48.0, 18.0, 30.0, 30.0);
        let close_hov = hit(close_r, self.mouse_x, self.mouse_y) && self.active_modal.is_none();
        gfx.fill_rr(
            close_r,
            15.0,
            if close_hov { with_alpha(self.pal.accent_danger, 0.85) } else { with_alpha(self.pal.bg, 0.65) },
        );
        gfx.stroke_rr(close_r, 15.0, rgba(0xFF, 0xFF, 0xFF, if close_hov { 0.35 } else { 0.14 }), 1.0);
        let cx = close_r.left + 15.0;
        let cy = close_r.top + 15.0;
        let xb = gfx.brush(if close_hov { COL_TEXT } else { COL_TEXT_SUB });
        unsafe {
            gfx.rt.DrawLine(D2D_POINT_2F { X: cx - 4.5, Y: cy - 4.5 }, D2D_POINT_2F { X: cx + 4.5, Y: cy + 4.5 }, &xb, 1.8, &gfx.stroke_round);
            gfx.rt.DrawLine(D2D_POINT_2F { X: cx + 4.5, Y: cy - 4.5 }, D2D_POINT_2F { X: cx - 4.5, Y: cy + 4.5 }, &xb, 1.8, &gfx.stroke_round);
        }

        let (dot_col, status_txt): (D2D1_COLOR_F, &str) = match &self.screen {
            Screen::Ready { .. } | Screen::Timeline { .. } | Screen::Profiles { .. } | Screen::UploadDone { .. } => (self.pal.accent_success, &self.i18n.pill_connected),
            Screen::Busy { .. } => (self.pal.accent_primary, &self.i18n.pill_syncing),
            Screen::Conflict { .. } => (self.pal.accent_warning, &self.i18n.pill_conflict),
            Screen::Error { .. } => (self.pal.accent_danger, &self.i18n.pill_offline),
            Screen::Setup { .. } => (self.pal.accent_secondary, &self.i18n.pill_unlinked),
        };
        let p1_w = (status_txt.chars().count() as f32 * 7.2 + 42.0).clamp(158.0, 260.0);
        let p1 = rect(WIN_W - 60.0 - p1_w, 18.0, p1_w, 30.0);
        gfx.fill_rr(p1, 15.0, with_alpha(self.pal.bg, 0.78));
        gfx.stroke_rr(p1, 15.0, with_alpha(dot_col, 0.36), 1.0);
        let pulse = 0.65 + 0.35 * (self.time * 3.8).sin();
        let db = gfx.brush(with_alpha(dot_col, pulse));
        unsafe {
            gfx.rt.FillEllipse(
                &D2D1_ELLIPSE { point: D2D_POINT_2F { X: p1.left + 15.0, Y: p1.top + 15.0 }, radiusX: 4.0, radiusY: 4.0 },
                &db,
            );
        }
        gfx.draw_text(status_txt, &gfx.fmt_section, rect(p1.left + 26.0, p1.top, p1_w - 34.0, 30.0), COL_TEXT);

        if !self.cfg.badge.is_empty() {
            let p2_w = (self.cfg.badge.chars().count() as f32 * 6.9 + 26.0).clamp(150.0, 340.0);
            let p2 = rect(WIN_W - 60.0 - p2_w, 56.0, p2_w, 26.0);
            gfx.fill_rr(p2, 13.0, with_alpha(self.pal.bg, 0.64));
            gfx.stroke_rr(p2, 13.0, rgba(0xFF, 0xFF, 0xFF, 0.12), 1.0);
            gfx.draw_text_center(&self.cfg.badge, &gfx.fmt_small, p2, COL_TEXT_SUB);
        }

        let footer_label = if !self.cfg.subtitle.is_empty() && gfx.logo_bmp.is_some() {
            format!("{}  ·  {}: {}", self.cfg.subtitle.to_ascii_uppercase(), self.i18n.device_prefix, self.cfg.device_name)
        } else {
            format!("SAVEDOCK v{}  ·  {}: {}", env!("CARGO_PKG_VERSION"), self.i18n.device_prefix, self.cfg.device_name)
        };
        gfx.draw_text(
            &footer_label,
            &gfx.fmt_section,
            rect(38.0, HERO_H - 30.0, 560.0, 22.0),
            with_alpha(COL_TEXT_SUB, 0.88),
        );

        if self.cfg.profiles_enabled && !self.cfg.active_profile_name.is_empty() {
            let prof_col = parse_hex_color(&self.cfg.active_profile_color, 1.0, self.pal.accent_success);
            let prof_txt = format!("{}: {}", self.i18n.profile_pill_prefix, self.cfg.active_profile_name.to_ascii_uppercase());
            let pw = (prof_txt.chars().count() as f32 * 7.2 + 38.0).clamp(136.0, 320.0);
            let pr = rect(WIN_W - 36.0 - pw, HERO_H - 34.0, pw, 26.0);
            gfx.fill_rr(pr, 13.0, with_alpha(self.pal.bg, 0.78));
            gfx.stroke_rr(pr, 13.0, with_alpha(prof_col, 0.55), 1.1);
            let dot_b = gfx.brush(prof_col);
            unsafe {
                gfx.rt.FillEllipse(
                    &D2D1_ELLIPSE { point: D2D_POINT_2F { X: pr.left + 14.0, Y: pr.top + 13.0 }, radiusX: 4.0, radiusY: 4.0 },
                    &dot_b,
                );
            }
            gfx.draw_text(&prof_txt, &gfx.fmt_section, rect(pr.left + 24.0, pr.top, pw - 32.0, 26.0), COL_TEXT);
        }
    }

    fn render_busy(&self, gfx: &GfxResources, title: &str, subtitle: &str, progress: f32, is_upload: bool, slide_y: f32, ease: f32) {
        let card = rect(36.0, 266.0 + slide_y, WIN_W - 72.0, 240.0);
        gfx.fill_rr(card, 16.0, with_alpha(self.pal.surface, 0.92 * ease));
        gfx.stroke_rr(card, 16.0, with_alpha(if is_upload { self.pal.accent_success } else { self.pal.accent_primary }, 0.45 * ease), 1.0);

        let sx = card.left + 64.0;
        let sy = card.top + 86.0;
        let a1 = self.time * 3.6;
        let a2 = -self.time * 2.4;
        gfx.draw_arc(sx, sy, 26.0, a1, PI * 1.15, with_alpha(if is_upload { self.pal.accent_success } else { self.pal.accent_primary }, ease), 3.4);
        gfx.draw_arc(sx, sy, 26.0, a1 + PI * 1.25, PI * 0.45, with_alpha(self.pal.accent_secondary, ease), 3.4);
        gfx.draw_arc(sx, sy, 17.0, a2, PI * 0.95, with_alpha(if is_upload { self.pal.accent_primary } else { self.pal.accent_success }, 0.85 * ease), 2.4);

        gfx.draw_text(title, &gfx.fmt_title, rect(card.left + 114.0, card.top + 52.0, card.right - card.left - 140.0, 34.0), with_alpha(COL_TEXT, ease));
        gfx.draw_text(subtitle, &gfx.fmt_subtitle, rect(card.left + 114.0, card.top + 92.0, card.right - card.left - 140.0, 44.0), with_alpha(COL_TEXT_SUB, ease));

        let bar = rect(card.left + 36.0, card.top + 158.0, card.right - card.left - 72.0, 9.0);
        gfx.fill_rr(bar, 4.5, rgba(0x27, 0x1A, 0x3F, 0.95));
        let fill_w = ((bar.right - bar.left) * progress.clamp(0.06, 1.0)).max(24.0);
        let fill_r = rect(bar.left, bar.top, fill_w, 9.0);
        let grad = gfx.linear_grad(bar.left, 0.0, bar.right, 0.0, &[
            (0.0, if is_upload { self.pal.accent_success } else { self.pal.accent_tertiary }),
            (0.45, self.pal.accent_primary),
            (0.85, self.pal.accent_secondary),
            (1.0, COL_PEACH),
        ]);
        unsafe {
            gfx.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fill_r, radiusX: 4.5, radiusY: 4.5 }, &grad);
            gfx.rt.PushAxisAlignedClip(&fill_r, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let sweep = ((self.time * 0.9) % 1.4) - 0.2;
            let sh_x = bar.left + sweep * fill_w;
            let shimmer = gfx.linear_grad(sh_x - 45.0, 0.0, sh_x + 45.0, 0.0, &[
                (0.0, rgba(0xFF, 0xFF, 0xFF, 0.0)),
                (0.5, rgba(0xFF, 0xFF, 0xFF, 0.38)),
                (1.0, rgba(0xFF, 0xFF, 0xFF, 0.0)),
            ]);
            gfx.rt.FillRectangle(&rect(sh_x - 45.0, bar.top, 90.0, 9.0), &shimmer);
            gfx.rt.PopAxisAlignedClip();
        }

        gfx.draw_shield(card.left + 46.0, card.top + 202.0, 0.85, with_alpha(self.pal.accent_success, 0.85 * ease));
        gfx.draw_text(
            &self.i18n.security_footer,
            &gfx.fmt_small,
            rect(card.left + 64.0, card.top + 190.0, card.right - card.left - 96.0, 24.0),
            with_alpha(COL_TEXT_MUTED, ease),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_ready(
        &self,
        gfx: &GfxResources,
        headline: &str,
        badge: &str,
        latest: &SnapshotMeta,
        history: &[SnapshotMeta],
        local_stats: &SaveStats,
        countdown: f32,
        paused: bool,
        slide_y: f32,
        ease: f32,
    ) {
        let card = rect(36.0, 258.0 + slide_y, WIN_W - 72.0, 258.0);
        gfx.fill_rr(card, 16.0, with_alpha(self.pal.surface, 0.93 * ease));
        gfx.stroke_rr(card, 16.0, with_alpha(COL_BORDER, ease), 1.0);

        let cx = card.left + 44.0;
        let cy = card.top + 42.0;
        let cb = gfx.brush(with_alpha(self.pal.accent_success, 0.16 * ease));
        unsafe {
            gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: cx, Y: cy }, radiusX: 20.0, radiusY: 20.0 }, &cb);
        }
        gfx.draw_arc(cx, cy, 20.0, 0.0, PI * 1.999, with_alpha(self.pal.accent_success, 0.7 * ease), 1.6);
        gfx.draw_checkmark(cx, cy, 1.0, with_alpha(self.pal.accent_success, ease));

        gfx.draw_text(headline, &gfx.fmt_title, rect(card.left + 78.0, card.top + 24.0, 620.0, 36.0), with_alpha(COL_TEXT, ease));

        let badge_w = (badge.chars().count() as f32 * 7.6 + 26.0).max(110.0);
        let badge_r = rect(card.right - 26.0 - badge_w, card.top + 28.0, badge_w, 26.0);
        gfx.fill_rr(badge_r, 13.0, with_alpha(self.pal.accent_success, 0.14 * ease));
        gfx.stroke_rr(badge_r, 13.0, with_alpha(self.pal.accent_success, 0.45 * ease), 1.0);
        gfx.draw_text_center(badge, &gfx.fmt_section, badge_r, with_alpha(self.pal.accent_success, ease));

        let gap = 14.0;
        let sub_w = (card.right - card.left - 52.0 - gap * 2.0) / 3.0;
        let sub_y = card.top + 82.0;
        let sub_h = 92.0;

        let origin_dev = if latest.pc_name.is_empty() { &self.cfg.device_name } else { &latest.pc_name };
        let cols = [
            (
                self.i18n.col_last_save.as_str(),
                if latest.created_utc > 0 { format_local_time(latest.created_utc, &self.i18n) } else { self.i18n.none.clone() },
                Strings::fmt(&self.i18n.origin_prefix, &[("device", origin_dev)]),
                self.pal.accent_secondary,
            ),
            (
                self.i18n.col_local_integrity.as_str(),
                format!("{} {} · {}", local_stats.file_count, self.i18n.files_word, format_bytes(local_stats.total_bytes)),
                format!("BLAKE3 #{}", &local_stats.blake3[..8.min(local_stats.blake3.len())]),
                self.pal.accent_success,
            ),
            (
                self.i18n.col_cloud_history.as_str(),
                Strings::fmt(
                    &self.i18n.snapshots_of,
                    &[("count", &history.len().to_string()), ("max", &self.cfg.max_cloud_snapshots.to_string())],
                ),
                if self.input_mode == InputMode::Gamepad {
                    self.i18n.hint_press_timeline_gp.clone()
                } else {
                    self.i18n.hint_press_timeline_kb.clone()
                },
                self.pal.accent_primary,
            ),
        ];

        for (i, (label, val, sub, accent)) in cols.iter().enumerate() {
            let x = card.left + 26.0 + i as f32 * (sub_w + gap);
            let sr = rect(x, sub_y, sub_w, sub_h);
            gfx.fill_rr(sr, 12.0, with_alpha(self.pal.surface_hi, 0.72 * ease));
            gfx.stroke_rr(sr, 12.0, rgba(0xFF, 0xFF, 0xFF, 0.08 * ease), 1.0);
            gfx.fill_rr(rect(x + 14.0, sub_y, 34.0, 2.5), 1.25, with_alpha(*accent, 0.9 * ease));
            gfx.draw_text(label, &gfx.fmt_section, rect(x + 14.0, sub_y + 12.0, sub_w - 28.0, 18.0), with_alpha(COL_TEXT_MUTED, ease));
            gfx.draw_text(val, &gfx.fmt_card_val, rect(x + 14.0, sub_y + 34.0, sub_w - 28.0, 26.0), with_alpha(COL_TEXT, ease));
            gfx.draw_text(sub, &gfx.fmt_small, rect(x + 14.0, sub_y + 62.0, sub_w - 28.0, 20.0), with_alpha(COL_TEXT_SUB, ease));
        }

        let bar_y = card.top + 196.0;
        let bar_w = card.right - card.left - 52.0;
        let (k_go, k_hist) = if self.input_mode == InputMode::Gamepad { ("[A]", "[Y]") } else { ("[ENTER]", "[R]") };
        let secs_str = format!("{:.1}", countdown.max(0.0));
        let status_line = if paused {
            Strings::fmt(&self.i18n.countdown_paused, &[("go", k_go), ("hist", k_hist)])
        } else {
            Strings::fmt(&self.i18n.countdown_active, &[("secs", &secs_str), ("go", k_go), ("hist", k_hist)])
        };
        gfx.draw_text(&status_line, &gfx.fmt_small, rect(card.left + 26.0, bar_y, bar_w, 20.0), with_alpha(COL_TEXT_SUB, ease));

        let track = rect(card.left + 26.0, bar_y + 26.0, bar_w, 6.0);
        gfx.fill_rr(track, 3.0, rgba(0x28, 0x1C, 0x42, 0.95));
        let frac = if paused { 1.0 } else { (countdown / self.cfg.auto_launch_secs).clamp(0.0, 1.0) };
        let fill = rect(track.left, track.top, (bar_w * frac).max(6.0), 6.0);
        let grad = gfx.linear_grad(track.left, 0.0, track.right, 0.0, &[
            (0.0, self.pal.accent_primary),
            (0.55, self.pal.accent_secondary),
            (1.0, COL_PEACH),
        ]);
        unsafe {
            gfx.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fill, radiusX: 3.0, radiusY: 3.0 }, &grad);
        }
    }

    fn render_timeline(
        &self,
        gfx: &GfxResources,
        history: &[SnapshotMeta],
        active_blake3: &str,
        selected: usize,
        scroll_y: f32,
        slide_y: f32,
        ease: f32,
    ) {
        let header_y = 252.0 + slide_y;
        gfx.draw_text(
            &self.i18n.timeline_header,
            &gfx.fmt_section,
            rect(38.0, header_y, 500.0, 24.0),
            with_alpha(self.pal.accent_secondary, ease),
        );
        gfx.draw_shield(WIN_W - 350.0, header_y + 12.0, 0.72, with_alpha(self.pal.accent_success, 0.85 * ease));
        gfx.draw_text_right(
            &self.i18n.timeline_backup_note,
            &gfx.fmt_small,
            rect(WIN_W - 340.0, header_y, 302.0, 24.0),
            with_alpha(COL_TEXT_SUB, ease),
        );

        let list_r = rect(36.0, 282.0 + slide_y, WIN_W - 72.0, 238.0);
        gfx.fill_rr(list_r, 14.0, with_alpha(self.pal.surface, 0.88 * ease));
        gfx.stroke_rr(list_r, 14.0, with_alpha(COL_BORDER, ease), 1.0);

        if history.is_empty() {
            gfx.draw_text_center(&self.i18n.timeline_empty, &gfx.fmt_body, list_r, with_alpha(COL_TEXT_SUB, ease));
            return;
        }

        let inner = rect(list_r.left + 10.0, list_r.top + 8.0, list_r.right - list_r.left - 28.0, list_r.bottom - list_r.top - 16.0);
        unsafe {
            gfx.rt.PushAxisAlignedClip(&inner, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        let row_h = 50.0;
        let stride = 56.0;

        for (idx, snap) in history.iter().enumerate() {
            let y = inner.top + (idx as f32) * stride - scroll_y;
            if y + row_h < inner.top - 10.0 || y > inner.bottom + 10.0 {
                continue;
            }
            let rr = rect(inner.left + 2.0, y, inner.right - inner.left - 4.0, row_h);
            let is_sel = idx == selected;
            let is_hov = self.active_modal.is_none() && hit(rr, self.mouse_x, self.mouse_y) && hit(inner, self.mouse_x, self.mouse_y);
            let is_active = !active_blake3.is_empty() && snap.blake3 == active_blake3;

            let bg = if is_sel {
                with_alpha(self.pal.surface_hi, 0.98 * ease)
            } else if is_active {
                rgba(0x13, 0x2A, 0x26, 0.88 * ease)
            } else if is_hov {
                with_alpha(self.pal.surface_hi, 0.72 * ease)
            } else {
                with_alpha(self.pal.surface, 0.65 * ease)
            };
            gfx.fill_rr(rr, 10.0, bg);
            if is_active && is_sel {
                gfx.fill_rr(rr, 10.0, with_alpha(COL_XBOX_A, 0.08 * ease));
            }
            let border_col = if is_sel {
                with_alpha(self.pal.accent_primary, 0.80 * ease)
            } else if is_active {
                with_alpha(COL_XBOX_A, 0.58 * ease)
            } else {
                rgba(0xFF, 0xFF, 0xFF, 0.06 * ease)
            };
            gfx.stroke_rr(rr, 10.0, border_col, if is_sel || is_active { 1.35 } else { 1.0 });

            if is_sel {
                let acc = gfx.linear_grad(rr.left, rr.top, rr.left, rr.bottom, &[
                    (0.0, self.pal.accent_primary),
                    (1.0, self.pal.accent_secondary),
                ]);
                unsafe {
                    gfx.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: rect(rr.left, rr.top + 6.0, 4.0, row_h - 12.0), radiusX: 2.0, radiusY: 2.0 },
                        &acc,
                    );
                }
            } else if is_active {
                gfx.fill_rr(
                    rect(rr.left, rr.top + 6.0, 4.0, row_h - 12.0),
                    2.0,
                    with_alpha(COL_XBOX_A, 0.95 * ease),
                );
            }
            if is_active && is_sel {
                gfx.fill_rr(
                    rect(rr.right - 4.0, rr.top + 6.0, 4.0, row_h - 12.0),
                    2.0,
                    with_alpha(COL_XBOX_A, 0.92 * ease),
                );
            }

            gfx.draw_text(
                &format!("#{:02}", idx + 1),
                &gfx.fmt_mono,
                rect(rr.left + 16.0, rr.top, 42.0, row_h),
                with_alpha(
                    if is_sel {
                        self.pal.accent_secondary
                    } else if is_active {
                        COL_XBOX_A
                    } else {
                        COL_TEXT_MUTED
                    },
                    ease,
                ),
            );
            gfx.draw_text(
                &format_local_time(snap.created_utc, &self.i18n),
                &gfx.fmt_body,
                rect(rr.left + 60.0, rr.top, 220.0, row_h),
                with_alpha(COL_TEXT, ease),
            );

            let is_this_pc = snap.pc_name.eq_ignore_ascii_case(&self.cfg.device_name);
            let pc_col = if is_this_pc { self.pal.accent_success } else { self.pal.accent_primary };
            let pc_w = (snap.pc_name.chars().count() as f32 * 7.5 + 22.0).clamp(74.0, 165.0);
            let pc_r = rect(rr.left + 282.0, rr.top + 13.0, pc_w, 24.0);
            gfx.fill_rr(pc_r, 12.0, with_alpha(pc_col, 0.16 * ease));
            gfx.stroke_rr(pc_r, 12.0, with_alpha(pc_col, 0.45 * ease), 1.0);
            gfx.draw_text_center(&snap.pc_name, &gfx.fmt_section, pc_r, with_alpha(pc_col, ease));

            if is_active {
                let active_w = (self.i18n.badge_active.chars().count() as f32 * 7.6 + 34.0).clamp(92.0, 148.0);
                let ar = rect(pc_r.right + 10.0, rr.top + 12.0, active_w, 26.0);
                gfx.fill_rr(ar, 13.0, with_alpha(COL_XBOX_A, 0.24 * ease));
                gfx.stroke_rr(ar, 13.0, with_alpha(COL_XBOX_A, 0.85 * ease), 1.25);
                let dot_x = ar.left + 13.0;
                let dot_y = (ar.top + ar.bottom) * 0.5;
                let glow_b = gfx.brush(with_alpha(COL_XBOX_A, 0.32 * ease));
                let dot_b = gfx.brush(with_alpha(COL_XBOX_A, ease));
                unsafe {
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: dot_x, Y: dot_y }, radiusX: 6.5, radiusY: 6.5 }, &glow_b);
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: dot_x, Y: dot_y }, radiusX: 3.5, radiusY: 3.5 }, &dot_b);
                }
                gfx.draw_text(
                    &self.i18n.badge_active,
                    &gfx.fmt_section,
                    rect(ar.left + 23.0, ar.top, active_w - 28.0, 26.0),
                    with_alpha(COL_XBOX_A, ease),
                );
            }

            let hash_short = &snap.blake3[..8.min(snap.blake3.len())];
            let meta_str = format!(
                "{} {} · {} · #{hash_short}",
                snap.file_count,
                self.i18n.files_word,
                format_bytes(snap.compressed_bytes.max(snap.uncompressed_bytes))
            );
            gfx.draw_text_right(
                &meta_str,
                &gfx.fmt_mono,
                rect(rr.right - 310.0, rr.top, 294.0, row_h),
                with_alpha(if is_sel { COL_TEXT } else { COL_TEXT_SUB }, ease),
            );
        }

        unsafe { gfx.rt.PopAxisAlignedClip(); }

        let total_h = (history.len() as f32) * stride;
        let view_h = inner.bottom - inner.top;
        if total_h > view_h {
            let track_x = list_r.right - 11.0;
            gfx.fill_rr(rect(track_x, inner.top, 4.0, view_h), 2.0, rgba(0xFF, 0xFF, 0xFF, 0.08));
            let thumb_h = (view_h * (view_h / total_h)).clamp(28.0, view_h);
            let max_scroll = (total_h - view_h).max(1.0);
            let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
            let thumb_y = inner.top + frac * (view_h - thumb_h);
            gfx.fill_rr(rect(track_x, thumb_y, 4.0, thumb_h), 2.0, with_alpha(self.pal.accent_primary, 0.85));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_profiles(
        &self,
        gfx: &GfxResources,
        items: &[ProfileSummary],
        selected: usize,
        scroll_y: f32,
        slide_y: f32,
        ease: f32,
    ) {
        let header_y = 252.0 + slide_y;
        gfx.draw_text(
            &self.i18n.profiles_header,
            &gfx.fmt_section,
            rect(38.0, header_y, 520.0, 24.0),
            with_alpha(self.pal.accent_secondary, ease),
        );
        gfx.draw_shield(WIN_W - 350.0, header_y + 12.0, 0.72, with_alpha(self.pal.accent_success, 0.85 * ease));
        gfx.draw_text_right(
            &self.i18n.profiles_backup_note,
            &gfx.fmt_small,
            rect(WIN_W - 340.0, header_y, 302.0, 24.0),
            with_alpha(COL_TEXT_SUB, ease),
        );

        let list_r = rect(36.0, 282.0 + slide_y, WIN_W - 72.0, 238.0);
        gfx.fill_rr(list_r, 14.0, with_alpha(self.pal.surface, 0.88 * ease));
        gfx.stroke_rr(list_r, 14.0, with_alpha(COL_BORDER, ease), 1.0);

        let inner = rect(list_r.left + 10.0, list_r.top + 8.0, list_r.right - list_r.left - 28.0, list_r.bottom - list_r.top - 16.0);
        unsafe {
            gfx.rt.PushAxisAlignedClip(&inner, windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }

        let row_h = 56.0;
        let stride = 62.0;

        for (idx, item) in items.iter().enumerate() {
            let y = inner.top + (idx as f32) * stride - scroll_y;
            if y + row_h < inner.top - 10.0 || y > inner.bottom + 10.0 {
                continue;
            }
            let rr = rect(inner.left + 2.0, y, inner.right - inner.left - 4.0, row_h);
            let is_sel = idx == selected;
            let is_hov = self.active_modal.is_none() && hit(rr, self.mouse_x, self.mouse_y) && hit(inner, self.mouse_x, self.mouse_y);
            let is_active = item.is_active;
            let prof_col = parse_hex_color(&item.entry.color, 1.0, self.pal.accent_success);

            let bg = if is_sel {
                with_alpha(self.pal.surface_hi, 0.98 * ease)
            } else if is_active {
                rgba(0x13, 0x2A, 0x26, 0.88 * ease)
            } else if is_hov {
                with_alpha(self.pal.surface_hi, 0.72 * ease)
            } else {
                with_alpha(self.pal.surface, 0.68 * ease)
            };
            gfx.fill_rr(rr, 10.0, bg);
            if is_active && is_sel {
                gfx.fill_rr(rr, 10.0, with_alpha(COL_XBOX_A, 0.08 * ease));
            }
            let border_col = if is_sel {
                with_alpha(self.pal.accent_primary, 0.82 * ease)
            } else if is_active {
                with_alpha(COL_XBOX_A, 0.60 * ease)
            } else {
                rgba(0xFF, 0xFF, 0xFF, 0.07 * ease)
            };
            gfx.stroke_rr(rr, 10.0, border_col, if is_sel || is_active { 1.35 } else { 1.0 });

            // Left color bar (profile color; focus gradient when selected)
            if is_sel {
                let acc = gfx.linear_grad(rr.left, rr.top, rr.left, rr.bottom, &[
                    (0.0, self.pal.accent_primary),
                    (1.0, self.pal.accent_secondary),
                ]);
                unsafe {
                    gfx.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: rect(rr.left, rr.top + 6.0, 4.0, row_h - 12.0), radiusX: 2.0, radiusY: 2.0 },
                        &acc,
                    );
                }
            } else {
                gfx.fill_rr(rect(rr.left, rr.top + 6.0, 4.0, row_h - 12.0), 2.0, with_alpha(prof_col, 0.92 * ease));
            }
            if is_active && is_sel {
                gfx.fill_rr(rect(rr.right - 4.0, rr.top + 6.0, 4.0, row_h - 12.0), 2.0, with_alpha(COL_XBOX_A, 0.92 * ease));
            }

            // Profile color dot
            let dot_x = rr.left + 26.0;
            let dot_y = rr.top + row_h * 0.5;
            let dg = gfx.brush(with_alpha(prof_col, 0.25 * ease));
            let db = gfx.brush(with_alpha(prof_col, ease));
            unsafe {
                gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: dot_x, Y: dot_y }, radiusX: 9.0, radiusY: 9.0 }, &dg);
                gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: dot_x, Y: dot_y }, radiusX: 5.0, radiusY: 5.0 }, &db);
            }

            let has_desc = !item.entry.description.is_empty();
            if has_desc {
                gfx.draw_text(&item.entry.name, &gfx.fmt_btn, rect(rr.left + 46.0, rr.top + 6.0, 320.0, 24.0), with_alpha(COL_TEXT, ease));
                gfx.draw_text(&item.entry.description, &gfx.fmt_small, rect(rr.left + 46.0, rr.top + 30.0, 340.0, 20.0), with_alpha(COL_TEXT_SUB, ease));
            } else {
                gfx.draw_text(&item.entry.name, &gfx.fmt_btn, rect(rr.left + 46.0, rr.top, 320.0, row_h), with_alpha(COL_TEXT, ease));
            }

            // Active badge or Cloud-Only badge
            if is_active {
                let aw = (self.i18n.badge_active.chars().count() as f32 * 7.6 + 34.0).clamp(92.0, 148.0);
                let ar = rect(rr.left + 392.0, rr.top + 15.0, aw, 26.0);
                gfx.fill_rr(ar, 13.0, with_alpha(COL_XBOX_A, 0.24 * ease));
                gfx.stroke_rr(ar, 13.0, with_alpha(COL_XBOX_A, 0.85 * ease), 1.25);
                let adx = ar.left + 13.0;
                let ady = (ar.top + ar.bottom) * 0.5;
                let agb = gfx.brush(with_alpha(COL_XBOX_A, 0.32 * ease));
                let adb = gfx.brush(with_alpha(COL_XBOX_A, ease));
                unsafe {
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: adx, Y: ady }, radiusX: 6.0, radiusY: 6.0 }, &agb);
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: adx, Y: ady }, radiusX: 3.3, radiusY: 3.3 }, &adb);
                }
                gfx.draw_text(&self.i18n.badge_active, &gfx.fmt_section, rect(ar.left + 23.0, ar.top, aw - 28.0, 26.0), with_alpha(COL_XBOX_A, ease));
            } else if !item.has_local && item.in_cloud {
                let cw = (self.i18n.profile_cloud_only.chars().count() as f32 * 7.4 + 24.0).clamp(112.0, 168.0);
                let cr = rect(rr.left + 392.0, rr.top + 15.0, cw, 26.0);
                gfx.fill_rr(cr, 13.0, with_alpha(COL_XBOX_X, 0.16 * ease));
                gfx.stroke_rr(cr, 13.0, with_alpha(COL_XBOX_X, 0.55 * ease), 1.0);
                gfx.draw_text_center(&self.i18n.profile_cloud_only, &gfx.fmt_section, cr, with_alpha(COL_XBOX_X, ease));
            }

            // Right side metadata
            let right_str = if item.has_local {
                let ts = if item.local_mtime > 0 {
                    format!(" · {}", format_local_time(item.local_mtime, &self.i18n))
                } else {
                    String::new()
                };
                format!("{} {} · {}{}", item.local_files, self.i18n.files_word, format_bytes(item.local_bytes), ts)
            } else if item.in_cloud {
                format!("id: {}", item.entry.id)
            } else {
                self.i18n.profile_empty_slot.clone()
            };
            gfx.draw_text_right(
                &right_str,
                &gfx.fmt_mono,
                rect(rr.right - 340.0, rr.top, 324.0, row_h),
                with_alpha(if is_sel { COL_TEXT } else { COL_TEXT_SUB }, ease),
            );
        }

        unsafe { gfx.rt.PopAxisAlignedClip(); }

        let total_h = (items.len() as f32) * stride;
        let view_h = inner.bottom - inner.top;
        if total_h > view_h {
            let track_x = list_r.right - 11.0;
            gfx.fill_rr(rect(track_x, inner.top, 4.0, view_h), 2.0, rgba(0xFF, 0xFF, 0xFF, 0.08));
            let thumb_h = (view_h * (view_h / total_h)).clamp(28.0, view_h);
            let max_scroll = (total_h - view_h).max(1.0);
            let frac = (scroll_y / max_scroll).clamp(0.0, 1.0);
            let thumb_y = inner.top + frac * (view_h - thumb_h);
            gfx.fill_rr(rect(track_x, thumb_y, 4.0, thumb_h), 2.0, with_alpha(self.pal.accent_primary, 0.85));
        }
    }

    fn render_conflict(
        &self,
        gfx: &GfxResources,
        local_stats: &SaveStats,
        cloud_latest: &SnapshotMeta,
        focus_cloud: bool,
        slide_y: f32,
        ease: f32,
    ) {
        let top_y = 256.0 + slide_y;
        gfx.draw_warning_icon(52.0, top_y + 18.0, 1.0, with_alpha(self.pal.accent_warning, ease));
        gfx.draw_text(&self.i18n.conflict_title, &gfx.fmt_title, rect(78.0, top_y, 720.0, 34.0), with_alpha(COL_TEXT, ease));
        gfx.draw_text(&self.i18n.conflict_sub, &gfx.fmt_small, rect(78.0, top_y + 34.0, 880.0, 20.0), with_alpha(COL_TEXT_SUB, ease));

        let card_y = top_y + 66.0;
        let card_h = 192.0;
        let card_w = (WIN_W - 72.0 - 20.0) * 0.5;
        let r_cloud = rect(36.0, card_y, card_w, card_h);
        let r_local = rect(36.0 + card_w + 20.0, card_y, card_w, card_h);

        let draw_side = |r: D2D_RECT_F, selected: bool, tag: &str, title: &str, time_s: String, origin: &str, files: usize, bytes: u64, hash: &str, accent: D2D1_COLOR_F| {
            let hov = hit(r, self.mouse_x, self.mouse_y) && self.active_modal.is_none();
            gfx.fill_rr(r, 14.0, if selected || hov { with_alpha(self.pal.surface_hi, 0.96 * ease) } else { with_alpha(self.pal.surface, 0.88 * ease) });
            gfx.stroke_rr(
                r,
                14.0,
                if selected { with_alpha(accent, 0.85 * ease) } else { rgba(0xFF, 0xFF, 0xFF, 0.10 * ease) },
                if selected { 2.0 } else { 1.0 },
            );
            let tag_r = rect(r.left + 20.0, r.top + 18.0, 180.0, 24.0);
            gfx.fill_rr(tag_r, 12.0, with_alpha(accent, 0.16 * ease));
            gfx.draw_text_center(tag, &gfx.fmt_section, tag_r, with_alpha(accent, ease));

            if selected {
                let sel_r = rect(r.right - 122.0, r.top + 18.0, 102.0, 24.0);
                gfx.fill_rr(sel_r, 12.0, with_alpha(COL_XBOX_A, 0.16 * ease));
                gfx.stroke_rr(sel_r, 12.0, with_alpha(COL_XBOX_A, 0.50 * ease), 1.0);
                gfx.draw_text_center(&self.i18n.conflict_selected, &gfx.fmt_section, sel_r, with_alpha(COL_XBOX_A, ease));
            }

            gfx.draw_text(title, &gfx.fmt_card_val, rect(r.left + 20.0, r.top + 54.0, card_w - 40.0, 28.0), with_alpha(COL_TEXT, ease));
            let line1 = Strings::fmt(&self.i18n.conflict_date_device, &[("time", &time_s), ("device", origin)]);
            gfx.draw_text(&line1, &gfx.fmt_body, rect(r.left + 20.0, r.top + 90.0, card_w - 40.0, 24.0), with_alpha(COL_TEXT_SUB, ease));
            gfx.draw_text(&format!("{files} {}  ·  {}", self.i18n.files_word, format_bytes(bytes)), &gfx.fmt_small, rect(r.left + 20.0, r.top + 120.0, card_w - 40.0, 22.0), with_alpha(COL_TEXT_SUB, ease));
            gfx.draw_text(&format!("BLAKE3 #{}", &hash[..8.min(hash.len())]), &gfx.fmt_mono, rect(r.left + 20.0, r.top + 148.0, card_w - 40.0, 22.0), with_alpha(COL_TEXT_MUTED, ease));
        };

        draw_side(
            r_cloud,
            focus_cloud,
            &self.i18n.conflict_cloud_tag,
            &self.i18n.conflict_cloud_title,
            format_local_time(cloud_latest.created_utc, &self.i18n),
            &cloud_latest.pc_name,
            cloud_latest.file_count,
            cloud_latest.uncompressed_bytes,
            &cloud_latest.blake3,
            self.pal.accent_primary,
        );
        draw_side(
            r_local,
            !focus_cloud,
            &self.i18n.conflict_local_tag,
            &self.i18n.conflict_local_title,
            format_local_time(local_stats.newest_mtime_utc, &self.i18n),
            &self.cfg.device_name,
            local_stats.file_count,
            local_stats.total_bytes,
            &local_stats.blake3,
            self.pal.accent_success,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn render_setup(
        &self,
        gfx: &GfxResources,
        local_stats: &SaveStats,
        error_note: Option<&str>,
        detected_json: Option<&str>,
        has_cached_app: bool,
        slide_y: f32,
        ease: f32,
    ) {
        let card = rect(36.0, 258.0 + slide_y, WIN_W - 72.0, 258.0);
        gfx.fill_rr(card, 16.0, with_alpha(self.pal.surface, 0.93 * ease));
        gfx.stroke_rr(card, 16.0, with_alpha(if detected_json.is_some() || has_cached_app { self.pal.accent_success } else { self.pal.accent_primary }, 0.50 * ease), 1.0);

        gfx.draw_shield(card.left + 44.0, card.top + 44.0, 1.5, with_alpha(self.pal.accent_success, ease));
        gfx.draw_text(&self.i18n.setup_title, &gfx.fmt_title, rect(card.left + 78.0, card.top + 22.0, 560.0, 36.0), with_alpha(COL_TEXT, ease));

        let (pill_txt, pill_col) = if let Some(fname) = detected_json {
            let short = if fname.len() > 26 { format!("✓ {}…json", &fname[..18]) } else { format!("✓ {fname}") };
            (short, self.pal.accent_success)
        } else if has_cached_app {
            (self.i18n.setup_pill_cached.clone(), self.pal.accent_success)
        } else {
            (self.i18n.setup_pill_waiting.clone(), self.pal.accent_warning)
        };
        let pw = (pill_txt.chars().count() as f32 * 6.9 + 26.0).clamp(180.0, 320.0);
        let pr = rect(card.right - 24.0 - pw, card.top + 26.0, pw, 26.0);
        gfx.fill_rr(pr, 13.0, with_alpha(pill_col, 0.14 * ease));
        gfx.stroke_rr(pr, 13.0, with_alpha(pill_col, 0.45 * ease), 1.0);
        gfx.draw_text_center(&pill_txt, &gfx.fmt_section, pr, with_alpha(pill_col, ease));

        let sub = Strings::fmt(
            &self.i18n.setup_found_local,
            &[("count", &local_stats.file_count.to_string()), ("size", &format_bytes(local_stats.total_bytes))],
        );
        gfx.draw_text(&sub, &gfx.fmt_small, rect(card.left + 78.0, card.top + 58.0, 760.0, 22.0), with_alpha(COL_TEXT_SUB, ease));

        let third_desc = if detected_json.is_some() {
            self.i18n.setup_row3_json_desc.as_str()
        } else if has_cached_app {
            self.i18n.setup_row3_cached_desc.as_str()
        } else {
            self.i18n.setup_row3_wait_desc.as_str()
        };
        let items = [
            (self.i18n.setup_row1_title.as_str(), self.i18n.setup_row1_desc.as_str(), self.pal.accent_success),
            (self.i18n.setup_row2_title.as_str(), self.i18n.setup_row2_desc.as_str(), self.pal.accent_primary),
            (
                if detected_json.is_some() || has_cached_app {
                    self.i18n.setup_row3_ready_title.as_str()
                } else {
                    self.i18n.setup_row3_auto_title.as_str()
                },
                third_desc,
                if detected_json.is_some() || has_cached_app { self.pal.accent_success } else { self.pal.accent_secondary },
            ),
        ];
        for (i, (k, desc, accent)) in items.iter().enumerate() {
            let y = card.top + 94.0 + i as f32 * 42.0;
            let row = rect(card.left + 26.0, y, card.right - card.left - 52.0, 34.0);
            gfx.fill_rr(row, 8.0, with_alpha(self.pal.surface_hi, 0.72 * ease));
            gfx.fill_rr(rect(row.left, row.top + 6.0, 3.5, 22.0), 1.75, with_alpha(*accent, ease));
            gfx.draw_text(k, &gfx.fmt_section, rect(row.left + 16.0, row.top, 204.0, 34.0), with_alpha(*accent, ease));
            gfx.draw_text(desc, &gfx.fmt_small, rect(row.left + 224.0, row.top, row.right - row.left - 238.0, 34.0), with_alpha(COL_TEXT_SUB, ease));
        }

        if let Some(err) = error_note {
            gfx.draw_text(err, &gfx.fmt_small, rect(card.left + 28.0, card.bottom - 28.0, card.right - card.left - 56.0, 22.0), with_alpha(self.pal.accent_danger, ease));
        }
    }

    fn render_error(&self, gfx: &GfxResources, title: &str, detail: &str, auth_expired: bool, is_post_upload: bool, slide_y: f32, ease: f32) {
        let card = rect(36.0, 266.0 + slide_y, WIN_W - 72.0, 240.0);
        let accent = if auth_expired { self.pal.accent_warning } else { self.pal.accent_danger };
        gfx.fill_rr(card, 16.0, with_alpha(self.pal.surface, 0.93 * ease));
        gfx.stroke_rr(card, 16.0, with_alpha(accent, 0.50 * ease), 1.2);

        gfx.draw_warning_icon(card.left + 48.0, card.top + 48.0, 1.35, with_alpha(accent, ease));
        gfx.draw_text(title, &gfx.fmt_title, rect(card.left + 86.0, card.top + 28.0, card.right - card.left - 110.0, 36.0), with_alpha(COL_TEXT, ease));

        let hint = if is_post_upload {
            &self.i18n.error_post_hint
        } else if auth_expired {
            &self.i18n.error_auth_hint
        } else {
            &self.i18n.error_offline_hint
        };
        gfx.draw_text(hint, &gfx.fmt_subtitle, rect(card.left + 86.0, card.top + 68.0, card.right - card.left - 110.0, 42.0), with_alpha(COL_TEXT_SUB, ease));

        let box_r = rect(card.left + 28.0, card.top + 126.0, card.right - card.left - 56.0, 86.0);
        gfx.fill_rr(box_r, 10.0, with_alpha(self.pal.bg, 0.92));
        gfx.stroke_rr(box_r, 10.0, rgba(0xFF, 0xFF, 0xFF, 0.08), 1.0);
        gfx.draw_text(detail, &gfx.fmt_mono_wrap, rect(box_r.left + 16.0, box_r.top + 12.0, box_r.right - box_r.left - 32.0, 62.0), with_alpha(COL_TEXT_SUB, ease));
    }

    fn render_upload_done(&self, gfx: &GfxResources, meta: &SnapshotMeta, slide_y: f32, ease: f32) {
        let card = rect(36.0, 276.0 + slide_y, WIN_W - 72.0, 210.0);
        gfx.fill_rr(card, 16.0, with_alpha(self.pal.surface, 0.94 * ease));
        gfx.stroke_rr(card, 16.0, with_alpha(self.pal.accent_success, 0.50 * ease), 1.2);

        let cx = card.left + 58.0;
        let cy = card.top + 105.0;
        let cb = gfx.brush(with_alpha(self.pal.accent_success, 0.16 * ease));
        unsafe {
            gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: cx, Y: cy }, radiusX: 28.0, radiusY: 28.0 }, &cb);
        }
        gfx.draw_arc(cx, cy, 28.0, 0.0, PI * 1.999, with_alpha(self.pal.accent_success, 0.85 * ease), 2.0);
        gfx.draw_checkmark(cx, cy, 1.35, with_alpha(self.pal.accent_success, ease));

        gfx.draw_text(&self.i18n.upload_done_title, &gfx.fmt_title, rect(card.left + 108.0, card.top + 64.0, 780.0, 36.0), with_alpha(COL_TEXT, ease));
        let sub = Strings::fmt(
            &self.i18n.upload_done_sub,
            &[
                ("time", &format_local_time(meta.created_utc, &self.i18n)),
                ("count", &meta.file_count.to_string()),
                ("size", &format_bytes(meta.compressed_bytes)),
                ("hash", &meta.blake3[..8.min(meta.blake3.len())]),
            ],
        );
        gfx.draw_text(&sub, &gfx.fmt_body, rect(card.left + 108.0, card.top + 110.0, 780.0, 28.0), with_alpha(COL_TEXT_SUB, ease));
    }

    fn render_confirm_modal(&mut self, gfx: &GfxResources) {
        let Some(modal_kind) = self.active_modal.clone().or_else(|| self.render_modal_cache.clone()) else {
            return;
        };
        let e = 1.0 - (1.0 - self.modal_anim).powi(3);
        let backdrop = gfx.brush(rgba(0x07, 0x04, 0x0F, 0.74 * e));
        unsafe { gfx.rt.FillRectangle(&rect(0.0, 0.0, WIN_W, WIN_H), &backdrop); }

        let (mw, mh) = match modal_kind {
            ConfirmModal::Exit => (480.0, 212.0),
            ConfirmModal::Restore { .. } => (536.0, 286.0),
            ConfirmModal::SwitchProfile { .. } => (536.0, 250.0),
            ConfirmModal::CreateProfileMenu { .. } => (528.0, 344.0),
            ConfirmModal::NameNewProfile { .. } | ConfirmModal::EditProfile { .. } => (528.0, 294.0),
            ConfirmModal::DeleteProfile { .. } => (504.0, 224.0),
        };
        let mx = (WIN_W - mw) * 0.5;
        let my = (WIN_H - mh) * 0.5 + (1.0 - e) * 16.0;
        let modal = rect(mx, my, mw, mh);
        self.modal_rect = modal;
        self.modal_delete_rect = rect(0.0, 0.0, 0.0, 0.0);

        let accent_top = match modal_kind {
            ConfirmModal::Exit => self.pal.accent_primary,
            ConfirmModal::Restore { .. } => self.pal.accent_warning,
            ConfirmModal::SwitchProfile { .. } => self.pal.accent_success,
            ConfirmModal::CreateProfileMenu { .. }
            | ConfirmModal::NameNewProfile { .. }
            | ConfirmModal::EditProfile { .. } => COL_XBOX_X,
            ConfirmModal::DeleteProfile { .. } => self.pal.accent_danger,
        };
        let halo = gfx.radial_grad(mx + mw * 0.5, my + mh * 0.5, mw * 0.65, mh * 0.85, &[
            (0.0, with_alpha(accent_top, 0.20 * e)),
            (1.0, rgba(0x00, 0x00, 0x00, 0.0)),
        ]);
        unsafe { gfx.rt.FillRectangle(&rect(mx - 60.0, my - 40.0, mw + 120.0, mh + 80.0), &halo); }

        gfx.fill_rr(modal, 18.0, with_alpha(self.pal.surface, 0.98 * e));
        gfx.stroke_rr(modal, 18.0, with_alpha(accent_top, 0.65 * e), 1.3);

        let top_bar = gfx.linear_grad(mx + 24.0, my, mx + mw - 24.0, my, &[
            (0.0, with_alpha(accent_top, 0.0)),
            (0.35, with_alpha(accent_top, 0.9 * e)),
            (0.65, with_alpha(self.pal.accent_secondary, 0.9 * e)),
            (1.0, with_alpha(self.pal.accent_secondary, 0.0)),
        ]);
        unsafe { gfx.rt.FillRectangle(&rect(mx + 24.0, my, mw - 48.0, 2.0), &top_bar); }

        let yes_label: String = match &modal_kind {
            ConfirmModal::Exit => {
                gfx.draw_warning_icon(mx + 44.0, my + 48.0, 1.15, with_alpha(self.pal.accent_secondary, e));
                gfx.draw_text(&self.i18n.modal_exit_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 100.0, 34.0), with_alpha(COL_TEXT, e));

                let sub = match &self.screen {
                    Screen::Busy { is_upload: true, .. } | Screen::Error { is_post_upload: true, .. } => {
                        self.i18n.modal_exit_upload.clone()
                    }
                    Screen::Busy { .. } => self.i18n.modal_exit_busy.clone(),
                    _ => Strings::fmt(&self.i18n.modal_exit_default, &[("title", &self.cfg.title)]),
                };
                gfx.draw_text(&sub, &gfx.fmt_subtitle, rect(mx + 30.0, my + 80.0, mw - 60.0, 48.0), with_alpha(COL_TEXT_SUB, e));
                self.i18n.modal_exit_yes.clone()
            }
            ConfirmModal::Restore { target, launch_after, .. } => {
                gfx.draw_shield(mx + 44.0, my + 47.0, 1.15, with_alpha(self.pal.accent_warning, e));
                gfx.draw_text(&self.i18n.modal_restore_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));

                let info_r = rect(mx + 30.0, my + 78.0, mw - 60.0, 66.0);
                gfx.fill_rr(info_r, 12.0, with_alpha(self.pal.bg, 0.86 * e));
                gfx.stroke_rr(info_r, 12.0, rgba(0xFF, 0xFF, 0xFF, 0.12 * e), 1.0);

                let time_s = format_local_time(target.created_utc, &self.i18n);
                gfx.draw_text(&time_s, &gfx.fmt_btn, rect(info_r.left + 16.0, info_r.top + 10.0, 260.0, 24.0), with_alpha(COL_TEXT, e));

                let is_this_pc = target.pc_name.eq_ignore_ascii_case(&self.cfg.device_name);
                let pc_col = if is_this_pc { self.pal.accent_success } else { self.pal.accent_primary };
                let pc_w = (target.pc_name.chars().count() as f32 * 7.5 + 22.0).clamp(74.0, 165.0);
                let pc_r = rect(info_r.right - pc_w - 14.0, info_r.top + 10.0, pc_w, 22.0);
                gfx.fill_rr(pc_r, 11.0, with_alpha(pc_col, 0.18 * e));
                gfx.stroke_rr(pc_r, 11.0, with_alpha(pc_col, 0.50 * e), 1.0);
                gfx.draw_text_center(&target.pc_name, &gfx.fmt_section, pc_r, with_alpha(pc_col, e));

                let hash_short = &target.blake3[..8.min(target.blake3.len())];
                let detail = format!(
                    "{} {}  ·  {}  ·  #{hash_short}",
                    target.file_count,
                    self.i18n.files_word,
                    format_bytes(target.compressed_bytes.max(target.uncompressed_bytes))
                );
                gfx.draw_text(&detail, &gfx.fmt_mono, rect(info_r.left + 16.0, info_r.top + 38.0, info_r.right - info_r.left - 32.0, 20.0), with_alpha(COL_TEXT_SUB, e));

                gfx.draw_text(&self.i18n.modal_restore_note, &gfx.fmt_subtitle, rect(mx + 30.0, my + 156.0, mw - 60.0, 44.0), with_alpha(COL_TEXT_SUB, e));

                if *launch_after {
                    self.i18n.modal_restore_yes_launch.clone()
                } else {
                    self.i18n.modal_restore_yes_only.clone()
                }
            }
            ConfirmModal::SwitchProfile { target } => {
                let target_col = parse_hex_color(&target.color, 1.0, self.pal.accent_success);
                gfx.draw_shield(mx + 44.0, my + 47.0, 1.15, with_alpha(target_col, e));
                gfx.draw_text(&self.i18n.modal_switch_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));

                let badge_r = rect(mx + 30.0, my + 78.0, mw - 60.0, 42.0);
                gfx.fill_rr(badge_r, 11.0, with_alpha(self.pal.bg, 0.86 * e));
                gfx.stroke_rr(badge_r, 11.0, with_alpha(target_col, 0.45 * e), 1.0);
                let flow = format!("{}   →   {}", self.cfg.active_profile_name, target.name);
                gfx.draw_text_center(&flow, &gfx.fmt_btn, badge_r, with_alpha(COL_TEXT, e));

                let note = Strings::fmt(
                    &self.i18n.modal_switch_note,
                    &[("from", &self.cfg.active_profile_name), ("to", &target.name)],
                );
                gfx.draw_text(&note, &gfx.fmt_subtitle, rect(mx + 30.0, my + 132.0, mw - 60.0, 48.0), with_alpha(COL_TEXT_SUB, e));
                self.i18n.modal_switch_yes.clone()
            }
            ConfirmModal::CreateProfileMenu { focus } => {
                gfx.draw_shield(mx + 44.0, my + 47.0, 1.15, with_alpha(COL_XBOX_X, e));
                gfx.draw_text(&self.i18n.modal_create_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));
                gfx.draw_text(&self.i18n.modal_create_sub, &gfx.fmt_small, rect(mx + 30.0, my + 72.0, mw - 60.0, 26.0), with_alpha(COL_TEXT_SUB, e));

                let opts = [
                    (&self.i18n.modal_create_zip, self.pal.accent_primary),
                    (&self.i18n.modal_create_folder, self.pal.accent_secondary),
                    (&self.i18n.modal_create_empty, self.pal.accent_success),
                ];
                for (i, (label, col)) in opts.iter().enumerate() {
                    let opt_r = rect(mx + 30.0, my + 108.0 + (i as f32) * 52.0, mw - 60.0, 44.0);
                    self.modal_option_rects[i] = opt_r;
                    let sel = *focus == i;
                    let hov = hit(opt_r, self.mouse_x, self.mouse_y);
                    gfx.fill_rr(opt_r, 10.0, with_alpha(self.pal.surface_hi, if sel || hov { 0.98 * e } else { 0.65 * e }));
                    gfx.stroke_rr(opt_r, 10.0, if sel { with_alpha(*col, 0.85 * e) } else { rgba(0xFF, 0xFF, 0xFF, 0.10 * e) }, if sel { 1.4 } else { 1.0 });
                    gfx.fill_rr(rect(opt_r.left, opt_r.top + 8.0, 4.0, 28.0), 2.0, with_alpha(*col, if sel { e } else { 0.45 * e }));
                    gfx.draw_text(label, &gfx.fmt_btn, rect(opt_r.left + 18.0, opt_r.top, opt_r.right - opt_r.left - 32.0, 44.0), with_alpha(COL_TEXT, e));
                }
                self.i18n.btn_use_profile.clone()
            }
            ConfirmModal::NameNewProfile { name, color_idx, .. } => {
                let col = parse_hex_color(DEFAULT_PROFILE_COLORS[*color_idx % DEFAULT_PROFILE_COLORS.len()], 1.0, self.pal.accent_success);
                gfx.draw_shield(mx + 44.0, my + 47.0, 1.15, with_alpha(col, e));
                gfx.draw_text(&self.i18n.modal_name_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));
                gfx.draw_text(&self.i18n.modal_name_hint, &gfx.fmt_small, rect(mx + 30.0, my + 74.0, mw - 60.0, 22.0), with_alpha(COL_TEXT_SUB, e));

                let input_r = rect(mx + 30.0, my + 104.0, mw - 60.0, 46.0);
                gfx.fill_rr(input_r, 10.0, with_alpha(self.pal.bg, 0.92 * e));
                gfx.stroke_rr(input_r, 10.0, with_alpha(col, 0.78 * e), 1.4);
                let caret = if ((self.time * 2.2) as i32) % 2 == 0 { "│" } else { "" };
                let shown = format!("{name}{caret}");
                gfx.draw_text(&shown, &gfx.fmt_btn, rect(input_r.left + 16.0, input_r.top, input_r.right - input_r.left - 32.0, 46.0), with_alpha(COL_TEXT, e));

                // 5 color swatches
                let cy = my + 178.0;
                for (i, hex) in DEFAULT_PROFILE_COLORS.iter().enumerate() {
                    let cx = mx + 52.0 + (i as f32) * 44.0;
                    let sw_col = parse_hex_color(hex, 1.0, self.pal.accent_success);
                    let sw_r = rect(cx - 15.0, cy - 15.0, 30.0, 30.0);
                    self.modal_color_rects[i] = sw_r;
                    let sb = gfx.brush(with_alpha(sw_col, e));
                    unsafe {
                        gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: cx, Y: cy }, radiusX: 11.0, radiusY: 11.0 }, &sb);
                    }
                    if *color_idx == i {
                        gfx.draw_arc(cx, cy, 15.0, 0.0, PI * 1.999, with_alpha(COL_TEXT, e), 1.8);
                    }
                }
                self.i18n.modal_name_yes.clone()
            }
            ConfirmModal::EditProfile { name, color_idx, can_delete, .. } => {
                let col = parse_hex_color(DEFAULT_PROFILE_COLORS[*color_idx % DEFAULT_PROFILE_COLORS.len()], 1.0, self.pal.accent_success);
                gfx.draw_shield(mx + 44.0, my + 47.0, 1.15, with_alpha(col, e));
                gfx.draw_text(&self.i18n.modal_edit_title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));
                gfx.draw_text(&self.i18n.modal_name_hint, &gfx.fmt_small, rect(mx + 30.0, my + 74.0, mw - 60.0, 22.0), with_alpha(COL_TEXT_SUB, e));

                let input_r = rect(mx + 30.0, my + 104.0, mw - 60.0, 46.0);
                gfx.fill_rr(input_r, 10.0, with_alpha(self.pal.bg, 0.92 * e));
                gfx.stroke_rr(input_r, 10.0, with_alpha(col, 0.78 * e), 1.4);
                let caret = if ((self.time * 2.2) as i32) % 2 == 0 { "│" } else { "" };
                let shown = format!("{name}{caret}");
                gfx.draw_text(&shown, &gfx.fmt_btn, rect(input_r.left + 16.0, input_r.top, input_r.right - input_r.left - 32.0, 46.0), with_alpha(COL_TEXT, e));

                // 5 color swatches
                let cy = my + 178.0;
                for (i, hex) in DEFAULT_PROFILE_COLORS.iter().enumerate() {
                    let cx = mx + 52.0 + (i as f32) * 44.0;
                    let sw_col = parse_hex_color(hex, 1.0, self.pal.accent_success);
                    let sw_r = rect(cx - 15.0, cy - 15.0, 30.0, 30.0);
                    self.modal_color_rects[i] = sw_r;
                    let sb = gfx.brush(with_alpha(sw_col, e));
                    unsafe {
                        gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: cx, Y: cy }, radiusX: 11.0, radiusY: 11.0 }, &sb);
                    }
                    if *color_idx == i {
                        gfx.draw_arc(cx, cy, 15.0, 0.0, PI * 1.999, with_alpha(COL_TEXT, e), 1.8);
                    }
                }

                // Subtle danger pill for deleting non-active custom profiles
                if *can_delete {
                    let dw = (self.i18n.btn_delete_profile.chars().count() as f32 * 7.6 + 28.0).clamp(132.0, 196.0);
                    let dr = rect(mx + mw - 30.0 - dw, cy - 15.0, dw, 30.0);
                    self.modal_delete_rect = dr;
                    let hov = hit(dr, self.mouse_x, self.mouse_y);
                    gfx.fill_rr(dr, 9.0, with_alpha(self.pal.accent_danger, if hov { 0.28 * e } else { 0.14 * e }));
                    gfx.stroke_rr(dr, 9.0, with_alpha(self.pal.accent_danger, if hov { 0.85 * e } else { 0.48 * e }), 1.1);
                    gfx.draw_text_center(&self.i18n.btn_delete_profile, &gfx.fmt_small, dr, with_alpha(self.pal.accent_danger, e));
                }

                self.i18n.modal_edit_yes.clone()
            }
            ConfirmModal::DeleteProfile { target } => {
                gfx.draw_warning_icon(mx + 44.0, my + 48.0, 1.15, with_alpha(self.pal.accent_danger, e));
                let title = Strings::fmt(&self.i18n.modal_delete_title, &[("name", &target.name)]);
                gfx.draw_text(&title, &gfx.fmt_title, rect(mx + 76.0, my + 30.0, mw - 104.0, 34.0), with_alpha(COL_TEXT, e));
                gfx.draw_text(&self.i18n.modal_delete_note, &gfx.fmt_subtitle, rect(mx + 30.0, my + 82.0, mw - 60.0, 56.0), with_alpha(COL_TEXT_SUB, e));
                self.i18n.modal_delete_yes.clone()
            }
        };

        let btn_h = 44.0;
        let btn_y = my + mh - btn_h - 22.0;
        let btn_w = (mw - 60.0 - 14.0) * 0.5;
        let r_cancel = rect(mx + 30.0, btn_y, btn_w, btn_h);
        let r_yes = rect(mx + 30.0 + btn_w + 14.0, btn_y, btn_w, btn_h);
        self.confirm_cancel_rect = r_cancel;
        self.confirm_yes_rect = r_yes;

        let draw_modal_btn = |r: D2D_RECT_F, primary: bool, gp: &str, gp_col: D2D1_COLOR_F, kb: &str, label: &str| {
            let hov = hit(r, self.mouse_x, self.mouse_y);
            if primary {
                let g = gfx.linear_grad(r.left, r.top, r.right, r.bottom, &[
                    (0.0, with_alpha(self.pal.accent_primary, e)),
                    (1.0, with_alpha(self.pal.accent_secondary, e)),
                ]);
                unsafe {
                    gfx.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 11.0, radiusY: 11.0 }, &g);
                }
                if hov {
                    gfx.stroke_rr(r, 11.0, rgba(0xFF, 0xFF, 0xFF, 0.45 * e), 1.3);
                }
            } else {
                gfx.fill_rr(r, 11.0, with_alpha(self.pal.surface_hi, if hov { 0.98 * e } else { 0.86 * e }));
                gfx.stroke_rr(r, 11.0, if hov { with_alpha(self.pal.accent_primary, 0.75 * e) } else { rgba(0xFF, 0xFF, 0xFF, 0.16 * e) }, 1.1);
            }
            let mid_y = (r.top + r.bottom) * 0.5;
            let text_left = if self.input_mode == InputMode::Gamepad {
                let gx = r.left + 24.0;
                let gb = gfx.brush(if primary { with_alpha(self.pal.bg, 0.35 * e) } else { with_alpha(gp_col, 0.18 * e) });
                unsafe {
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: gx, Y: mid_y }, radiusX: 11.0, radiusY: 11.0 }, &gb);
                }
                gfx.draw_arc(gx, mid_y, 11.0, 0.0, PI * 1.999, if primary { rgba(0xFF, 0xFF, 0xFF, 0.85 * e) } else { with_alpha(gp_col, e) }, 1.4);
                gfx.draw_text(gp, &gfx.fmt_glyph, rect(gx - 11.0, mid_y - 11.0, 22.0, 22.0), if primary { with_alpha(COL_TEXT, e) } else { with_alpha(gp_col, e) });
                r.left + 42.0
            } else {
                let kw = (kb.len() as f32) * 7.2 + 14.0;
                let kr = rect(r.left + 12.0, mid_y - 11.0, kw, 22.0);
                gfx.fill_rr(kr, 6.0, if primary { with_alpha(self.pal.bg, 0.32 * e) } else { rgba(0xFF, 0xFF, 0xFF, 0.09 * e) });
                gfx.stroke_rr(kr, 6.0, rgba(0xFF, 0xFF, 0xFF, 0.22 * e), 1.0);
                gfx.draw_text(kb, &gfx.fmt_glyph, kr, with_alpha(COL_TEXT, e));
                kr.right + 8.0
            };
            gfx.draw_text(label, &gfx.fmt_btn, rect(text_left, r.top, r.right - text_left - 12.0, btn_h), with_alpha(COL_TEXT, e));
        };

        draw_modal_btn(r_cancel, false, "B", COL_XBOX_B, "ESC", &self.i18n.btn_cancel);
        draw_modal_btn(r_yes, true, "A", COL_XBOX_A, "ENTER", &yes_label);
    }

    fn render_dock(&self, gfx: &GfxResources) {
        let dock_r = rect(0.0, DOCK_Y, WIN_W, WIN_H - DOCK_Y);
        let bg = gfx.brush(self.pal.dock);
        unsafe {
            gfx.rt.FillRectangle(&dock_r, &bg);
            let line = gfx.brush(rgba(0xFF, 0xFF, 0xFF, 0.09));
            gfx.rt.FillRectangle(&rect(0.0, DOCK_Y, WIN_W, 1.0), &line);
        }

        let hint: &str = match &self.screen {
            Screen::Timeline { .. } => {
                if self.input_mode == InputMode::Gamepad {
                    &self.i18n.dock_hint_timeline_gp
                } else {
                    &self.i18n.dock_hint_timeline_kb
                }
            }
            Screen::Profiles { .. } => {
                if self.input_mode == InputMode::Gamepad {
                    &self.i18n.dock_hint_profiles_gp
                } else {
                    &self.i18n.dock_hint_profiles_kb
                }
            }
            Screen::Conflict { .. } => &self.i18n.dock_hint_conflict,
            _ => {
                if self.input_mode == InputMode::Gamepad {
                    &self.i18n.dock_hint_gp
                } else {
                    &self.i18n.dock_hint_kb
                }
            }
        };
        let first_btn_x = self.buttons.iter().map(|b| b.rect.left).fold(WIN_W - 34.0, f32::min);
        let hint_w = (first_btn_x - 36.0 - 16.0).max(0.0);
        if hint_w > 60.0 {
            gfx.draw_text(hint, &gfx.fmt_small, rect(36.0, DOCK_Y, hint_w, WIN_H - DOCK_Y), COL_TEXT_MUTED);
        }

        for b in &self.buttons {
            let hov = hit(b.rect, self.mouse_x, self.mouse_y) && self.active_modal.is_none();
            match b.style {
                BtnStyle::Primary => {
                    let g = gfx.linear_grad(b.rect.left, b.rect.top, b.rect.right, b.rect.bottom, &[
                        (0.0, self.pal.accent_primary),
                        (1.0, self.pal.accent_secondary),
                    ]);
                    unsafe {
                        gfx.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: b.rect, radiusX: 11.0, radiusY: 11.0 }, &g);
                    }
                    if hov {
                        gfx.stroke_rr(b.rect, 11.0, rgba(0xFF, 0xFF, 0xFF, 0.45), 1.3);
                    }
                }
                BtnStyle::Secondary => {
                    gfx.fill_rr(b.rect, 11.0, with_alpha(self.pal.surface_hi, if hov { 0.98 } else { 0.85 }));
                    gfx.stroke_rr(b.rect, 11.0, if hov { with_alpha(self.pal.accent_primary, 0.75) } else { rgba(0xFF, 0xFF, 0xFF, 0.14) }, 1.1);
                }
                BtnStyle::Ghost => {
                    gfx.fill_rr(b.rect, 11.0, if hov { with_alpha(self.pal.surface_hi, 0.9) } else { rgba(0xFF, 0xFF, 0xFF, 0.03) });
                    gfx.stroke_rr(b.rect, 11.0, if hov { with_alpha(self.pal.accent_danger, 0.55) } else { rgba(0xFF, 0xFF, 0xFF, 0.10) }, 1.0);
                }
            }

            let mid_y = (b.rect.top + b.rect.bottom) * 0.5;
            let text_left = if self.input_mode == InputMode::Gamepad {
                let gx = b.rect.left + 21.0;
                let bg_col = if b.style == BtnStyle::Primary {
                    with_alpha(self.pal.bg, 0.35)
                } else {
                    with_alpha(b.gamepad_col, 0.18)
                };
                let gb = gfx.brush(bg_col);
                unsafe {
                    gfx.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { X: gx, Y: mid_y }, radiusX: 11.0, radiusY: 11.0 }, &gb);
                }
                gfx.draw_arc(gx, mid_y, 11.0, 0.0, PI * 1.999, if b.style == BtnStyle::Primary { rgba(0xFF, 0xFF, 0xFF, 0.85) } else { b.gamepad_col }, 1.4);
                gfx.draw_text(b.gamepad_key, &gfx.fmt_glyph, rect(gx - 11.0, mid_y - 11.0, 22.0, 22.0), if b.style == BtnStyle::Primary { COL_TEXT } else { b.gamepad_col });
                b.rect.left + 38.0
            } else {
                let kw = (b.kb_key.len() as f32) * 7.2 + 14.0;
                let kr = rect(b.rect.left + 11.0, mid_y - 11.0, kw, 22.0);
                gfx.fill_rr(kr, 6.0, if b.style == BtnStyle::Primary { with_alpha(self.pal.bg, 0.32) } else { rgba(0xFF, 0xFF, 0xFF, 0.09) });
                gfx.stroke_rr(kr, 6.0, rgba(0xFF, 0xFF, 0xFF, 0.22), 1.0);
                gfx.draw_text(b.kb_key, &gfx.fmt_glyph, kr, COL_TEXT);
                kr.right + 8.0
            };

            let label_r = rect(text_left, b.rect.top, b.rect.right - text_left - 12.0, b.rect.bottom - b.rect.top);
            gfx.draw_text(&b.label, &gfx.fmt_btn, label_r, if b.style == BtnStyle::Ghost && !hov { COL_TEXT_SUB } else { COL_TEXT });
        }
    }
}

fn ensure_visible(selected: usize, scroll_target: &mut f32) {
    ensure_visible_stride(selected, scroll_target, 56.0, 50.0);
}

fn ensure_visible_stride(selected: usize, scroll_target: &mut f32, stride: f32, row_h: f32) {
    let view_h = 222.0;
    let item_top = (selected as f32) * stride;
    let item_bot = item_top + row_h;
    if item_top < *scroll_target {
        *scroll_target = item_top;
    } else if item_bot > *scroll_target + view_h {
        *scroll_target = item_bot - view_h;
    }
}

fn run_window_loop(mut app: UiApp, post_history: &[SnapshotMeta]) -> Result<LauncherResult, String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let (hwnd, px_w, px_h, dpi) = create_window(&app.cfg)?;
    app.hwnd = Some(hwnd);
    let gfx = GfxResources::new(hwnd, px_w, px_h, dpi, &app.cfg.theme)?;
    let mut gamepad = GamepadPoller::new();
    let mut last_tick = Instant::now();
    let mut msg = MSG::default();

    WIN_EVENTS.with(|q| q.borrow_mut().clear());

    let final_result = loop {
        unsafe {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let events: Vec<WinEvent> = WIN_EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()));
        for ev in events {
            match ev {
                WinEvent::Close => app.request_exit(),
                WinEvent::Char(ch) => {
                    if let Some(ConfirmModal::NameNewProfile { name, .. } | ConfirmModal::EditProfile { name, .. }) = &mut app.active_modal {
                        if ch == '\u{8}' {
                            name.pop();
                        } else if !ch.is_control() && name.chars().count() < 28 {
                            name.push(ch);
                        }
                    }
                }
                WinEvent::KeyDown(vk) => {
                    app.input_mode = InputMode::KeyboardMouse;
                    let typing_name = matches!(
                        app.active_modal,
                        Some(ConfirmModal::NameNewProfile { .. } | ConfirmModal::EditProfile { .. })
                    );
                    if typing_name && VIRTUAL_KEY(vk as u16) == VK_DELETE {
                        if let Some(ConfirmModal::EditProfile { target, can_delete: true, .. }) = app.active_modal.clone() {
                            app.open_modal(ConfirmModal::DeleteProfile { target });
                        }
                        continue;
                    }
                    let act = if typing_name {
                        match VIRTUAL_KEY(vk as u16) {
                            VK_RETURN => Some(UiAction::Confirm),
                            VK_ESCAPE => Some(UiAction::Back),
                            VK_LEFT => Some(UiAction::Left),
                            VK_RIGHT => Some(UiAction::Right),
                            _ => None,
                        }
                    } else {
                        match VIRTUAL_KEY(vk as u16) {
                            VK_RETURN | VK_SPACE => Some(UiAction::Confirm),
                            VK_ESCAPE => Some(UiAction::Back),
                            VK_Y | VK_R => Some(UiAction::Timeline),
                            VK_X => Some(UiAction::AltPrimary),
                            VK_UP => Some(UiAction::Up),
                            VK_DOWN => Some(UiAction::Down),
                            VK_LEFT => Some(UiAction::Left),
                            VK_RIGHT => Some(UiAction::Right),
                            VK_PRIOR => Some(UiAction::PageUp),
                            VK_NEXT => Some(UiAction::PageDown),
                            _ => None,
                        }
                    };
                    if let Some(a) = act {
                        app.handle_action(a, post_history);
                    }
                }
                WinEvent::MouseMove(x, y) => {
                    if (x - app.mouse_x).abs() > 3.0 || (y - app.mouse_y).abs() > 3.0 {
                        app.mouse_x = x;
                        app.mouse_y = y;
                        app.input_mode = InputMode::KeyboardMouse;
                    }
                    let over_interactive = if let Some(ref modal) = app.active_modal {
                        hit(app.confirm_cancel_rect, x, y)
                            || hit(app.confirm_yes_rect, x, y)
                            || (matches!(modal, ConfirmModal::CreateProfileMenu { .. })
                                && app.modal_option_rects.iter().any(|r| hit(*r, x, y)))
                            || (matches!(modal, ConfirmModal::NameNewProfile { .. } | ConfirmModal::EditProfile { .. })
                                && (app.modal_color_rects.iter().any(|r| hit(*r, x, y))
                                    || hit(app.modal_delete_rect, x, y)))
                    } else {
                        hit(rect(WIN_W - 48.0, 18.0, 30.0, 30.0), x, y)
                            || app.buttons.iter().any(|b| hit(b.rect, x, y))
                            || matches!(app.screen, Screen::Timeline { .. } | Screen::Profiles { .. })
                                && hit(rect(46.0, 290.0, WIN_W - 100.0, 222.0), x, y)
                            || matches!(app.screen, Screen::Conflict { .. }) && hit(rect(36.0, 322.0, WIN_W - 72.0, 192.0), x, y)
                    };
                    unsafe {
                        if let Ok(cur) = LoadCursorW(None, if over_interactive { IDC_HAND } else { IDC_ARROW }) {
                            SetCursor(Some(cur));
                        }
                    }
                }
                WinEvent::MouseDown(x, y) => {
                    app.mouse_x = x;
                    app.mouse_y = y;
                    app.input_mode = InputMode::KeyboardMouse;

                    if app.active_modal.is_some() {
                        if matches!(app.active_modal, Some(ConfirmModal::CreateProfileMenu { .. })) {
                            if let Some(idx) = app.modal_option_rects.iter().position(|r| hit(*r, x, y)) {
                                app.trigger_create_choice(idx);
                                continue;
                            }
                        }
                        if let Some(ConfirmModal::NameNewProfile { color_idx, .. } | ConfirmModal::EditProfile { color_idx, .. }) = &mut app.active_modal {
                            if let Some(idx) = app.modal_color_rects.iter().position(|r| hit(*r, x, y)) {
                                *color_idx = idx;
                                continue;
                            }
                        }
                        if let Some(ConfirmModal::EditProfile { target, can_delete: true, .. }) = app.active_modal.clone() {
                            if hit(app.modal_delete_rect, x, y) {
                                app.open_modal(ConfirmModal::DeleteProfile { target });
                                continue;
                            }
                        }
                        if hit(app.confirm_yes_rect, x, y) {
                            app.execute_active_modal();
                        } else if hit(app.confirm_cancel_rect, x, y) || !hit(app.modal_rect, x, y) {
                            app.active_modal = None;
                        }
                        continue;
                    }

                    if let Screen::Ready { countdown_paused, .. } = &mut app.screen {
                        *countdown_paused = true;
                    }

                    if hit(rect(WIN_W - 48.0, 18.0, 30.0, 30.0), x, y) {
                        app.request_exit();
                        continue;
                    }
                    if let Some(act) = app.buttons.iter().find(|b| hit(b.rect, x, y)).map(|b| b.action) {
                        app.handle_button(act, post_history);
                        continue;
                    }
                    if let Screen::Timeline { history, selected, scroll_y, .. } = &mut app.screen {
                        let inner = rect(46.0, 290.0, WIN_W - 100.0, 222.0);
                        if hit(inner, x, y) {
                            let idx = (((y - inner.top) + *scroll_y) / 56.0) as usize;
                            if idx < history.len() {
                                *selected = idx;
                            }
                        }
                    }
                    if let Screen::Profiles { items, selected, scroll_y, .. } = &mut app.screen {
                        let inner = rect(46.0, 290.0, WIN_W - 100.0, 222.0);
                        if hit(inner, x, y) {
                            let idx = (((y - inner.top) + *scroll_y) / 62.0) as usize;
                            if idx < items.len() {
                                *selected = idx;
                            }
                        }
                    }
                    if let Screen::Conflict { focus_cloud, .. } = &mut app.screen {
                        let card_w = (WIN_W - 72.0 - 20.0) * 0.5;
                        if hit(rect(36.0, 322.0, card_w, 192.0), x, y) {
                            *focus_cloud = true;
                        } else if hit(rect(36.0 + card_w + 20.0, 322.0, card_w, 192.0), x, y) {
                            *focus_cloud = false;
                        }
                    }
                }
                WinEvent::MouseDblClick(x, y) => {
                    if app.active_modal.is_some() {
                        continue;
                    }
                    if let Screen::Timeline { history, selected, scroll_y, .. } = &mut app.screen {
                        let inner = rect(46.0, 290.0, WIN_W - 100.0, 222.0);
                        if hit(inner, x, y) {
                            let idx = (((y - inner.top) + *scroll_y) / 56.0) as usize;
                            if idx < history.len() {
                                *selected = idx;
                                app.handle_button(BtnAction::RestoreAndLaunch, post_history);
                            }
                        }
                    } else if let Screen::Profiles { items, selected, scroll_y, .. } = &mut app.screen {
                        let inner = rect(46.0, 290.0, WIN_W - 100.0, 222.0);
                        if hit(inner, x, y) {
                            let idx = (((y - inner.top) + *scroll_y) / 62.0) as usize;
                            if idx < items.len() {
                                *selected = idx;
                                app.handle_button(BtnAction::SelectProfile, post_history);
                            }
                        }
                    } else if let Screen::Conflict { focus_cloud, .. } = &mut app.screen {
                        let card_w = (WIN_W - 72.0 - 20.0) * 0.5;
                        if hit(rect(36.0, 322.0, card_w, 192.0), x, y) {
                            *focus_cloud = true;
                            app.handle_button(BtnAction::UseCloud, post_history);
                        } else if hit(rect(36.0 + card_w + 20.0, 322.0, card_w, 192.0), x, y) {
                            *focus_cloud = false;
                            app.handle_button(BtnAction::UseLocal, post_history);
                        }
                    }
                }
                WinEvent::MouseWheel(delta) => {
                    if app.active_modal.is_some() {
                        continue;
                    }
                    if let Screen::Timeline { history, scroll_target, .. } = &mut app.screen {
                        let max_scroll = ((history.len() as f32) * 56.0 - 222.0).max(0.0);
                        let step = -(delta as f32 / 120.0) * 56.0;
                        *scroll_target = (*scroll_target + step).clamp(0.0, max_scroll);
                    } else if let Screen::Profiles { items, scroll_target, .. } = &mut app.screen {
                        let max_scroll = ((items.len() as f32) * 62.0 - 222.0).max(0.0);
                        let step = -(delta as f32 / 120.0) * 62.0;
                        *scroll_target = (*scroll_target + step).clamp(0.0, max_scroll);
                    }
                }
            }
        }

        let gp_actions = gamepad.poll();
        if !gp_actions.is_empty() {
            app.input_mode = InputMode::Gamepad;
            for a in gp_actions {
                app.handle_action(a, post_history);
            }
        } else if gamepad.any_connected && app.time < 0.2 {
            app.input_mode = InputMode::Gamepad;
        }

        app.poll_worker();

        if app.request_foreground {
            app.request_foreground = false;
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            }
        }

        let now = Instant::now();
        let dt = (now.duration_since(last_tick).as_secs_f32()).clamp(0.001, 0.05);
        last_tick = now;

        let is_foreground = unsafe { GetForegroundWindow() == hwnd };
        let done = app.update(dt, is_foreground);
        unsafe {
            let alpha = (app.window_alpha * 255.0).round() as u8;
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA);
        }
        app.render(&gfx);

        if done {
            break app.closing_result.unwrap_or(LauncherResult::Exit);
        }

        let sleep_ms = match app.screen {
            Screen::Setup { .. } | Screen::Error { .. } if app.screen_anim >= 1.0 && app.window_alpha >= 0.99 && app.active_modal.is_none() => 32,
            _ => 14,
        };
        std::thread::sleep(Duration::from_millis(sleep_ms));
    };

    drop(gfx);
    unsafe {
        let _ = DestroyWindow(hwnd);
        CoUninitialize();
    }
    Ok(final_result)
}

pub fn run_prelaunch_ui(cfg: AppConfig, i18n: Strings, vault: Vault, force_setup: bool, preview_mode: bool) -> Result<LauncherResult, String> {
    if preview_mode {
        let now = sync::now_utc_secs();
        let sample = vec![
            SnapshotMeta {
                schema: 1,
                snapshot: "2026-12-28_223900_DESKTOP_a4f9c210.tar.gz".to_string(),
                blake3: "a4f9c2108877665544332211".to_string(),
                pc_name: cfg.device_name.clone(),
                created_utc: now - 300,
                file_count: 84,
                uncompressed_bytes: 35_400_000,
                compressed_bytes: 15_400_000,
            },
            SnapshotMeta {
                schema: 1,
                snapshot: "2026-12-28_184500_LAPTOP_9b31e02a.tar.gz".to_string(),
                blake3: "9b31e02a1122334455667788".to_string(),
                pc_name: "LAPTOP".to_string(),
                created_utc: now - 14_000,
                file_count: 84,
                uncompressed_bytes: 35_200_000,
                compressed_bytes: 15_100_000,
            },
        ];
        let stats = SaveStats {
            blake3: sample[0].blake3.clone(),
            file_count: 84,
            total_bytes: 35_400_000,
            newest_mtime_utc: now - 300,
        };
        let app = UiApp::new(
            cfg.clone(),
            i18n.clone(),
            vault,
            Screen::Ready {
                headline: i18n.ready_synced.clone(),
                badge: i18n.badge_synced.clone(),
                latest: sample[0].clone(),
                history: sample,
                local_stats: stats,
                countdown: cfg.auto_launch_secs,
                countdown_paused: true,
            },
            true,
        );
        return run_window_loop(app, &[]);
    }

    let mut app = UiApp::new(
        cfg.clone(),
        i18n.clone(),
        vault.clone(),
        Screen::Busy {
            title: i18n.busy_sync_title.clone(),
            subtitle: i18n.busy_sync_sub.clone(),
            progress: 0.05,
            display_progress: 0.05,
            is_upload: false,
        },
        false,
    );
    if force_setup {
        let stats = crate::archive::scan_saves(&cfg.saves_dir).unwrap_or(SaveStats {
            blake3: String::new(),
            file_count: 0,
            total_bytes: 0,
            newest_mtime_utc: 0,
        });
        let det = Vault::detect_oauth_json(&cfg.root).map(|d| d.filename);
        let cached = vault.has_cached_oauth_app();
        app.set_screen(Screen::Setup {
            local_stats: stats,
            error_note: None,
            detected_json: det,
            has_cached_app: cached,
            last_scan: 0.0,
        });
    } else {
        app.start_prelaunch_worker();
    }
    run_window_loop(app, &[])
}

pub fn run_postgame_upload_ui(cfg: AppConfig, i18n: Strings, vault: Vault, history: Vec<SnapshotMeta>) -> Result<(), String> {
    let mut app = UiApp::new(
        cfg,
        i18n.clone(),
        vault,
        Screen::Busy {
            title: i18n.busy_upload_title.clone(),
            subtitle: i18n.busy_upload_sub.clone(),
            progress: 0.05,
            display_progress: 0.05,
            is_upload: true,
        },
        false,
    );
    app.start_post_upload_worker(history.clone());
    let _ = run_window_loop(app, &history)?;
    Ok(())
}
