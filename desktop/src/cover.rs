//! What lies over the phone in the main window of Vertolis.
//!
//! Windows cuts a window only along whole pixels, so the corners of the engine window would show steps.
//! This window lets the clicks through and lies right above it to draw smooth corners, as Android
//! Studio draws its devices: the inside of the picture of the device, or else the background of the
//! page and the camera.

use std::path::Path;
use std::path::PathBuf;

use windows::Win32::Foundation::COLORREF;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Foundation::HWND;
use windows::Win32::Foundation::LPARAM;
use windows::Win32::Foundation::LRESULT;
use windows::Win32::Foundation::POINT;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Foundation::WPARAM;
use windows::Win32::Graphics::Gdi::AC_SRC_ALPHA;
use windows::Win32::Graphics::Gdi::AC_SRC_OVER;
use windows::Win32::Graphics::Gdi::BI_RGB;
use windows::Win32::Graphics::Gdi::BITMAPINFO;
use windows::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows::Win32::Graphics::Gdi::BLENDFUNCTION;
use windows::Win32::Graphics::Gdi::CreateCompatibleDC;
use windows::Win32::Graphics::Gdi::CreateDIBSection;
use windows::Win32::Graphics::Gdi::DIB_RGB_COLORS;
use windows::Win32::Graphics::Gdi::DeleteDC;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::Graphics::Gdi::GetDC;
use windows::Win32::Graphics::Gdi::ReleaseDC;
use windows::Win32::Graphics::Gdi::SelectObject;
use windows::Win32::Graphics::Imaging::CLSID_WICImagingFactory;
use windows::Win32::Graphics::Imaging::GUID_WICPixelFormat32bppPBGRA;
use windows::Win32::Graphics::Imaging::IWICImagingFactory;
use windows::Win32::Graphics::Imaging::WICBitmapDitherTypeNone;
use windows::Win32::Graphics::Imaging::WICBitmapInterpolationModeFant;
use windows::Win32::Graphics::Imaging::WICBitmapPaletteTypeMedianCut;
use windows::Win32::Graphics::Imaging::WICDecodeMetadataCacheOnDemand;
use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
use windows::Win32::System::Com::CoCreateInstance;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;
use windows::core::PCWSTR;
use windows::core::Result;
use windows::core::w;

use crate::home::Home;
use crate::home::Rectangle;

pub const CLASS_NAME: PCWSTR = w!("VertolisCover");

