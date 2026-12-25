//! Drawing surfaces: Direct2D draws, the Visual Layer displays.

use windows::core::{w, Interface, Result, PCWSTR};
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1, D2D1_BITMAP_OPTIONS_NONE,
    D2D1_BITMAP_PROPERTIES1, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC,
};
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE, D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_LIGHT, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_LINE_METRICS, DWRITE_TEXT_METRICS, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::{IDXGIDevice, IDXGIDevice3};
use windows::Win32::System::WinRT::Composition::{ICompositionDrawingSurfaceInterop, ICompositorInterop};
use windows::UI::Color;
use windows::UI::Composition::{
    CompositionBitmapInterpolationMode, CompositionGraphicsDevice, CompositionStretch, CompositionSurfaceBrush,
    Compositor,
};
use windows_numerics::Vector2;

pub struct Graphics {
    pub device: CompositionGraphicsDevice,
    compositor: Compositor,
    _d2d: ID2D1Device,
    d3d: ID3D11Device,
    dwrite: IDWriteFactory,
    /// Font family asked for -> family installed (see [`Graphics::family`]).
    families: std::cell::RefCell<std::collections::HashMap<String, Vec<u16>>>,
}

/// Used when a family is not installed: "Segoe UI Variable" ships only
/// with Windows 11; Windows 10 has Segoe UI.
const FALLBACK_FAMILY: &str = "Segoe UI";

/// Font weight for [`TextStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Light,
    Regular,
    SemiBold,
}

/// How to draw a piece of text.
#[derive(Debug, Clone, Copy)]
pub struct TextStyle<'a> {
    /// Font family. Missing families fall back to the system UI font.
    pub font: &'a str,
    /// Size in physical pixels.
    pub size: f32,
    pub weight: Weight,
    pub color: Color,
    /// Longer text is cut with an ellipsis.
    pub max_width: f32,
}

/// A text image ready to put on a sprite.
pub struct TextImage {
    pub brush: CompositionSurfaceBrush,
    pub width: f32,
    pub height: f32,
    /// Top and bottom of what is really drawn, from the top of the image:
    /// icon glyphs sit at different heights inside the font's line.
    pub ink: (f32, f32),
    /// The first line's baseline, from the top of the image.
    pub baseline: f32,
}

fn d3d_device(kind: D3D_DRIVER_TYPE) -> Result<ID3D11Device> {
    let mut device = None;
    unsafe {
        D3D11CreateDevice(
            None,
            kind,
            Default::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            None,
        )?;
    }
    device.ok_or_else(|| windows::core::Error::from_hresult(windows::Win32::Foundation::E_FAIL))
}

