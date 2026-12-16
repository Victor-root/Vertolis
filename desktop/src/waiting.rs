//! What the user sees in place of an app while Android starts.

use std::path::Path;

use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F;
use windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
use windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW;
use windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN;
use windows::Win32::Graphics::Direct2D::D2D1_ARC_SEGMENT;
use windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_LARGE;
use windows::Win32::Graphics::Direct2D::D2D1_ARC_SIZE_SMALL;
use windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR;
use windows::Win32::Graphics::Direct2D::D2D1_CAP_STYLE_ROUND;
use windows::Win32::Graphics::Direct2D::D2D1_FACTORY_TYPE_SINGLE_THREADED;
use windows::Win32::Graphics::Direct2D::D2D1_HWND_RENDER_TARGET_PROPERTIES;
use windows::Win32::Graphics::Direct2D::D2D1_RENDER_TARGET_PROPERTIES;
use windows::Win32::Graphics::Direct2D::D2D1_STROKE_STYLE_PROPERTIES;
use windows::Win32::Graphics::Direct2D::D2D1_SWEEP_DIRECTION_CLOCKWISE;
use windows::Win32::Graphics::Direct2D::D2D1CreateFactory;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Direct2D::ID2D1Factory;
use windows::Win32::Graphics::Direct2D::ID2D1HwndRenderTarget;
use windows::Win32::Graphics::Direct2D::ID2D1PathGeometry;
use windows::Win32::Graphics::Direct2D::ID2D1StrokeStyle;
use windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory;
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppPBGRA;
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone;
use windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeMedianCut;
use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows::Win32::UI::WindowsAndMessaging::HICON;
use windows::Win32::UI::WindowsAndMessaging::IMAGE_ICON;
use windows::Win32::UI::WindowsAndMessaging::LR_LOADFROMFILE;
use windows::Win32::UI::WindowsAndMessaging::LoadImageW;
use windows::core::HSTRING;
use windows::core::Result;
use windows_numerics::Vector2;

use crate::preferences::uses_dark_theme;

const DEFAULT_DPI: f32 = 96.0;
/// Sizes at a scale of 100 %.
const ICON_SIZE: f32 = 96.0;
const RING_RADIUS: f32 = 14.0;
const RING_THICKNESS: f32 = 3.0;
const RING_DISTANCE: f32 = 104.0;
/// The ring turns at this speed while its arc grows and shrinks.
const TURNS_PER_SECOND: f32 = 0.75;
const BREATHS_PER_SECOND: f32 = 0.5;
const ARC_LIMITS: (f32, f32) = (0.08, 0.7);

/// The backgrounds of Windows apps, which the home screen of Android has too.
const LIGHT_BACKGROUND: D2D1_COLOR_F = gray(0xf3);
const DARK_BACKGROUND: D2D1_COLOR_F = gray(0x20);
const LIGHT_RING: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.0,
    g: 0.36,
    b: 0.72,
    a: 1.0,
};
const DARK_RING: D2D1_COLOR_F = D2D1_COLOR_F {
    r: 0.38,
    g: 0.8,
    b: 1.0,
    a: 1.0,
};

pub struct Painter {
    window: HWND,
    factory: ID2D1Factory,
    target: ID2D1HwndRenderTarget,
    rounded: ID2D1StrokeStyle,
    icon: ID2D1Bitmap,
}