/// Windows does everything for this window.
pub extern "system" fn procedure(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: these are the arguments that Windows passed.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// The camera that the page draws, as premultiplied colors.
const CAMERA_FILL: [u8; 3] = [0x05, 0x06, 0x07];
const CAMERA_RIM: [u8; 3] = [0x1C, 0x23, 0x28];
/// Points measured in each side of a pixel, to know how much of it a shape covers.
const SAMPLES: i32 = 4;

#[derive(Clone, Debug, PartialEq)]
enum Look {
    Picture(PathBuf),
    Corners {
        radius: i32,
        around: u32,
        camera: Option<Rectangle>,
    },
}

struct Drawing {
    look: Look,
    width: i32,
    height: i32,
    /// Premultiplied, blue first, one row after the other.
    pixels: Vec<u8>,
    /// The part of the screen that the window shows.
    part: Rectangle,
}

pub struct Cover {
    window: HWND,
    drawing: Option<Drawing>,
}

impl Cover {
    pub fn new(owner: HWND) -> Result<Self> {
        // SAFETY: the class is registered by the thread, which owns the window.
        let window = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
                CLASS_NAME,
                PCWSTR::null(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                Some(owner),
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            window,
            drawing: None,
        })
    }

    /// Right above the engine window, where it is, and only while it shows.
    pub fn lay(&mut self, home: &Home, engine: HWND, corner: POINT) {
        // SAFETY: trivially safe
        if !unsafe { IsWindowVisible(engine) }.as_bool() {
            self.hide();
            return;
        }
        let Rectangle { x, y, width, height } = home.screen;
        let place = POINT {
            x: corner.x + x,
            y: corner.y + y,
        };
        let look = match &home.cover {
            Some(picture) => Look::Picture(picture.clone()),
            None => Look::Corners {
                radius: home.radius,
                around: home.around,
                camera: home.camera,
            },
        };
        let part = home.visible_part();
        let current = self.drawing.as_ref().is_some_and(|drawing| {
            drawing.look == look && drawing.width == width && drawing.height == height
        });
        if !current {
            let pixels = match &look {
                Look::Picture(path) => picture(path, width, height),
                Look::Corners {
                    radius,
                    around,
                    camera,
                } => Ok(corners(width, height, *radius, *around, *camera)),
            };
            let Ok(pixels) = pixels else {
                log::warn!("the cover of the phone could not be drawn: {pixels:?}");
                self.drawing = None;
                self.hide();
                return;
            };
            self.drawing = Some(Drawing {
                look,
                width,
                height,
                pixels,
                part: Rectangle::default(),
            });
        }
        let Some(drawing) = self.drawing.as_mut() else {
            return;
        };
        if !current || drawing.part != part {
            drawing.part = part;
            if let Err(error) = show_pixels(self.window, drawing, place) {
                log::warn!("the cover of the phone could not be shown: {error}");
            }
        }
        // SAFETY: both windows exist or the calls fail without harm.
        unsafe {
            let (above, order) = match GetWindow(engine, GW_HWNDPREV) {
                Ok(above) if above == self.window => (None, SWP_NOZORDER),
                Ok(above) => (Some(above), SET_WINDOW_POS_FLAGS(0)),
                Err(_) => (Some(HWND_TOP), SET_WINDOW_POS_FLAGS(0)),
            };
            let _ = SetWindowPos(
                self.window,
                above,
                place.x,
                place.y,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | order,
            );
        }
    }

    pub fn hide(&self) {
        // SAFETY: trivially safe
        let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
    }
}

impl Drop for Cover {
    fn drop(&mut self) {
        // SAFETY: the window belongs to this thread.
        let _ = unsafe { DestroyWindow(self.window) };
    }
}

/// The pixels of the visible part, the others transparent.
fn show_pixels(window: HWND, drawing: &Drawing, place: POINT) -> Result<()> {
    let Drawing {
        width, height, part, ..
    } = *drawing;
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            // From the top down, like the pixels.
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    // SAFETY: the section has the size of the pixels, and every object is released before returning.
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let mut bits = std::ptr::null_mut();
        let result =
            CreateDIBSection(Some(memory), &info, DIB_RGB_COLORS, &mut bits, None, 0).and_then(|bitmap| {
                let target = std::slice::from_raw_parts_mut(bits.cast::<u8>(), drawing.pixels.len());
                let row = width as usize * 4;
                for y in part.y..part.y + part.height {
                    let start = y as usize * row + part.x as usize * 4;
                    let end = start + part.width as usize * 4;
                    target[start..end].copy_from_slice(&drawing.pixels[start..end]);
                }
                let previous = SelectObject(memory, bitmap.into());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: u8::MAX,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let shown = UpdateLayeredWindow(
                    window,
                    Some(screen),
                    Some(&place),
                    Some(&SIZE {
                        cx: width,
                        cy: height,
                    }),
                    Some(memory),
                    Some(&POINT::default()),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                SelectObject(memory, previous);
                let _ = DeleteObject(bitmap.into());
                shown
            });
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
        result
    }
}