impl Graphics {
    pub fn new(compositor: &Compositor, software: bool) -> Result<Self> {
        let d3d = if software {
            d3d_device(D3D_DRIVER_TYPE_WARP)?
        } else {
            d3d_device(D3D_DRIVER_TYPE_HARDWARE).or_else(|_| d3d_device(D3D_DRIVER_TYPE_WARP))?
        };
        let dxgi: IDXGIDevice = d3d.cast()?;
        let factory: ID2D1Factory1 = unsafe { D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)? };
        let d2d = unsafe { factory.CreateDevice(&dxgi)? };
        let interop: ICompositorInterop = compositor.cast()?;
        let device = unsafe { interop.CreateGraphicsDevice(&d2d)? };
        let dwrite: IDWriteFactory = unsafe { DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)? };
        Ok(Self { device, compositor: compositor.clone(), _d2d: d2d, d3d, dwrite, families: Default::default() })
    }

    /// Gives back the memory the renderer keeps for reuse after surfaces
    /// are dropped (with the software renderer it is process memory). Call
    /// after a panel closes.
    pub fn trim(&self) {
        if let Ok(ctx) = unsafe { self.d3d.GetImmediateContext() } {
            unsafe {
                ctx.ClearState();
                ctx.Flush();
            }
        }
        if let Ok(dxgi) = self.d3d.cast::<IDXGIDevice3>() {
            unsafe { dxgi.Trim() };
        }
    }

    /// Draws `text` on one line (cut with an ellipsis at `max_width`) into a
    /// new surface sized to fit it.
    pub fn text(&self, text: &str, style: &TextStyle) -> Result<TextImage> {
        self.layout(text, style, None)
    }

    /// Draws `text` wrapped at `max_width`, keeping line breaks, at most
    /// `max_height` tall.
    pub fn paragraph(&self, text: &str, style: &TextStyle, max_height: f32) -> Result<TextImage> {
        self.layout(text, style, Some(max_height.max(1.0)))
    }

    /// The installed family for `name` (NUL-terminated UTF-16), falling
    /// back to Segoe UI; looked up once per name.
    fn family(&self, name: &str) -> Vec<u16> {
        if let Some(f) = self.families.borrow().get(name) {
            return f.clone();
        }
        let wide = |s: &str| -> Vec<u16> { s.encode_utf16().chain([0]).collect() };
        let asked = wide(name);
        let installed = unsafe {
            let mut collection: Option<IDWriteFontCollection> = None;
            self.dwrite.GetSystemFontCollection(&mut collection, false).ok().and(collection).is_some_and(|c| {
                let mut index = 0u32;
                let mut exists = windows::core::BOOL(0);
                c.FindFamilyName(PCWSTR(asked.as_ptr()), &mut index, &mut exists).is_ok() && exists.as_bool()
            })
        };
        let chosen = if installed {
            asked
        } else {
            log::info!("font {name:?} not installed; using {FALLBACK_FAMILY}");
            wide(FALLBACK_FAMILY)
        };
        self.families.borrow_mut().insert(name.to_string(), chosen.clone());
        chosen
    }

    fn format(&self, style: &TextStyle) -> Result<IDWriteTextFormat> {
        let family = self.family(style.font);
        let weight = match style.weight {
            Weight::Light => DWRITE_FONT_WEIGHT_LIGHT,
            Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
            Weight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        };
        unsafe {
            self.dwrite.CreateTextFormat(
                PCWSTR(family.as_ptr()),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                style.size,
                w!(""),
            )
        }
    }

    /// Splits `text` into the lines it takes at `style.max_width`, without
    /// drawing it.
    pub fn wrap(&self, text: &str, style: &TextStyle) -> Result<Vec<String>> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(style)?;
        let mut m = DWRITE_TEXT_METRICS::default();
        let mut count = 0;
        let lines = unsafe {
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            let layout = self.dwrite.CreateTextLayout(&utf16, &format, style.max_width.max(1.0), 100_000.0)?;
            layout.GetMetrics(&mut m)?;
            let mut lines = vec![DWRITE_LINE_METRICS::default(); m.lineCount as usize];
            layout.GetLineMetrics(Some(&mut lines), &mut count)?;
            lines
        };
        let mut rest = utf16.as_slice();
        Ok(lines
            .iter()
            .map(|l| {
                let (line, after) = rest.split_at((l.length as usize).min(rest.len()));
                rest = after;
                String::from_utf16_lossy(line).trim_end().to_string()
            })
            .collect())
    }

    fn layout(&self, text: &str, style: &TextStyle, wrap: Option<f32>) -> Result<TextImage> {
        let utf16: Vec<u16> = text.encode_utf16().collect();
        let format = self.format(style)?;
        unsafe {
            format.SetWordWrapping(if wrap.is_some() {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            })?;
            let sign = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
            let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
            format.SetTrimming(&trimming, &sign)?;
        }
        let box_height = wrap.unwrap_or(style.size * 2.0);
        let layout = unsafe { self.dwrite.CreateTextLayout(&utf16, &format, style.max_width.max(1.0), box_height)? };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe { layout.GetMetrics(&mut m)? };
        let width = m.widthIncludingTrailingWhitespace.min(style.max_width).ceil().max(1.0);
        let height = m.height.min(wrap.unwrap_or(f32::MAX)).ceil().max(1.0);
        // Overhangs are measured outwards from the layout box.
        let over = unsafe { layout.GetOverhangMetrics()? };
        let ink = (-over.top, box_height + over.bottom);
        let mut lines = [DWRITE_LINE_METRICS::default(); 1];
        let mut count = 0;
        // Wrapped text has more lines and fails here; only one-line text is
        // aligned by its baseline.
        let baseline = match unsafe { layout.GetLineMetrics(Some(&mut lines), &mut count) } {
            Ok(()) => lines[0].baseline,
            Err(_) => height,
        };
        let c = style.color;
        let color =
            D2D1_COLOR_F { r: c.R as f32 / 255.0, g: c.G as f32 / 255.0, b: c.B as f32 / 255.0, a: c.A as f32 / 255.0 };
        let brush = self.draw(width as u32, height as u32, |dc, x, y| unsafe {
            let fill = dc.CreateSolidColorBrush(&color, None)?;
            dc.DrawTextLayout(Vector2 { x, y }, &layout, &fill, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            Ok(())
        })?;
        brush.SetStretch(CompositionStretch::None)?;
        brush.SetHorizontalAlignmentRatio(0.0)?;
        brush.SetVerticalAlignmentRatio(0.0)?;
        Ok(TextImage { brush, width, height, ink, baseline })
    }

    /// A square `size` tile: a rounded plate of `plate` color with `top`
    /// (an emoji or a word) over `bottom` (a value such as "24°"), both
    /// centered. Used for the dock's small widgets.
    pub fn live_tile(
        &self,
        size: u32,
        plate: Color,
        top: (&str, &TextStyle),
        bottom: (&str, &TextStyle),
    ) -> Result<CompositionSurfaceBrush> {
        let n = size.max(8) as f32;
        let centered = |text: &str,
                        style: &TextStyle|
         -> Result<(windows::Win32::Graphics::DirectWrite::IDWriteTextLayout, f32)> {
            let utf16: Vec<u16> = text.encode_utf16().collect();
            let family = self.family(style.font);
            let weight = match style.weight {
                Weight::Light => DWRITE_FONT_WEIGHT_LIGHT,
                Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
                Weight::SemiBold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
            };
            unsafe {
                let format = self.dwrite.CreateTextFormat(
                    PCWSTR(family.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    style.size,
                    w!(""),
                )?;
                format.SetTextAlignment(windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let layout = self.dwrite.CreateTextLayout(&utf16, &format, n, style.size * 2.0)?;
                let mut m = DWRITE_TEXT_METRICS::default();
                layout.GetMetrics(&mut m)?;
                Ok((layout, m.height))
            }
        };
        let (top_layout, top_h) = centered(top.0, top.1)?;
        let (bottom_layout, bottom_h) = centered(bottom.0, bottom.1)?;
        let color = |c: Color| D2D1_COLOR_F {
            r: c.R as f32 / 255.0,
            g: c.G as f32 / 255.0,
            b: c.B as f32 / 255.0,
            a: c.A as f32 / 255.0,
        };
        let brush = self.draw(size, size, |dc, x, y| unsafe {
            let fill = dc.CreateSolidColorBrush(&color(plate), None)?;
            let r = n * 0.22;
            let rect = windows::Win32::Graphics::Direct2D::D2D1_ROUNDED_RECT {
                rect: D2D_RECT_F { left: x, top: y, right: x + n, bottom: y + n },
                radiusX: r,
                radiusY: r,
            };
            dc.FillRoundedRectangle(&rect, &fill);
            let total = top_h + bottom_h;
            let start = y + (n - total) / 2.0;
            let ink = dc.CreateSolidColorBrush(&color(top.1.color), None)?;
            dc.DrawTextLayout(Vector2 { x, y: start }, &top_layout, &ink, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
            let ink = dc.CreateSolidColorBrush(&color(bottom.1.color), None)?;
            dc.DrawTextLayout(
                Vector2 { x, y: start + top_h },
                &bottom_layout,
                &ink,
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
            Ok(())
        })?;
        Ok(brush)
    }

    /// A ring of `fills.len()` slices around the center of a `side` square,
    /// between radii `inner` and `outer` (pixels), the first centered at the
    /// top and going clockwise. Slices keep `gap` pixels between them and
    /// have corners rounded by `corner`.
    pub fn ring(
        &self,
        side: u32,
        (inner, outer): (f32, f32),
        gap: f32,
        corner: f32,
        fills: &[Color],
    ) -> Result<CompositionSurfaceBrush> {
        use std::f32::consts::{PI, TAU};
        use windows::Win32::Graphics::Direct2D::Common::{
            D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D_SIZE_F,
        };
        use windows::Win32::Graphics::Direct2D::{
            D2D1_ARC_SEGMENT, D2D1_ARC_SIZE_LARGE, D2D1_ARC_SIZE_SMALL, D2D1_SWEEP_DIRECTION_CLOCKWISE,
            D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE,
        };
        let n = fills.len().max(1);
        let step = TAU / n as f32;
        // Corner centers sit `corner` inside the slice; the outline runs
        // `corner` around them.
        let (r_in, r_out) = (inner + corner, (outer - corner).max(inner + corner + 1.0));
        let inset = gap / 2.0 + corner;
        let brush = self.draw(side, side, |dc, x, y| unsafe {
            let factory = dc.GetFactory()?;
            let (cx, cy) = (x + side as f32 / 2.0, y + side as f32 / 2.0);
            // Outward along angle `a` (clockwise from the top).
            let radial = |a: f32| (a.sin(), -a.cos());
            let at = |r: f32, a: f32| Vector2 { x: cx + r * a.sin(), y: cy - r * a.cos() };
            let plus = |p: Vector2, (dx, dy): (f32, f32), k: f32| Vector2 { x: p.x + dx * k, y: p.y + dy * k };
            let arc = |point: Vector2, r: f32, clockwise: bool, large: bool| D2D1_ARC_SEGMENT {
                point,
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: if clockwise {
                    D2D1_SWEEP_DIRECTION_CLOCKWISE
                } else {
                    D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE
                },
                arcSize: if large { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            };
            for (i, fill) in fills.iter().enumerate() {
                let mid = step * i as f32;
                let (b0, b1) = (mid - step / 2.0, mid + step / 2.0);
                let off = |r: f32| (inset / r).clamp(-1.0, 1.0).asin();
                let (o0, o1) = (b0 + off(r_out), b1 - off(r_out));
                let (i0, i1) = (b0 + off(r_in), b1 - off(r_in));
                if i1 <= i0 || o1 <= o0 {
                    continue;
                }
                // Side normals: past the end (clockwise) and before the start.
                let n_end = (b1.cos(), b1.sin());
                let n_start = (-b0.cos(), -b0.sin());
                let (po0, po1, pi0, pi1) = (at(r_out, o0), at(r_out, o1), at(r_in, i0), at(r_in, i1));
                let inward = |a: f32| {
                    let (dx, dy) = radial(a);
                    (-dx, -dy)
                };
                let path = factory.CreatePathGeometry()?;
                let sink = path.Open()?;
                sink.BeginFigure(plus(po0, radial(o0), corner), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddArc(&arc(plus(po1, radial(o1), corner), r_out + corner, true, o1 - o0 > PI));
                sink.AddArc(&arc(plus(po1, n_end, corner), corner, true, false));
                sink.AddLine(plus(pi1, n_end, corner));
                sink.AddArc(&arc(plus(pi1, inward(i1), corner), corner, true, false));
                sink.AddArc(&arc(plus(pi0, inward(i0), corner), (r_in - corner).max(0.5), false, i1 - i0 > PI));
                sink.AddArc(&arc(plus(pi0, n_start, corner), corner, true, false));
                sink.AddLine(plus(po0, n_start, corner));
                sink.AddArc(&arc(plus(po0, radial(o0), corner), corner, true, false));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                sink.Close()?;
                let color = D2D1_COLOR_F {
                    r: fill.R as f32 / 255.0,
                    g: fill.G as f32 / 255.0,
                    b: fill.B as f32 / 255.0,
                    a: fill.A as f32 / 255.0,
                };
                let paint = dc.CreateSolidColorBrush(&color, None)?;
                dc.FillGeometry(&path, &paint, None);
            }
            Ok(())
        })?;
        brush.SetStretch(CompositionStretch::None)?;
        Ok(brush)
    }

    /// A disc of `size` pixels across with smooth edges, colored from its
    /// center out by `stops` (offset, color).
    pub fn disc(&self, size: u32, stops: &[(f32, Color)]) -> Result<CompositionSurfaceBrush> {
        use windows::Win32::Graphics::Direct2D::Common::D2D1_GRADIENT_STOP;
        use windows::Win32::Graphics::Direct2D::{
            ID2D1RenderTarget, D2D1_ELLIPSE, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
            D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
        };
        let stops: Vec<D2D1_GRADIENT_STOP> = stops
            .iter()
            .map(|(position, c)| D2D1_GRADIENT_STOP {
                position: *position,
                color: D2D1_COLOR_F {
                    r: c.R as f32 / 255.0,
                    g: c.G as f32 / 255.0,
                    b: c.B as f32 / 255.0,
                    a: c.A as f32 / 255.0,
                },
            })
            .collect();
        let brush = self.draw(size, size, |dc, x, y| unsafe {
            let r = size as f32 / 2.0;
            let center = Vector2 { x: x + r, y: y + r };
            let colors =
                ID2D1RenderTarget::CreateGradientStopCollection(dc, &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center, radiusX: r, radiusY: r, ..Default::default() };
            let fill = dc.CreateRadialGradientBrush(&props, None, &colors)?;
            // Half a pixel in, so the smooth edge is not cut off.
            dc.FillEllipse(&D2D1_ELLIPSE { point: center, radiusX: r - 0.5, radiusY: r - 0.5 }, &fill);
            Ok(())
        })?;
        brush.SetStretch(CompositionStretch::Fill)?;
        Ok(brush)
    }

    /// Creates a `width` x `height` surface, lets `paint` draw on it with
    /// Direct2D (origin passed as x, y) and returns a brush showing it.
    pub fn draw(
        &self,
        width: u32,
        height: u32,
        paint: impl FnOnce(&ID2D1DeviceContext, f32, f32) -> Result<()>,
    ) -> Result<CompositionSurfaceBrush> {
        let surface = self.device.CreateDrawingSurface2(
            SizeInt32 { Width: width.max(1) as i32, Height: height.max(1) as i32 },
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            DirectXAlphaMode::Premultiplied,
        )?;
        let interop: ICompositionDrawingSurfaceInterop = surface.cast()?;
        let mut offset = POINT::default();
        let dc: ID2D1DeviceContext = unsafe { interop.BeginDraw(None, &mut offset)? };
        unsafe {
            dc.SetDpi(96.0, 96.0);
            dc.Clear(None);
        }
        let drawn = paint(&dc, offset.x as f32, offset.y as f32);
        unsafe { interop.EndDraw()? };
        drawn?;
        let brush = self.compositor.CreateSurfaceBrushWithSurface(&surface)?;
        brush.SetBitmapInterpolationMode(CompositionBitmapInterpolationMode::Linear)?;
        Ok(brush)
    }

    /// Creates a brush from premultiplied BGRA pixels, resampled to `size` x
    /// `size` pixels with a high-quality filter.
    pub fn image_brush(&self, width: u32, height: u32, bgra: &[u8], size: u32) -> Result<CompositionSurfaceBrush> {
        self.image_brush_sized(width, height, bgra, size, size)
    }

    /// Like [`Self::image_brush`], drawn at `out_w` × `out_h` pixels.
    pub fn image_brush_sized(
        &self,
        width: u32,
        height: u32,
        bgra: &[u8],
        out_w: u32,
        out_h: u32,
    ) -> Result<CompositionSurfaceBrush> {
        let (out_w, out_h) = (out_w.max(1), out_h.max(1));
        let brush = self.draw(out_w, out_h, |dc, x, y| unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
                colorContext: std::mem::ManuallyDrop::new(None),
            };
            let bitmap =
                dc.CreateBitmap(D2D_SIZE_U { width, height }, Some(bgra.as_ptr() as *const _), width * 4, &props)?;
            let dest = D2D_RECT_F { left: x, top: y, right: x + out_w as f32, bottom: y + out_h as f32 };
            dc.DrawBitmap(&bitmap, Some(&dest), 1.0, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
            Ok(())
        })?;
        brush.SetStretch(CompositionStretch::Uniform)?;
        Ok(brush)
    }
}