impl Painter {
    /// Draws with the graphics card, and follows the scale of the monitor.
    pub fn new(window: HWND, icon: &Path) -> Result<Self> {
        // SAFETY: the structures outlive the calls, and the window outlives this object.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let target = factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES::default(),
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd: window,
                    pixelSize: client_size(window),
                    ..Default::default()
                },
            )?;
            // Everything below is in pixels.
            target.SetDpi(DEFAULT_DPI, DEFAULT_DPI);
            let rounded = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    ..Default::default()
                },
                None,
            )?;
            let icon = load_icon(&target, icon, (ICON_SIZE * scale(window)) as i32)?;
            Ok(Self {
                window,
                factory,
                target,
                rounded,
                icon,
            })
        }
    }

    /// Draws the picture for a moment of the animation, in seconds.
    pub fn paint(&self, moment: f32) -> Result<()> {
        let size = client_size(self.window);
        let scale = scale(self.window);
        let center = Vector2 {
            X: (size.width / 2) as f32,
            Y: (size.height / 2) as f32,
        };
        let half = (ICON_SIZE * scale / 2.0).round();
        let (background, ring) = if uses_dark_theme() {
            (DARK_BACKGROUND, DARK_RING)
        } else {
            (LIGHT_BACKGROUND, LIGHT_RING)
        };
        // SAFETY: every structure outlives the call that it is passed to.
        unsafe {
            self.target.Resize(&size)?;
            self.target.BeginDraw();
            self.target.Clear(Some(&background));
            self.target.DrawBitmap(
                &self.icon,
                Some(&D2D_RECT_F {
                    left: center.X - half,
                    top: center.Y - half,
                    right: center.X + half,
                    bottom: center.Y + half,
                }),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
            let brush = self.target.CreateSolidColorBrush(&ring, None)?;
            let ring_center = Vector2 {
                X: center.X,
                Y: center.Y + RING_DISTANCE * scale,
            };
            let arc = self.arc(ring_center, RING_RADIUS * scale, moment)?;
            self.target
                .DrawGeometry(&arc, &brush, RING_THICKNESS * scale, &self.rounded);
            self.target.EndDraw(None, None)
        }
    }

    fn arc(&self, center: Vector2, radius: f32, moment: f32) -> Result<ID2D1PathGeometry> {
        let breath = 0.5 - 0.5 * (moment * BREATHS_PER_SECOND * std::f32::consts::TAU).cos();
        let length = ARC_LIMITS.0 + (ARC_LIMITS.1 - ARC_LIMITS.0) * breath;
        let start = moment * TURNS_PER_SECOND;
        let point = |turns: f32| {
            let (y, x) = (turns * std::f32::consts::TAU).sin_cos();
            Vector2 {
                X: center.X + radius * x,
                Y: center.Y + radius * y,
            }
        };
        // SAFETY: the segment outlives the call.
        unsafe {
            let path = self.factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.BeginFigure(point(start), D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: point(start + length),
                size: D2D_SIZE_F {
                    width: radius,
                    height: radius,
                },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if length > 0.5 {
                    D2D1_ARC_SIZE_LARGE
                } else {
                    D2D1_ARC_SIZE_SMALL
                },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close()?;
            Ok(path)
        }
    }
}

const fn gray(level: u8) -> D2D1_COLOR_F {
    let level = level as f32 / 255.0;
    D2D1_COLOR_F {
        r: level,
        g: level,
        b: level,
        a: 1.0,
    }
}

fn scale(window: HWND) -> f32 {
    // SAFETY: trivially safe
    unsafe { GetDpiForWindow(window) as f32 / DEFAULT_DPI }
}

fn client_size(window: HWND) -> D2D_SIZE_U {
    let mut area = RECT::default();
    // SAFETY: `area` outlives the call. It stays empty if the window is gone.
    let _ = unsafe { GetClientRect(window, &mut area) };
    D2D_SIZE_U {
        width: area.right as u32,
        height: area.bottom as u32,
    }
}

fn load_icon(target: &ID2D1HwndRenderTarget, path: &Path, size: i32) -> Result<ID2D1Bitmap> {
    // SAFETY: the strings and objects outlive the calls, and the icon is destroyed once copied.
    unsafe {
        let icon = LoadImageW(
            None,
            &HSTRING::from(path.as_os_str()),
            IMAGE_ICON,
            size,
            size,
            LR_LOADFROMFILE,
        )?;
        let icon = HICON(icon.0);
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = imaging.CreateBitmapFromHICON(icon);
        let _ = DestroyIcon(icon);
        let converter = imaging.CreateFormatConverter()?;
        converter.Initialize(
            &bitmap?,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        target.CreateBitmapFromWicBitmap(&converter, None)
    }
}