/// The picture at the size of the screen.
fn picture(path: &Path, width: i32, height: i32) -> Result<Vec<u8>> {
    let mut pixels = vec![0; width as usize * height as usize * 4];
    // SAFETY: the strings and objects outlive the calls, and the pixels have room for the whole picture.
    unsafe {
        let imaging: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = imaging.CreateDecoderFromFilename(
            &HSTRING::from(path.as_os_str()),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        // Premultiplied first, so that the colors of transparent pixels do not leak into their neighbors.
        let converter = imaging.CreateFormatConverter()?;
        converter.Initialize(
            &decoder.GetFrame(0)?,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeMedianCut,
        )?;
        let scaler = imaging.CreateBitmapScaler()?;
        scaler.Initialize(
            &converter,
            width as u32,
            height as u32,
            WICBitmapInterpolationModeFant,
        )?;
        scaler.CopyPixels(std::ptr::null(), width as u32 * 4, &mut pixels)?;
    }
    Ok(pixels)
}

/// The background of the page outside the rounded screen, and the camera.
fn corners(width: i32, height: i32, radius: i32, around: u32, camera: Option<Rectangle>) -> Vec<u8> {
    let mut pixels = vec![0; width as usize * height as usize * 4];
    let around = [
        (around & 0xFF) as u8,
        (around >> 8 & 0xFF) as u8,
        (around >> 16 & 0xFF) as u8,
    ];
    let radius = f64::from(radius.max(0));
    let reach = radius.ceil() as i32;
    for y in (0..reach.min(height)).chain((height - reach).max(reach)..height) {
        for x in (0..reach.min(width)).chain((width - reach).max(reach)..width) {
            let outside = 1.0 - coverage(x, y, |px, py| inside_rounded(px, py, width, height, radius));
            paint(&mut pixels, width, x, y, around, outside);
        }
    }
    if let Some(Rectangle {
        x, y, width: size, ..
    }) = camera
    {
        let disk = f64::from(size) / 2.0;
        let (center_x, center_y) = (f64::from(x) + disk, f64::from(y) + disk);
        let distance = |px: f64, py: f64| (px - center_x).hypot(py - center_y);
        for py in y.max(0)..(y + size + 1).min(height) {
            for px in x.max(0)..(x + size + 1).min(width) {
                let rim = coverage(px, py, |sx, sy| (disk - 1.0..=disk).contains(&distance(sx, sy)));
                let fill = coverage(px, py, |sx, sy| distance(sx, sy) < disk - 1.0);
                paint(&mut pixels, width, px, py, CAMERA_RIM, rim);
                paint(&mut pixels, width, px, py, CAMERA_FILL, fill);
            }
        }
    }
    pixels
}

fn inside_rounded(x: f64, y: f64, width: i32, height: i32, radius: f64) -> bool {
    let center_x = x.clamp(radius, f64::from(width) - radius);
    let center_y = y.clamp(radius, f64::from(height) - radius);
    (x - center_x).hypot(y - center_y) <= radius
}

/// How much of the pixel is inside the shape, from 0 to 1.
fn coverage(x: i32, y: i32, inside: impl Fn(f64, f64) -> bool) -> f64 {
    let step = 1.0 / f64::from(SAMPLES);
    let mut count = 0;
    for row in 0..SAMPLES {
        for column in 0..SAMPLES {
            let sample_x = f64::from(x) + (f64::from(column) + 0.5) * step;
            let sample_y = f64::from(y) + (f64::from(row) + 0.5) * step;
            count += i32::from(inside(sample_x, sample_y));
        }
    }
    f64::from(count) / f64::from(SAMPLES * SAMPLES)
}

/// Lays a color over the pixel, as much as given.
fn paint(pixels: &mut [u8], width: i32, x: i32, y: i32, color: [u8; 3], amount: f64) {
    if amount <= 0.0 {
        return;
    }
    let start = (y as usize * width as usize + x as usize) * 4;
    let pixel = &mut pixels[start..start + 4];
    for (channel, value) in pixel.iter_mut().zip(color.iter().chain([&u8::MAX])) {
        *channel = (f64::from(*value) * amount + f64::from(*channel) * (1.0 - amount)).round() as u8;
    }
}
