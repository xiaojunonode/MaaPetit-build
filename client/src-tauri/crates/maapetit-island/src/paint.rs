//! Direct2D renderer for the Windows business and debug islands.
//! Layout uses the same 484 CSS pixel grid at every monitor DPI.
use crate::{Backdrop, Capsule};
use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{E_INVALIDARG, RPC_E_CHANGED_MODE},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Imaging::*,
        },
        System::Com::*,
    },
};

fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let channel = |shift: u32| ((rgb >> shift) & 255) as f32 / 255.;
    D2D1_COLOR_F {
        r: channel(16),
        g: channel(8),
        b: channel(0),
        a,
    }
}
fn rect(x: f32, y: f32, width: f32, height: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: x,
        top: y,
        right: x + width,
        bottom: y + height,
    }
}

fn gradient(
    target: &ID2D1RenderTarget,
    area: D2D_RECT_F,
    from: u32,
    to: u32,
    vertical: bool,
) -> Result<()> {
    let mut axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
    axis.startPoint.X = area.left;
    axis.startPoint.Y = area.top;
    axis.endPoint.X = if vertical { area.left } else { area.right };
    axis.endPoint.Y = if vertical { area.bottom } else { area.top };
    let radius = if vertical {
        6_f32.min((area.bottom - area.top) / 2.)
    } else {
        2.5
    };
    // SAFETY: target and brushes belong to this paint pass. The square base
    // shares the same gradient axis as the rounded top of each column.
    unsafe {
        let stops = target.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(from, 1.),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(to, 1.),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let fill = target.CreateLinearGradientBrush(&axis, None, &stops)?;
        target.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area,
                radiusX: radius,
                radiusY: radius,
            },
            &fill,
        );
        if vertical {
            target.FillRectangle(
                &D2D_RECT_F {
                    top: area.bottom - radius,
                    ..area
                },
                &fill,
            );
        }
    }
    Ok(())
}

fn fill_linear_rect(
    target: &ID2D1RenderTarget,
    area: D2D_RECT_F,
    radius: f32,
    stops: &[(f32, D2D1_COLOR_F)],
    vertical: bool,
) -> Result<()> {
    let mut axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
    axis.startPoint.X = area.left;
    axis.startPoint.Y = area.top;
    axis.endPoint.X = if vertical { area.left } else { area.right };
    axis.endPoint.Y = if vertical { area.bottom } else { area.top };
    let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    unsafe {
        let collection = target.CreateGradientStopCollection(
            &d2d_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let brush = target.CreateLinearGradientBrush(&axis, None, &collection)?;
        target.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area,
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
        );
    }
    Ok(())
}

fn draw_linear_border(
    target: &ID2D1RenderTarget,
    area: D2D_RECT_F,
    radius: f32,
    stops: &[(f32, D2D1_COLOR_F)],
    stroke_width: f32,
) -> Result<()> {
    let mut axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
    axis.startPoint.X = area.left;
    axis.startPoint.Y = area.top;
    axis.endPoint.X = area.right;
    axis.endPoint.Y = area.bottom;
    let d2d_stops: Vec<D2D1_GRADIENT_STOP> = stops
        .iter()
        .map(|&(position, color)| D2D1_GRADIENT_STOP { position, color })
        .collect();
    unsafe {
        let collection = target.CreateGradientStopCollection(
            &d2d_stops,
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let brush = target.CreateLinearGradientBrush(&axis, None, &collection)?;
        target.DrawRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: area,
                radiusX: radius,
                radiusY: radius,
            },
            &brush,
            stroke_width,
            None,
        );
    }
    Ok(())
}

fn fill_radial_glow(
    target: &ID2D1RenderTarget,
    clip_rect: D2D_RECT_F,
    clip_radius: f32,
    center: (f32, f32),
    radius: (f32, f32),
    inner: D2D1_COLOR_F,
    outer: D2D1_COLOR_F,
) -> Result<()> {
    let mut props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
        radiusX: radius.0.max(1.),
        radiusY: radius.1.max(1.),
        ..Default::default()
    };
    props.center.X = center.0;
    props.center.Y = center.1;
    unsafe {
        let stops = target.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: inner,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: outer,
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let brush = target.CreateRadialGradientBrush(&props, None, &stops)?;
        target.FillRoundedRectangle(
            &D2D1_ROUNDED_RECT {
                rect: clip_rect,
                radiusX: clip_radius,
                radiusY: clip_radius,
            },
            &brush,
        );
    }
    Ok(())
}

/// OPPO ColorOS 17-inspired fluid-light progress bar ("凝光流光进度条"):
/// recessed glass track + ambient diffused glow + 3-stop fluid gradient +
/// sweeping specular shimmer wave + luminous leading starlight orb.
#[allow(clippy::too_many_arguments)]
fn draw_fluid_progress(
    target: &ID2D1RenderTarget,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    progress: f32,
    shimmer: f32,
    accent: u32,
    danger: bool,
    light: bool,
) -> Result<()> {
    let r = h * 0.5;
    let track = rect(x, y, w, h);
    // 1. Soft recessed frosted glass track
    fill_linear_rect(
        target,
        track,
        r,
        &[
            (0., color(if light { 0x64748b } else { 0xffffff }, if light { 0.14 } else { 0.08 })),
            (1., color(if light { 0x94a3b8 } else { 0xffffff }, if light { 0.10 } else { 0.12 })),
        ],
        false,
    )?;

    let pct = progress.clamp(0., 1.);
    if pct <= 0. {
        return Ok(());
    }
    let fill_w = (w * pct).max(h + 2.).min(w);
    let fill = rect(x, y, fill_w, h);

    // Harmonized 3-stop ColorOS fluid-light palette per accent hue
    let (c_start, c_mid, c_tip, glow_rgb) = if danger {
        (0xe11d48, 0xfb7185, 0xfde047, 0xfb7185)
    } else {
        match accent {
            0x2dd4bf | 0x22d3ee => (0x0d9488, 0x2dd4bf, 0x99f6e4, 0x2dd4bf),
            0x34d399 | 0x10b981 => (0x059669, 0x34d399, 0xa7f3d0, 0x34d399),
            0xa78bfa | 0xc084fc => (0x7c3aed, 0xc084fc, 0xf5d0fe, 0xc084fc),
            0xfbbf24 | 0xf59e0b => (0xd97706, 0xfbbf24, 0xfef08a, 0xfbbf24),
            0xfb7185 | 0xf43f5e => (0xe11d48, 0xfb7185, 0xfda4af, 0xfb7185),
            _ => (0x0284c7, 0x38bdf8, 0xbae6fd, 0x38bdf8),
        }
    };

    // 2. Ambient diffused bloom beneath and around the active fill ("凝光弥散")
    let glow_alpha = if light { 0.24 } else { 0.34 };
    fill_radial_glow(
        target,
        rect(x - 4., y - 6., fill_w + 14., h + 10.),
        6.,
        (x + fill_w * 0.72, y + r),
        ((fill_w * 0.58).max(24.), 8.5),
        color(glow_rgb, glow_alpha),
        color(glow_rgb, 0.),
    )?;

    // 3. Multi-stop luminous fluid gradient bar
    fill_linear_rect(
        target,
        fill,
        r,
        &[
            (0., color(c_start, 0.94)),
            (0.62, color(c_mid, 1.)),
            (1., color(c_tip, 1.)),
        ],
        false,
    )?;

    unsafe {
        target.PushAxisAlignedClip(&fill, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    }
    // 4. Sweeping specular shimmer light wave ("流光追随") clipped inside active fill
    let shimmer_result = if shimmer > 0. {
        let band_w = (fill_w * 0.42).clamp(38., 84.);
        let phase = shimmer.clamp(0., 1.);
        let sweep_x = x - band_w + (fill_w + band_w * 1.35) * phase;
        fill_linear_rect(
            target,
            rect(sweep_x, y, band_w, h),
            r,
            &[
                (0., color(0xffffff, 0.)),
                (0.32, color(c_tip, 0.42)),
                (0.50, color(0xffffff, if light { 0.88 } else { 0.94 })),
                (0.68, color(c_tip, 0.42)),
                (1., color(0xffffff, 0.)),
            ],
            false,
        )
    } else {
        Ok(())
    };
    // 5. Crisp top 1px glass specular sheen along filled track
    let sheen_result = fill_linear_rect(
        target,
        rect(x + 1., y, (fill_w - 2.).max(1.), 1.1),
        0.55,
        &[
            (0., color(0xffffff, 0.14)),
            (0.5, color(0xffffff, 0.42)),
            (1., color(0xffffff, 0.58)),
        ],
        false,
    );
    unsafe {
        target.PopAxisAlignedClip();
    }
    shimmer_result?;
    sheen_result?;

    // 6. Luminous leading starlight orb ("凝光端头") at the active tip
    let tip_x = (x + fill_w - 1.).min(x + w - 1.);
    let tip_y = y + r;
    fill_radial_glow(
        target,
        rect(tip_x - 14., tip_y - 7., 28., 14.),
        7.,
        (tip_x, tip_y),
        (13., 6.5),
        color(glow_rgb, if light { 0.45 } else { 0.62 }),
        color(glow_rgb, 0.),
    )?;
    fill_radial_glow(
        target,
        rect(tip_x - 6., tip_y - 4.5, 12., 9.),
        4.5,
        (tip_x, tip_y),
        (5.5, 4.0),
        color(c_tip, 0.92),
        color(c_tip, 0.),
    )?;
    fill_radial_glow(
        target,
        rect(tip_x - 2.4, tip_y - 2.4, 4.8, 4.8),
        2.4,
        (tip_x, tip_y),
        (2.2, 2.2),
        color(0xffffff, 0.98),
        color(c_tip, 0.2),
    )?;
    Ok(())
}

macro_rules! d2d_point {
    ($x:expr, $y:expr) => {{
        let mut p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default().startPoint;
        p.X = $x;
        p.Y = $y;
        p
    }};
}

/// Decodes PNG/JPEG creature icon bytes into a compact 32-bit premultiplied BGRA bitmap
/// scaled proportionally to fit `max_side × max_side` using Windows WIC.
pub fn decode_icon_bytes(bytes: &[u8], max_side: u32) -> Option<crate::IconBitmap> {
    if bytes.is_empty() || bytes.len() > 2_800_000 {
        return None;
    }
    let limit = max_side.clamp(8, 128);
    unsafe {
        let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _apt = if hr == RPC_E_CHANGED_MODE {
            None
        } else {
            hr.ok().ok()?;
            Some(Apartment)
        };
        (|| {
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let stream = wic.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let decoder = wic
                .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
                .ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let mut src_w = 0u32;
            let mut src_h = 0u32;
            frame.GetSize(&mut src_w, &mut src_h).ok()?;
            if src_w == 0 || src_h == 0 || src_w > 4096 || src_h > 4096 {
                return None;
            }
            let (dst_w, dst_h) = if src_w > limit || src_h > limit {
                let scale = (limit as f32 / src_w as f32).min(limit as f32 / src_h as f32);
                (
                    ((src_w as f32 * scale).round() as u32).max(1),
                    ((src_h as f32 * scale).round() as u32).max(1),
                )
            } else {
                (src_w, src_h)
            };
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler
                .Initialize(&frame, dst_w, dst_h, WICBitmapInterpolationModeFant)
                .ok()?;
            let converter = wic.CreateFormatConverter().ok()?;
            converter
                .Initialize(
                    &scaler,
                    &GUID_WICPixelFormat32bppPBGRA,
                    WICBitmapDitherTypeNone,
                    None,
                    0.0,
                    WICBitmapPaletteTypeMedianCut,
                )
                .ok()?;
            let stride = dst_w.checked_mul(4)?;
            let total = stride.checked_mul(dst_h)? as usize;
            let mut pixels = vec![0u8; total];
            converter
                .CopyPixels(std::ptr::null(), stride, &mut pixels)
                .ok()?;
            Some(crate::IconBitmap {
                width: dst_w,
                height: dst_h,
                pixels,
            })
        })()
    }
}

fn make_dash_style(d2d: &ID2D1Factory, dashes: &[f32]) -> Result<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 4.0,
        dashStyle: D2D1_DASH_STYLE_CUSTOM,
        dashOffset: 0.0,
    };
    unsafe { d2d.CreateStrokeStyle(&props, Some(dashes)) }
}

fn make_round_stroke_style(d2d: &ID2D1Factory) -> Result<ID2D1StrokeStyle> {
    let props = D2D1_STROKE_STYLE_PROPERTIES {
        startCap: D2D1_CAP_STYLE_ROUND,
        endCap: D2D1_CAP_STYLE_ROUND,
        dashCap: D2D1_CAP_STYLE_ROUND,
        lineJoin: D2D1_LINE_JOIN_ROUND,
        miterLimit: 4.0,
        dashStyle: D2D1_DASH_STYLE_SOLID,
        dashOffset: 0.0,
    };
    unsafe { d2d.CreateStrokeStyle(&props, None) }
}

fn build_smooth_bezier(
    d2d: &ID2D1Factory,
    points: &[(f32, f32)],
    close_baseline: Option<f32>,
) -> Result<ID2D1PathGeometry> {
    unsafe {
        let geom = d2d.CreatePathGeometry()?;
        let sink = geom.Open()?;
        if let Some(&first) = points.first() {
            if let Some(base_y) = close_baseline {
                sink.BeginFigure(d2d_point!(first.0, base_y), D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLine(d2d_point!(first.0, first.1));
            } else {
                sink.BeginFigure(d2d_point!(first.0, first.1), D2D1_FIGURE_BEGIN_HOLLOW);
            }
            for pair in points.windows(2) {
                let p0 = pair[0];
                let p1 = pair[1];
                let mx = (p0.0 + p1.0) * 0.5;
                sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                    point1: d2d_point!(mx, p0.1),
                    point2: d2d_point!(mx, p1.1),
                    point3: d2d_point!(p1.0, p1.1),
                });
            }
            if let Some(base_y) = close_baseline {
                let last = points[points.len() - 1];
                sink.AddLine(d2d_point!(last.0, base_y));
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            } else {
                sink.EndFigure(D2D1_FIGURE_END_OPEN);
            }
        }
        sink.Close()?;
        Ok(geom)
    }
}

fn fill_smooth_trend_area(
    target: &ID2D1RenderTarget,
    d2d: &ID2D1Factory,
    points: &[(f32, f32)],
    baseline_y: f32,
    top_y: f32,
    rgb: u32,
    alpha: f32,
) -> Result<()> {
    if points.len() < 2 {
        return Ok(());
    }
    let geom = build_smooth_bezier(d2d, points, Some(baseline_y))?;
    unsafe {
        let axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: d2d_point!(points[0].0, top_y),
            endPoint: d2d_point!(points[0].0, baseline_y),
        };
        let stops = target.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(rgb, alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.72,
                    color: color(rgb, alpha * 0.25),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(rgb, 0.01),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let brush = target.CreateLinearGradientBrush(&axis, None, &stops)?;
        target.FillGeometry(&geom, &brush, None);
    }
    Ok(())
}

fn stroke_smooth_trend_line(
    target: &ID2D1RenderTarget,
    d2d: &ID2D1Factory,
    points: &[(f32, f32)],
    rgb: u32,
    alpha: f32,
    stroke_width: f32,
    dash: Option<&[f32]>,
) -> Result<()> {
    if points.len() < 2 {
        return Ok(());
    }
    let geom = build_smooth_bezier(d2d, points, None)?;
    let style = match dash {
        Some(pattern) => make_dash_style(d2d, pattern)?,
        None => make_round_stroke_style(d2d)?,
    };
    unsafe {
        let brush = target.CreateSolidColorBrush(&color(rgb, alpha), None)?;
        target.DrawGeometry(&geom, &brush, stroke_width, &style);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_creature_avatar(
    target: &ID2D1RenderTarget,
    panel: &dyn Fn(D2D_RECT_F, f32, D2D1_COLOR_F, D2D1_COLOR_F),
    line: &LinePainter<'_>,
    solid: &dyn Fn(D2D_RECT_F, f32, u32),
    dst: D2D_RECT_F,
    icon: Option<&crate::IconBitmap>,
    accent_rgb: u32,
    light: bool,
    radiant: bool,
    beach: bool,
) -> Result<()> {
    let w = dst.right - dst.left;
    let h = dst.bottom - dst.top;
    let r = (w * 0.26).clamp(3.0, 5.5);
    if radiant {
        fill_radial_glow(
            target,
            rect(dst.left - 2.5, dst.top - 2.5, w + 5.0, h + 5.0),
            r + 2.0,
            (dst.left + w * 0.5, dst.top + h * 0.5),
            (w * 0.72, h * 0.72),
            color(0xe879f9, if light { 0.34 } else { 0.44 }),
            color(0xe879f9, 0.),
        )?;
    }
    panel(
        dst,
        r,
        color(accent_rgb, if radiant { 0.22 } else if light { 0.13 } else { 0.16 }),
        color(accent_rgb, if radiant { 0.68 } else if light { 0.38 } else { 0.36 }),
    );
    if let Some(bmp) = icon.filter(|b| b.width > 0 && b.height > 0 && b.pixels.len() == (b.width * b.height * 4) as usize) {
        let pad = (w * 0.08).max(1.2);
        let avail_w = (w - pad * 2.).max(4.);
        let avail_h = (h - pad * 2.).max(4.);
        let scale = (avail_w / bmp.width as f32).min(avail_h / bmp.height as f32);
        let dw = bmp.width as f32 * scale;
        let dh = bmp.height as f32 * scale;
        let img_rect = rect(
            dst.left + (w - dw) * 0.5,
            dst.top + (h - dh) * 0.5,
            dw,
            dh,
        );
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.,
                dpiY: 96.,
            };
            let d2d_bmp = target.CreateBitmap(
                D2D_SIZE_U {
                    width: bmp.width,
                    height: bmp.height,
                },
                Some(bmp.pixels.as_ptr().cast()),
                bmp.width * 4,
                &props,
            )?;
            target.DrawBitmap(
                &d2d_bmp,
                Some(&img_rect),
                1.0,
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    } else {
        // Minimalist creature vector fallback (shell for beachcombing, fish for fishing).
        let cx = dst.left + w * 0.5;
        let cy = dst.top + h * 0.5;
        let s = (w / 18.0).clamp(0.65, 1.25);
        if beach {
            line(
                &[
                    (cx - 4.2 * s, cy + 1.0 * s),
                    (cx - 2.6 * s, cy - 3.2 * s),
                    (cx, cy - 4.2 * s),
                    (cx + 2.6 * s, cy - 3.2 * s),
                    (cx + 4.2 * s, cy + 1.0 * s),
                    (cx, cy + 3.4 * s),
                    (cx - 4.2 * s, cy + 1.0 * s),
                ],
                accent_rgb,
            );
            line(&[(cx, cy - 3.8 * s), (cx, cy + 2.6 * s)], accent_rgb);
        } else {
            line(
                &[
                    (cx - 4.5 * s, cy),
                    (cx - 1.2 * s, cy - 3.0 * s),
                    (cx + 2.2 * s, cy),
                    (cx - 1.2 * s, cy + 3.0 * s),
                    (cx - 4.5 * s, cy),
                ],
                accent_rgb,
            );
            line(
                &[
                    (cx + 2.2 * s, cy),
                    (cx + 4.6 * s, cy - 2.4 * s),
                    (cx + 4.6 * s, cy + 2.4 * s),
                    (cx + 2.2 * s, cy),
                ],
                accent_rgb,
            );
            solid(
                rect(cx - 2.4 * s, cy - 0.9 * s, 1.6 * s, 1.6 * s),
                0.8 * s,
                accent_rgb,
            );
        }
    }
    Ok(())
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct PaintFactories {
    // COM interfaces must drop before Apartment calls CoUninitialize().
    wic: IWICImagingFactory,
    d2d: ID2D1Factory,
    write: IDWriteFactory,
    _apartment: Option<Apartment>,
}

impl PaintFactories {
    fn create() -> Result<Self> {
        // All COM objects stay on this thread. Balance both S_OK and S_FALSE;
        // an existing apartment of another type is usable without owning it.
        unsafe {
            let hr = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let apartment = if hr == RPC_E_CHANGED_MODE {
                None
            } else {
                hr.ok()?;
                Some(Apartment)
            };
            let wic: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                wic,
                d2d,
                write,
                _apartment: apartment,
            })
        }
    }
}

thread_local! {
    static FACTORIES: std::cell::RefCell<Option<PaintFactories>> = const { std::cell::RefCell::new(None) };
}

pub fn paint(frame: &Capsule, backdrop: Option<&Backdrop>) -> Result<Vec<u8>> {
    let (width, height) = (frame.width, frame.height);
    if !(1..=8192).contains(&width) || !(1..=2048).contains(&height) {
        return Err(E_INVALIDARG.into());
    }
    FACTORIES.with(|slot| {
        let mut cache = slot.borrow_mut();
        if cache.is_none() {
            *cache = Some(PaintFactories::create()?);
        }
        let rendered = {
            let factories = cache.as_ref().expect("paint factories initialized");
            (|| -> Result<Vec<u8>> {
                unsafe {
                    let bitmap = factories.wic.CreateBitmap(
                        width,
                        height,
                        &GUID_WICPixelFormat32bppPBGRA,
                        WICBitmapCacheOnLoad,
                    )?;
                    let dpi = 96. * width as f32 / if frame.compact() { 44. } else { 484. };
                    let target = factories.d2d.CreateWicBitmapRenderTarget(
                        &bitmap,
                        &D2D1_RENDER_TARGET_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: dpi,
                            dpiY: dpi,
                            ..Default::default()
                        },
                    )?;
                    target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    target.BeginDraw();
                    target.Clear(None);
                    let result = header(
                        &target,
                        &factories.d2d,
                        &factories.write,
                        frame,
                        height as f32 * 96. / dpi,
                        backdrop,
                    );
                    target.EndDraw(None, None)?;
                    result?;
                    drop(target);
                    let mut pixels = vec![0; (4 * width * height) as usize];
                    bitmap.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
                    Ok(pixels)
                }
            })()
        };
        if rendered.is_err() {
            *cache = None;
        }
        rendered
    })
}

const LENS_FIRST_X: f32 = 18.5;
const LENS_TODAY_X: f32 = 61.5;
const LENS_Y: f32 = 7.5;
const LENS_W: f32 = 48.0;
const LENS_H: f32 = 27.0;
const LENS_R: f32 = 13.5;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sd_box(px: f32, py: f32, bx: f32, by: f32) -> f32 {
    let dx = px.abs() - bx;
    let dy = py.abs() - by;
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0)
}

fn apple_accent(c: u32) -> u32 {
    match c {
        0x10b981 | 0x2dd4bf | 0x38bdf8 | 0x22d3ee | 0x0d9488 | 0x34d399 => 0x0a84ff,
        0x94a3b8 => 0x98989d,
        _ => c,
    }
}

/// Remaps the legacy slate/teal night palette to Apple's dark appearance palette.
fn apple_dark(c: u32) -> u32 {
    match c {
        0xf1f5f9 => 0xf5f5f7,
        0xe2e8f0 => 0xe5e5ea,
        0xcbd5e1 => 0xaeaeb2,
        0x94a3b8 => 0x98989d,
        0x475569 => 0x6e6e73,
        0x334155 => 0xd1d1d6,
        0x1e293b => 0x2c2c2e,
        0x0f172a => 0x1c1c1e,
        0x0c1424 => 0x151518,
        0x283548 => 0x3a3a3c,
        0x3b4d66 => 0x48484a,
        0x74d4ff => 0x0a84ff,
        0x38bdf8 => 0x0a84ff,
        0x7dd3fc => 0x64d2ff,
        0x4dc8ff => 0x64d2ff,
        0x56deff => 0x64d2ff,
        0x5ee9b5 => 0x0a84ff,
        0x34d399 => 0x0a84ff,
        0x38dbab => 0x5e5ce6,
        0x80e8db => 0x64d2ff,
        0x2dd4bf => 0x64d2ff,
        0x10b981 => 0x0a84ff,
        0x14b8a6 => 0x5e5ce6,
        0x0d9488 => 0x0a84ff,
        0xffd230 => 0xbf5af2,
        0xfbbf24 => 0xbf5af2,
        0xf59e0b => 0xbf5af2,
        0xfef08a => 0xf5f5f7,
        0xfde68a => 0xe5e5ea,
        0xf0abfc => 0xbf5af2,
        0xe879f9 => 0xbf5af2,
        0xc084fc => 0xbf5af2,
        0xd946ef => 0xbf5af2,
        0xd8b4fe => 0xbf5af2,
        0xe9d5ff => 0xe5e5ea,
        0xf5d0fe => 0xe5e5ea,
        0xff849e => 0xff453a,
        0xfb7185 => 0xff453a,
        0xf97373 => 0xff453a,
        _ => c,
    }
}

fn blur_rgb(buf: &mut [[f32; 3]], w: usize, h: usize, r: usize) {
    if r == 0 || w == 0 || h == 0 {
        return;
    }
    let mut tmp = vec![[0.0_f32; 3]; buf.len()];
    let n = (2 * r + 1) as f32;
    for y in 0..h {
        let row = y * w;
        let mut sum = [0.0_f32; 3];
        for k in -(r as isize)..=(r as isize) {
            let xi = k.clamp(0, (w - 1) as isize) as usize;
            let px = buf[row + xi];
            sum[0] += px[0];
            sum[1] += px[1];
            sum[2] += px[2];
        }
        for x in 0..w {
            tmp[row + x] = [sum[0] / n, sum[1] / n, sum[2] / n];
            let out_x = (x as isize - r as isize).clamp(0, (w - 1) as isize) as usize;
            let in_x = (x as isize + r as isize + 1).clamp(0, (w - 1) as isize) as usize;
            let po = buf[row + out_x];
            let pi = buf[row + in_x];
            sum[0] += pi[0] - po[0];
            sum[1] += pi[1] - po[1];
            sum[2] += pi[2] - po[2];
        }
    }
    for x in 0..w {
        let mut sum = [0.0_f32; 3];
        for k in -(r as isize)..=(r as isize) {
            let yi = k.clamp(0, (h - 1) as isize) as usize;
            let px = tmp[yi * w + x];
            sum[0] += px[0];
            sum[1] += px[1];
            sum[2] += px[2];
        }
        for y in 0..h {
            buf[y * w + x] = [sum[0] / n, sum[1] / n, sum[2] / n];
            let out_y = (y as isize - r as isize).clamp(0, (h - 1) as isize) as usize;
            let in_y = (y as isize + r as isize + 1).clamp(0, (h - 1) as isize) as usize;
            let po = tmp[out_y * w + x];
            let pi = tmp[in_y * w + x];
            sum[0] += pi[0] - po[0];
            sum[1] += pi[1] - po[1];
            sum[2] += pi[2] - po[2];
        }
    }
}

/// macOS Tahoe Liquid Glass surface sampled from the real desktop behind the popup.
/// The rounded shell bends the backdrop at its rim, frosts the interior and keeps the
/// selected tab a clearer travelling lens.
fn liquid_glass_surface(f: &Capsule, bg: &Backdrop) -> Option<Vec<u8>> {
    let w = bg.width as usize;
    let h_px = bg.height as usize;
    if w == 0 || h_px == 0 || bg.pixels.len() != w * h_px * 4 {
        return None;
    }
    let scale = w as f32 / 484.0;
    if !(0.25..=10.0).contains(&scale) {
        return None;
    }
    let h_log = h_px as f32 / scale;
    let ds: usize = if w * h_px > 140_000 { 4 } else { 2 };
    let lw = w.div_ceil(ds);
    let lh = h_px.div_ceil(ds);
    let mut low = vec![[0.0_f32; 3]; lw * lh];
    for ly in 0..lh {
        for lx in 0..lw {
            let x0 = lx * ds;
            let x1 = (x0 + ds).min(w);
            let y0 = ly * ds;
            let y1 = (y0 + ds).min(h_px);
            let mut sum = [0.0_f32; 3];
            let mut count = 0.0_f32;
            for yy in y0..y1 {
                for xx in x0..x1 {
                    let i = (yy * w + xx) * 4;
                    sum[0] += bg.pixels[i + 2] as f32;
                    sum[1] += bg.pixels[i + 1] as f32;
                    sum[2] += bg.pixels[i] as f32;
                    count += 1.0;
                }
            }
            low[ly * lw + lx] = [sum[0] / count, sum[1] / count, sum[2] / count];
        }
    }
    let mut main = low.clone();
    let r_main = (((9.0 * scale) / ds as f32).round() as usize).max(1);
    blur_rgb(&mut main, lw, lh, r_main);
    blur_rgb(&mut main, lw, lh, r_main);
    let want_lens = f.theme == "dark" && f.panel.is_none();
    let mut lens_buf = low.clone();
    if want_lens {
        let r_lens = (((2.2 * scale) / ds as f32).round() as usize).max(1);
        blur_rgb(&mut lens_buf, lw, lh, r_lens);
    }
    let sample = |buf: &[[f32; 3]], fx: f32, fy: f32| -> [f32; 3] {
        let sx = ((fx + 0.5) / ds as f32 - 0.5).clamp(0.0, (lw - 1) as f32);
        let sy = ((fy + 0.5) / ds as f32 - 0.5).clamp(0.0, (lh - 1) as f32);
        let x0 = sx.floor() as usize;
        let y0 = sy.floor() as usize;
        let x1 = (x0 + 1).min(lw - 1);
        let y1 = (y0 + 1).min(lh - 1);
        let tx = sx - x0 as f32;
        let ty = sy - y0 as f32;
        let p00 = buf[y0 * lw + x0];
        let p10 = buf[y0 * lw + x1];
        let p01 = buf[y1 * lw + x0];
        let p11 = buf[y1 * lw + x1];
        let mut out = [0.0_f32; 3];
        for c in 0..3 {
            out[c] = (p00[c] * (1.0 - tx) + p10[c] * tx) * (1.0 - ty)
                + (p01[c] * (1.0 - tx) + p11[c] * tx) * ty;
        }
        out
    };

    let hx = 242.0_f32;
    let hy = h_log * 0.5;
    let radius = 26.0_f32.min(hx).min(hy);
    let min_half = 60.0_f32.min(hx).min(hy);
    let strength = 0.26_f32;
    let lens_x = if f.today { LENS_TODAY_X } else { LENS_FIRST_X };
    let lens_cx = lens_x + LENS_W * 0.5;
    let lens_cy = LENS_Y + LENS_H * 0.5;
    let lens_min = LENS_W.min(LENS_H) * 0.5;

    let mut out = vec![0u8; w * h_px * 4];
    for y in 0..h_px {
        let ly = (y as f32 + 0.5) / scale;
        for x in 0..w {
            let lx = (x as f32 + 0.5) / scale;
            let px = lx - hx;
            let py = ly - hy;
            let d = sd_box(px, py, hx - radius, hy - radius) - radius;
            let cover = (0.5 - d * scale).clamp(0.0, 1.0);
            if cover <= 0.0 {
                continue;
            }
            let ratio = (1.0 - d.abs() / min_half).clamp(0.0, 1.0);
            let len = (px * px + py * py).sqrt().max(0.0001);
            let k = strength * ratio.powi(8) * smoothstep(1.5, -0.5, d);
            let ox = -(px / len) * k * min_half * scale;
            let oy = -(py / len) * k * min_half * scale;
            let col = sample(&main, x as f32 - ox, y as f32 - oy);
            let luma = 0.2126 * col[0] + 0.7152 * col[1] + 0.0722 * col[2];
            let sat = 1.45_f32;
            let bright = 0.86_f32;
            let mut rc = (luma + (col[0] - luma) * sat) * bright;
            let mut gc = (luma + (col[1] - luma) * sat) * bright;
            let mut bc = (luma + (col[2] - luma) * sat) * bright;
            let t = (ly / h_log).clamp(0.0, 1.0);
            let tint_r = 44.0 + (20.0 - 44.0) * t;
            let tint_g = 46.0 + (22.0 - 46.0) * t;
            let tint_b = 55.0 + (30.0 - 55.0) * t;
            let adapt = ((luma / 255.0 - 0.30) * 0.45).clamp(0.0, 0.24);
            let tint_a = (0.42 + 0.03 * t + adapt).min(0.72);
            rc = rc * (1.0 - tint_a) + tint_r * tint_a;
            gc = gc * (1.0 - tint_a) + tint_g * tint_a;
            bc = bc * (1.0 - tint_a) + tint_b * tint_a;
            if want_lens {
                let lpx = lx - lens_cx;
                let lpy = ly - lens_cy;
                let ld = sd_box(
                    lpx,
                    lpy,
                    LENS_W * 0.5 - LENS_R,
                    LENS_H * 0.5 - LENS_R,
                ) - LENS_R;
                let lcov = (0.5 - ld * scale).clamp(0.0, 1.0);
                if lcov > 0.0 {
                    let lr = (1.0 - ld.abs() / lens_min).clamp(0.0, 1.0);
                    let llen = (lpx * lpx + lpy * lpy).sqrt().max(0.0001);
                    let lk = 0.34 * lr.powi(8) * smoothstep(1.5, -0.5, ld);
                    let lox = -(lpx / llen) * lk * lens_min * scale;
                    let loy = -(lpy / llen) * lk * lens_min * scale;
                    let lcol = sample(&lens_buf, x as f32 - lox, y as f32 - loy);
                    let ll = 0.2126 * lcol[0] + 0.7152 * lcol[1] + 0.0722 * lcol[2];
                    let lt = 0.08_f32;
                    let lr_c = ((ll + (lcol[0] - ll) * 1.35) * 0.95) * (1.0 - lt) + 32.0 * lt;
                    let lg_c = ((ll + (lcol[1] - ll) * 1.35) * 0.95) * (1.0 - lt) + 34.0 * lt;
                    let lb_c = ((ll + (lcol[2] - ll) * 1.35) * 0.95) * (1.0 - lt) + 42.0 * lt;
                    let mix = lcov * 0.96;
                    rc = rc * (1.0 - mix) + lr_c * mix;
                    gc = gc * (1.0 - mix) + lg_c * mix;
                    bc = bc * (1.0 - mix) + lb_c * mix;
                }
            }
            let idx = (y * w + x) * 4;
            out[idx] = (bc.clamp(0.0, 255.0) * cover) as u8;
            out[idx + 1] = (gc.clamp(0.0, 255.0) * cover) as u8;
            out[idx + 2] = (rc.clamp(0.0, 255.0) * cover) as u8;
            out[idx + 3] = (255.0 * cover) as u8;
        }
    }
    Some(out)
}

fn dark_glass_rim(target: &ID2D1RenderTarget, f: &Capsule, h: f32, with_lens: bool) -> Result<()> {
    let shell = D2D1_ROUNDED_RECT {
        rect: rect(0.5, 0.5, 483., h - 1.),
        radiusX: 26.,
        radiusY: 26.,
    };
    unsafe {
        if f.danger {
            target.DrawRoundedRectangle(
                &shell,
                &target.CreateSolidColorBrush(&color(0xfb7185, 0.78), None)?,
                1.,
                None,
            );
        } else {
            let mut edge_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
            edge_axis.startPoint.X = 0.;
            edge_axis.startPoint.Y = 0.;
            edge_axis.endPoint.X = 483.;
            edge_axis.endPoint.Y = h;
            let edge_stops = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: color(0xffffff, 0.74),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.18,
                        color: color(0xffffff, 0.26),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.44,
                        color: color(0xffffff, 0.06),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.68,
                        color: color(0xffffff, 0.05),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: color(0xffffff, 0.38),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let edge_brush = target.CreateLinearGradientBrush(&edge_axis, None, &edge_stops)?;
            target.DrawRoundedRectangle(&shell, &edge_brush, 1., None);
        }
        let rim_alpha = 0.60_f32;
        let mut rim_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
        rim_axis.startPoint.X = 36.;
        rim_axis.startPoint.Y = 1.5;
        rim_axis.endPoint.X = 448.;
        rim_axis.endPoint.Y = 1.5;
        let rim_stops = target.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(0xffffff, 0.),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.25,
                    color: color(0xffffff, rim_alpha * 0.7),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.5,
                    color: color(0xffffff, rim_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.75,
                    color: color(0xffffff, rim_alpha * 0.7),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(0xffffff, 0.),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let rim_brush = target.CreateLinearGradientBrush(&rim_axis, None, &rim_stops)?;
        target.FillRectangle(&rect(36., 1.0, 412., 1.1), &rim_brush);
        if with_lens {
            let lens_x = if f.today { LENS_TODAY_X } else { LENS_FIRST_X };
            let lens = D2D1_ROUNDED_RECT {
                rect: rect(lens_x, LENS_Y, LENS_W, LENS_H),
                radiusX: LENS_R,
                radiusY: LENS_R,
            };
            let mut lens_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
            lens_axis.startPoint.X = lens_x;
            lens_axis.startPoint.Y = LENS_Y;
            lens_axis.endPoint.X = lens_x + LENS_W * 0.35;
            lens_axis.endPoint.Y = LENS_Y + LENS_H;
            let lens_stops = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: color(0xffffff, 0.88),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.45,
                        color: color(0xffffff, 0.28),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: color(0xffffff, 0.42),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let lens_brush = target.CreateLinearGradientBrush(&lens_axis, None, &lens_stops)?;
            target.DrawRoundedRectangle(&lens, &lens_brush, 1., None);
        }
    }
    Ok(())
}

fn glass(
    target: &ID2D1RenderTarget,
    f: &Capsule,
    h: f32,
    backdrop: Option<&Backdrop>,
) -> Result<()> {
    if f.theme == "dark" && !f.compact() {
        if let Some(bg) = backdrop {
            if bg.width == f.width && bg.height == f.height {
                if let Some(surface) = liquid_glass_surface(f, bg) {
                    unsafe {
                        let props = D2D1_BITMAP_PROPERTIES {
                            pixelFormat: D2D1_PIXEL_FORMAT {
                                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                            },
                            dpiX: 96.,
                            dpiY: 96.,
                        };
                        let bitmap = target.CreateBitmap(
                            D2D_SIZE_U {
                                width: f.width,
                                height: f.height,
                            },
                            Some(surface.as_ptr().cast()),
                            f.width * 4,
                            &props,
                        )?;
                        target.DrawBitmap(
                            &bitmap,
                            Some(&rect(0., 0., 484., h)),
                            1.,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                    dark_glass_rim(target, f, h, f.panel.is_none())?;
                    return Ok(());
                }
            }
        }
    }
    let a = f.opacity.clamp(0.45, 0.95);
    let theme = f.theme.as_str();
    let (angle, base, end, edge) = match theme {
        "light" => (
            25_f32,
            0xf7faff,
            color(0xebf3fd, a * 0.96),
            color(0xffffff, 0.86),
        ),
        "aurora" => (35., 0x141a36, color(0x0c2436, a), color(0xa5b4fc, 0.34)),
        // macOS Tahoe Liquid Glass, dark appearance: smoky translucent pane.
        _ => (
            25.,
            0x2c2c32,
            color(0x121216, a * 0.88),
            color(0xffffff, 0.22),
        ),
    };
    let edge = if f.danger {
        color(
            if f.theme == "light" {
                0xf43f5e
            } else {
                0xfb7185
            },
            0.78,
        )
    } else {
        edge
    };
    let top_alpha = if theme == "dark" { a * 0.80 } else { a };
    let mut stops = vec![D2D1_GRADIENT_STOP {
        position: 0.,
        color: color(base, top_alpha),
    }];
    if f.theme == "aurora" {
        stops.push(D2D1_GRADIENT_STOP {
            position: 0.5,
            color: color(0x1a1438, a * 0.96),
        })
    }
    stops.push(D2D1_GRADIENT_STOP {
        position: 1.,
        color: end,
    });
    let (x, y) = angle.to_radians().sin_cos();
    let length = 242. * x + h * 0.5 * y;
    let mut axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
    axis.startPoint.X = 242. - length * x;
    axis.startPoint.Y = h * 0.5 - length * y;
    axis.endPoint.X = 242. + length * x;
    axis.endPoint.Y = h * 0.5 + length * y;
    let shell = D2D1_ROUNDED_RECT {
        rect: rect(0.5, 0.5, 483., h - 1.),
        radiusX: 26.,
        radiusY: 26.,
    };
    unsafe {
        let stops =
            target.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
        let brush = target.CreateLinearGradientBrush(&axis, None, &stops)?;
        target.FillRoundedRectangle(&shell, &brush);
        if f.panel.is_none() {
            // Keep the material's reflections inside the rounded shell.
            let fade = |rgb, alpha| {
                target.CreateGradientStopCollection(
                    &[
                        D2D1_GRADIENT_STOP {
                            position: 0.,
                            color: color(rgb, alpha),
                        },
                        D2D1_GRADIENT_STOP {
                            position: 1.,
                            color: color(rgb, 0.),
                        },
                    ],
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                )
            };
            let (sx, sy) = 62_f32.to_radians().sin_cos();
            let span = 484. * sx + h * sy;
            let mut sheen = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
            sheen.endPoint.X = span * 0.38 * sx;
            sheen.endPoint.Y = span * 0.38 * sy;
            target.FillRoundedRectangle(
                &shell,
                &target.CreateLinearGradientBrush(&sheen, None, &fade(0xffffff, 1. / 15.)?)?,
            );
            if theme == "dark" && !f.danger {
                // Neutral fallback reflections when no screen backdrop is available.
                for (x, y, rx, ry, rgb, alpha) in [
                    (48.0, 2.0, 190.0, 92.0, 0xc7d2e3, 0.08),
                    (435.0, h - 1.0, 165.0, 58.0, 0xa6b3c9, 0.06),
                ] {
                    let mut glow = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        radiusX: rx,
                        radiusY: ry,
                        ..Default::default()
                    };
                    glow.center.X = x;
                    glow.center.Y = y;
                    target.FillRoundedRectangle(
                        &shell,
                        &target.CreateRadialGradientBrush(&glow, None, &fade(rgb, alpha)?)?,
                    );
                }
            } else {
                let tint = match (f.danger, theme) {
                    (true, _) => 0xfb7185,
                    (_, "light") => 0x1899d4,
                    (_, "aurora") => 0xa793ff,
                    _ => 0x63d3ff,
                };
                for (x, y, rx, ry, alpha) in [
                    (48.4, 1., 175., 90., 0.13),
                    (435.6, h - 1., 160., 58., 0.09),
                ] {
                    let mut glow = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        radiusX: rx,
                        radiusY: ry,
                        ..Default::default()
                    };
                    glow.center.X = x;
                    glow.center.Y = y;
                    target.FillRoundedRectangle(
                        &shell,
                        &target.CreateRadialGradientBrush(&glow, None, &fade(tint, alpha)?)?,
                    );
                }
            }
        }
        if theme == "dark" && !f.danger {
            let mut edge_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
            edge_axis.startPoint.X = 0.;
            edge_axis.startPoint.Y = 0.;
            edge_axis.endPoint.X = 483.;
            edge_axis.endPoint.Y = h;
            let edge_stops = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: color(0xffffff, 0.74),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.18,
                        color: color(0xffffff, 0.26),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.44,
                        color: color(0xffffff, 0.06),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.68,
                        color: color(0xffffff, 0.05),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: color(0xffffff, 0.38),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let edge_brush = target.CreateLinearGradientBrush(&edge_axis, None, &edge_stops)?;
            target.DrawRoundedRectangle(&shell, &edge_brush, 1., None);
        } else {
            target.DrawRoundedRectangle(
                &shell,
                &target.CreateSolidColorBrush(&edge, None)?,
                1.,
                None,
            );
        }
        // Top specular highlight along the upper glass rim.
        let rim_alpha = match theme {
            "light" => 0.92,
            "dark" => 0.60,
            _ => 0.34,
        };
        let mut rim_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
        rim_axis.startPoint.X = 36.;
        rim_axis.startPoint.Y = 1.5;
        rim_axis.endPoint.X = 448.;
        rim_axis.endPoint.Y = 1.5;
        let rim_stops = target.CreateGradientStopCollection(
            &[
                D2D1_GRADIENT_STOP {
                    position: 0.,
                    color: color(0xffffff, 0.),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.25,
                    color: color(0xffffff, rim_alpha * 0.7),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.5,
                    color: color(0xffffff, rim_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.75,
                    color: color(0xffffff, rim_alpha * 0.7),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.,
                    color: color(0xffffff, 0.),
                },
            ],
            D2D1_GAMMA_2_2,
            D2D1_EXTEND_MODE_CLAMP,
        )?;
        let rim_brush = target.CreateLinearGradientBrush(&rim_axis, None, &rim_stops)?;
        target.FillRectangle(&rect(36., 1.0, 412., 1.1), &rim_brush);
    }
    Ok(())
}

fn header(
    target: &ID2D1RenderTarget,
    d2d: &ID2D1Factory,
    write: &IDWriteFactory,
    f: &Capsule,
    h: f32,
    backdrop: Option<&Backdrop>,
) -> Result<()> {
    if !f.compact() {
        glass(target, f, h, backdrop)?;
    }
    let light = f.theme == "light";
    let pick = |day, night| {
        if light {
            day
        } else if f.theme == "dark" {
            apple_dark(night)
        } else {
            night
        }
    };
    let ink = pick(0x0f172a, 0xf1f5f9);
    let muted = pick(0x64748b, 0x94a3b8);
    let sky = pick(0x0084d1, 0x74d4ff);
    let green = pick(0x009966, 0x5ee9b5);
    let amber = pick(0xe17100, 0xffd230);
    let brush = unsafe { target.CreateSolidColorBrush(&color(ink, 1.), None)? };
    let panel = |rect, r, fill: D2D1_COLOR_F, edge: D2D1_COLOR_F| unsafe {
        let shape = D2D1_ROUNDED_RECT {
            rect,
            radiusX: r,
            radiusY: r,
        };
        brush.SetColor(&fill);
        target.FillRoundedRectangle(&shape, &brush);
        if edge.a > 0. {
            brush.SetColor(&edge);
            target.DrawRoundedRectangle(&shape, &brush, 1., None);
        }
    };
    let solid = |area, r, rgb| panel(area, r, color(rgb, 1.), color(0, 0.));
    let text_align =
        |s: &str, area: D2D_RECT_F, size, weight, rgb, alpha: f32, align: DWRITE_TEXT_ALIGNMENT| -> Result<()> {
            if s.is_empty() {
                return Ok(());
            }
            unsafe {
                let format = write.CreateTextFormat(
                    if f.theme == "dark" {
                        w!("Segoe UI Variable Display")
                    } else {
                        w!("Microsoft YaHei UI")
                    },
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("zh-CN"),
                )?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let ellipsis = write.CreateEllipsisTrimmingSign(&format)?;
                format.SetTrimming(
                    &DWRITE_TRIMMING {
                        granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                        ..Default::default()
                    },
                    &ellipsis,
                )?;
                format.SetTextAlignment(align)?;
                brush.SetColor(&color(rgb, alpha));
                target.DrawText(
                    &s.encode_utf16().collect::<Vec<_>>(),
                    &format,
                    &area,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            }
            Ok(())
        };
    let text = |s: &str, area: D2D_RECT_F, size, weight, rgb, center: bool| -> Result<()> {
        text_align(
            s,
            area,
            size,
            weight,
            rgb,
            1.,
            if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            },
        )
    };
    let text_right = |s: &str, area: D2D_RECT_F, size, weight, rgb| -> Result<()> {
        text_align(
            s,
            area,
            size,
            weight,
            rgb,
            1.,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )
    };
    let text_a = |s: &str,
                  area: D2D_RECT_F,
                  size: f32,
                  weight: DWRITE_FONT_WEIGHT,
                  rgb: u32,
                  alpha: f32,
                  center: bool|
     -> Result<()> {
        text_align(
            s,
            area,
            size,
            weight,
            rgb,
            alpha,
            if center {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            },
        )
    };
    let text_right_a = |s: &str,
                        area: D2D_RECT_F,
                        size: f32,
                        weight: DWRITE_FONT_WEIGHT,
                        rgb: u32,
                        alpha: f32|
     -> Result<()> {
        text_align(
            s,
            area,
            size,
            weight,
            rgb,
            alpha,
            DWRITE_TEXT_ALIGNMENT_TRAILING,
        )
    };
    let line = |points: &[(f32, f32)], rgb| unsafe {
        brush.SetColor(&color(rgb, 1.));
        for pair in points.windows(2) {
            let mut segment = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
            (segment.startPoint.X, segment.startPoint.Y) = pair[0];
            (segment.endPoint.X, segment.endPoint.Y) = pair[1];
            target.DrawLine(segment.startPoint, segment.endPoint, &brush, 1.35, None);
        }
    };
    let bold = DWRITE_FONT_WEIGHT_BOLD;
    let medium = DWRITE_FONT_WEIGHT_MEDIUM;
    let semibold = DWRITE_FONT_WEIGHT_SEMI_BOLD;
    if f.compact() {
        let dot_accent = if f.theme == "dark" {
            apple_accent(f.accent)
        } else {
            f.accent
        };
        panel(
            rect(1., 1., 42., 42.),
            21.,
            color(pick(0xf7faff, 0x152236), f.opacity),
            color(muted, 0.28),
        );
        panel(
            rect(14., 14., 16., 16.),
            8.,
            color(dot_accent, 1.),
            color(0, 0.),
        );
        return Ok(());
    }
    if let Some(drawer) = &f.drawer {
        draw_drawer(
            &DrawerPaint {
                target,
                d2d,
                h,
                light,
                pick: &pick,
                panel: &panel,
                solid: &solid,
                line: &line,
                text: &text,
                text_right: &text_right,
                bold,
                medium,
                ink,
                muted,
                sky,
                green,
                amber,
                surface: pick(0xffffff, 0x1e293b),
                border: if f.theme == "dark" {
                    color(0xffffff, 0.10)
                } else {
                    color(muted, 0.23)
                },
                y: drawer.top as f32,
                fish: !drawer.debug && drawer.controls.len() == 4,
                apple: f.theme == "dark",
                beach: f.scene == "beachcombing",
            },
            drawer,
            f,
        )?;
    }
    if let Some(panel_kind) = &f.panel {
        let accent = if f.theme == "dark" {
            apple_accent(f.accent)
        } else {
            f.accent
        };
        panel(rect(14., 12., 9., 9.), 4.5, color(accent, 1.), color(0, 0.));
        text(&f.session, rect(31., 5., 306., 23.), 12., bold, ink, false)?;
        if !f.locked {
            line(&[(433., 17.), (433., 12.), (439., 12.), (439., 14.)], muted);
            panel(
                rect(431., 17., 11., 7.),
                2.,
                color(muted, 0.6),
                color(0, 0.),
            );
        }
        if f.locked {
            panel(rect(432., 16., 10., 8.), 2., color(muted, 1.), color(0, 0.));
            line(&[(434., 16.), (434., 12.), (440., 12.), (440., 16.)], muted);
        }
        if f.drawer.is_some() {
            line(&[(453., 18.), (457., 14.), (461., 18.)], muted);
        } else {
            line(&[(453., 14.), (457., 18.), (461., 14.)], muted);
        }
        match panel_kind {
            crate::Panel::Harvest { metrics } => {
                text(
                    &f.status,
                    rect(350., 6., 76., 21.),
                    10.,
                    medium,
                    accent,
                    true,
                )?;
                for (i, (label, value)) in metrics.iter().take(5).enumerate() {
                    let x = 14. + i as f32 * 92.;
                    text(label, rect(x, 32., 88., 16.), 10., medium, muted, false)?;
                    text(
                        value,
                        rect(x, 49., 88., 20.),
                        14.,
                        bold,
                        [accent, ink, 0xc084fc, amber, 0xf472b6][i],
                        false,
                    )?;
                }
            }
            crate::Panel::Debug { rows } => {
                text(
                    &f.detail,
                    rect(16., 27., 452., 20.),
                    11.,
                    medium,
                    muted,
                    false,
                )?;
                text(
                    &f.status,
                    rect(16., 48., 452., 19.),
                    10.,
                    bold,
                    accent,
                    false,
                )?;
                for (i, (entry, issue)) in rows.iter().enumerate() {
                    text(
                        entry,
                        rect(16., 73. + i as f32 * 22., 452., 21.),
                        10.,
                        medium,
                        if *issue { 0xfb7185 } else { ink },
                        false,
                    )?;
                }
            }
        }
        return Ok(());
    }
    if f.theme == "dark" {
        // macOS Liquid Glass: one continuous pane. The refracted surface is painted by
        // glass(); this block only lays out Apple-style monochrome content on top.
        let stroke = |points: &[(f32, f32)], rgb: u32, alpha: f32, width: f32| unsafe {
            brush.SetColor(&color(rgb, alpha));
            for pair in points.windows(2) {
                let mut segment = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
                (segment.startPoint.X, segment.startPoint.Y) = pair[0];
                (segment.endPoint.X, segment.endPoint.Y) = pair[1];
                target.DrawLine(segment.startPoint, segment.endPoint, &brush, width, None);
            }
        };
        let glass_circle = |area: D2D_RECT_F| -> Result<()> {
            fill_linear_rect(
                target,
                area,
                15.,
                &[
                    (0., color(0xffffff, 0.15)),
                    (1., color(0xffffff, 0.045)),
                ],
                true,
            )?;
            panel(area, 15., color(0, 0.), color(0xffffff, 0.22));
            Ok(())
        };
        let lens_x = if f.today { LENS_TODAY_X } else { LENS_FIRST_X };

        // Segmented control track, clear travelling lens sheen, and labels.
        panel(
            rect(18., 9., 92., 24.),
            12.,
            color(0x767680, 0.24),
            color(0xffffff, 0.10),
        );
        fill_linear_rect(
            target,
            rect(lens_x, LENS_Y, LENS_W, LENS_H),
            LENS_R,
            &[
                (0., color(0xffffff, 0.10)),
                (1., color(0xffffff, 0.02)),
            ],
            true,
        )?;
        for (today, label, cx) in [(false, "本次", 42.5_f32), (true, "今日", 85.5_f32)] {
            let selected = f.today == today;
            text_a(
                label,
                rect(cx - 21.5, 11., 43., 20.),
                10.5,
                if selected { semibold } else { medium },
                0xffffff,
                if selected { 0.98 } else { 0.58 },
                true,
            )?;
        }

        // Scene caption and right-side status cluster.
        text_a(
            &f.session,
            rect(112., 9., 176., 24.),
            10.5,
            medium,
            0xf0f4fa,
            0.64,
            true,
        )?;
        let dot_reserved = f.show_dot;
        let delta_right = if dot_reserved { 378. } else { 392. };
        if !f.delta.is_empty() {
            let negative = f.delta.contains('-');
            text_right_a(
                &f.delta,
                rect(delta_right - 100., 9., 100., 24.),
                9.5,
                semibold,
                if negative { 0xff453a } else { 0xf5f5f7 },
                if negative { 0.92 } else { 0.86 },
            )?;
        }
        if dot_reserved {
            let dc = if f.accent != 0 && f.accent != 0x94a3b8 {
                0x0a84ff
            } else {
                0x98989d
            };
            panel(
                rect(387., 17.5, 7., 7.),
                3.5,
                color(dc, 0.95),
                color(0xffffff, 0.35),
            );
        }
        glass_circle(rect(400., 3., 30., 30.))?;
        glass_circle(rect(436., 3., 30., 30.))?;
        if f.locked {
            panel(
                rect(400., 3., 30., 30.),
                15.,
                color(0xffffff, 0.12),
                color(0xffffff, 0.32),
            );
        }
        let lock_rgb = 0xf5f5f7;
        let lock_alpha = if f.locked { 0.98 } else { 0.90 };
        panel(
            rect(411.6, 17.4, 6.8, 4.4),
            1.2,
            color(0, 0.),
            color(lock_rgb, lock_alpha),
        );
        stroke(
            &[
                (413.3, 17.4),
                (413.3, 15.4),
                (414.2, 14.6),
                (415.8, 14.6),
                (416.7, 15.4),
                (416.7, if f.locked { 17.4 } else { 16.4 }),
            ],
            lock_rgb,
            lock_alpha,
            1.15,
        );
        let (chevron_side_y, chevron_tip_y) = if f.drawer.is_some() {
            (19.2, 16.9)
        } else {
            (16.9, 19.2)
        };
        stroke(
            &[
                (448.6, chevron_side_y),
                (451., chevron_tip_y),
                (453.4, chevron_side_y),
            ],
            0xf5f5f7,
            0.88,
            1.25,
        );

        // Four-column metrics, all monochrome: hierarchy comes from size and opacity.
        let columns = [18.0_f32, 136.0, 246.0, 356.0];
        let widths = [116.0_f32, 104.0, 104.0, 110.0];
        for (i, column) in columns.iter().enumerate() {
            text_a(
                &f.labels[i],
                rect(*column, 37., widths[i], 13.),
                10.,
                medium,
                0xf0f4fa,
                0.58,
                false,
            )?;
        }
        let measure = |s: &str, size: f32| -> f32 {
            s.chars()
                .map(|c| match c {
                    '.' | ',' | ':' => size * 0.28,
                    '—' => size * 0.90,
                    c if c.is_ascii() => size * 0.60,
                    _ => size * 0.62,
                })
                .sum::<f32>()
        };

        let catch_value = &f.values[0];
        let split = catch_value.find(|c: char| c.is_alphabetic());
        let (raw_number, raw_unit) = catch_value.split_at(split.unwrap_or(catch_value.len()));
        let number = raw_number.trim_end();
        let unit = raw_unit.trim();
        let number_width = measure(number, 30.);
        text_a(
            number,
            rect(18., 49., widths[0], 34.),
            30.,
            semibold,
            0xffffff,
            0.98,
            false,
        )?;
        if !unit.is_empty() {
            text_a(
                unit,
                rect(18. + number_width + 3., 64., 36., 14.),
                10.,
                medium,
                0xf0f4fa,
                0.50,
                false,
            )?;
        }

        for (i, rgb, alpha) in [(1usize, 0xffffff, 0.98_f32), (2, 0xf0f4fa, 0.66)] {
            let value = &f.values[i];
            let split = value.find('/');
            let (raw_number, raw_unit) = value.split_at(split.unwrap_or(value.len()));
            let number = raw_number.trim_end();
            let unit = raw_unit.trim();
            let number_width = measure(number, 16.);
            text_a(
                number,
                rect(columns[i], 52., widths[i], 23.),
                16.,
                semibold,
                rgb,
                alpha,
                false,
            )?;
            if !unit.is_empty() {
                text_a(
                    unit,
                    rect(columns[i] + number_width + 2., 59., 30., 14.),
                    9.5,
                    medium,
                    0xf0f4fa,
                    0.45,
                    false,
                )?;
            }
        }
        let revenue = &f.values[3];
        let unpriced = revenue.is_empty() || revenue.trim() == "—";
        text_a(
            revenue,
            rect(columns[3], 52., widths[3], 23.),
            16.,
            semibold,
            0xf5f5f7,
            if unpriced { 0.45 } else { 0.98 },
            false,
        )?;

        // Footer: hairline, neutral status dot, status text, latest catch, version.
        let mut rule_axis = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES::default();
        rule_axis.startPoint.X = 18.;
        rule_axis.startPoint.Y = 86.5;
        rule_axis.endPoint.X = 466.;
        rule_axis.endPoint.Y = 86.5;
        unsafe {
            let rule_stops = target.CreateGradientStopCollection(
                &[
                    D2D1_GRADIENT_STOP {
                        position: 0.,
                        color: color(0xffffff, 0.),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.1,
                        color: color(0xffffff, 0.19),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.9,
                        color: color(0xffffff, 0.19),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.,
                        color: color(0xffffff, 0.),
                    },
                ],
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            )?;
            let rule_brush = target.CreateLinearGradientBrush(&rule_axis, None, &rule_stops)?;
            target.FillRectangle(&rect(18., 86., 448., 1.), &rule_brush);
        }
        let dot_rgb = if f.danger {
            0xff453a
        } else if f.progress > 0. || (f.accent != 0 && f.accent != 0x94a3b8) {
            0x0a84ff
        } else {
            0x98989d
        };
        panel(
            rect(15.5, 93.5, 11., 11.),
            5.5,
            color(0, 0.),
            color(dot_rgb, 0.20),
        );
        panel(
            rect(18., 96., 6., 6.),
            3.,
            color(dot_rgb, 0.95),
            color(0, 0.),
        );
        let status_width = f
            .status
            .chars()
            .map(|c| if c.is_ascii() { 5.8 } else { 10.5 })
            .sum::<f32>()
            + 1.;
        text_a(
            &f.status,
            rect(31., 92., 170., 14.),
            10.5,
            semibold,
            0xf5f5f7,
            0.92,
            false,
        )?;
        let (detail, _meta) = f.detail.rsplit_once("  ").unwrap_or((&f.detail, ""));
        let detail_right = if f.version.is_empty() { 466. } else { 392. };
        let detail_x = 31. + status_width + 7.;
        if !detail.is_empty() && detail_x + 12. < detail_right {
            text_a(
                detail,
                rect(detail_x, 92., detail_right - detail_x, 14.),
                10.5,
                medium,
                0xf0f4fa,
                0.64,
                false,
            )?;
        }
        if !f.version.is_empty() {
            text_right_a(
                &f.version,
                rect(372., 92., 94., 14.),
                9.,
                medium,
                0xf0f4fa,
                0.34,
            )?;
        }
        if f.progress > 0. {
            draw_fluid_progress(
                target,
                24.,
                109.,
                436.,
                2.8,
                f.progress,
                f.shimmer,
                0,
                f.danger,
                false,
            )?;
        }
        return Ok(());
    }
    let tint = pick(0x0f172a, 0xffffff);
    panel(
        rect(15., 9., 76., 19.),
        9.5,
        color(tint, 0.06),
        color(pick(0xcbd5e1, 0xffffff), if light { 0.8 } else { 0.14 }),
    );
    for (today, label, x) in [(false, "本次", 17.), (true, "今日", 53.)] {
        let area = rect(x, 11., 36., 15.);
        let selected = f.today == today;
        if selected {
            fill_linear_rect(
                target,
                area,
                7.5,
                &[
                    (0., color(pick(0x0284c7, 0x0ea5e9), 1.)),
                    (1., color(pick(0x38bdf8, 0x7dd3fc), 1.)),
                ],
                false,
            )?;
        }
        text(
            label,
            area,
            9.5,
            bold,
            if selected {
                pick(0xffffff, 0x020617)
            } else {
                pick(0x475569, 0xcbd5e1)
            },
            true,
        )?;
    }
    let mut right = 469.;
    for (s, rgb) in [
        (
            &f.delta,
            if f.delta.contains('-') {
                pick(0xbe123c, 0xfda4af)
            } else {
                green
            },
        ),
        (&f.version, pick(0x4338ca, 0xc7d2fe)),
    ] {
        if s.is_empty() {
            continue;
        }
        let w = (s
            .chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9. })
            .sum::<f32>()
            + 13.)
            .min(104.);
        let area = rect(right - w, 11., w, 15.);
        panel(area, 7.5, color(rgb, 0.14), color(rgb, 0.25));
        text(s, area, 8.5, bold, rgb, true)?;
        right -= w + 6.;
    }
    text(
        &f.session,
        rect(
            (right - 9.5 * f.session.chars().count() as f32).max(98.),
            9.,
            (right - 98.).min(9.5 * f.session.chars().count() as f32 + 1.),
            19.,
        ),
        9.5,
        medium,
        muted,
        true,
    )?;

    let emblem_tint = if f.scene == "beachcombing" {
        pick(0x0d9488, 0x2dd4bf)
    } else {
        sky
    };
    let emblem_rect = rect(15., 34., 32., 32.);
    fill_linear_rect(
        target,
        emblem_rect,
        11.,
        &[
            (0., color(emblem_tint, if light { 0.20 } else { 0.22 })),
            (1., color(sky, if light { 0.08 } else { 0.09 })),
        ],
        true,
    )?;
    fill_radial_glow(
        target,
        emblem_rect,
        11.,
        (31., 44.),
        (18., 16.),
        color(emblem_tint, if light { 0.16 } else { 0.24 }),
        color(emblem_tint, 0.),
    )?;
    panel(emblem_rect, 11., color(0, 0.), color(emblem_tint, 0.42));
    if f.scene == "beachcombing" {
        // Minimalist scallop shell emblem mirroring the fish glyph's crisp line-art style.
        line(
            &[
                (27.5, 55.5),
                (34.5, 55.5),
                (34.0, 53.5),
                (38.0, 50.0),
                (37.0, 46.2),
                (34.0, 44.3),
                (31.0, 43.8),
                (28.0, 44.3),
                (25.0, 46.2),
                (24.0, 50.0),
                (28.0, 53.5),
                (27.5, 55.5),
            ],
            emblem_tint,
        );
        line(&[(31.0, 53.5), (31.0, 44.0)], emblem_tint);
        line(&[(30.2, 53.5), (27.2, 45.2)], emblem_tint);
        line(&[(31.8, 53.5), (34.8, 45.2)], emblem_tint);
    } else {
        line(
            &[
                (27., 50.),
                (30., 47.),
                (33., 46.),
                (36., 47.5),
                (38., 50.),
                (36., 52.5),
                (33., 54.),
                (30., 53.),
                (27., 50.),
                (24., 47.),
                (24., 53.),
                (27., 50.),
            ],
            sky,
        );
        line(&[(33., 46.), (32., 50.), (33., 54.)], sky);
        solid(rect(34.5, 48.5, 1.5, 1.5), 0.75, sky);
    }
    fill_radial_glow(
        target,
        rect(36., 55., 16., 16.),
        8.,
        (44., 63.),
        (7., 7.),
        color(f.accent, 0.45),
        color(f.accent, 0.),
    )?;
    panel(
        rect(40., 59., 8., 8.),
        4.,
        color(f.accent, 1.),
        color(0xffffff, 0.65),
    );
    let lock_x = if f.show_dot { 405. } else { 431. };
    let col = (lock_x - 12. - 55.) / 4.;
    for (i, rgb) in [ink, green, sky, amber].into_iter().enumerate() {
        let x = 55. + col * i as f32;
        text(
            &f.labels[i],
            rect(x, if i == 3 { 36. } else { 34. }, col - 3., 12.),
            9.5,
            medium,
            muted,
            false,
        )?;
        let value = &f.values[i];
        // Place the small unit on the value baseline rather than scaling the whole string.
        let split = match i {
            0 => value.find(|c: char| c.is_alphabetic()),
            1 | 2 => value.find('/'),
            _ => None,
        };
        let (number, unit) = value.split_at(split.unwrap_or(value.len()));
        let number_width = number
            .chars()
            .map(|c| match c {
                '—' => 14.,
                '.' | ',' => 4.,
                _ => 9.,
            })
            .sum::<f32>()
            .min(col - 24.);
        text(
            number,
            rect(
                x,
                if i == 3 { 50. } else { 48. },
                if unit.is_empty() {
                    col - 3.
                } else {
                    number_width + 2.
                },
                17.,
            ),
            if i == 3 { 13.5 } else { 14. },
            DWRITE_FONT_WEIGHT_EXTRA_BOLD,
            rgb,
            false,
        )?;
        if !unit.is_empty() {
            text(
                unit,
                rect(x + number_width + 2., 53., col - number_width - 3., 12.),
                9.5,
                medium,
                rgb,
                false,
            )?;
        }
    }
    let x = lock_x;
    let lock = if f.locked { amber } else { muted };
    if f.locked {
        panel(
            rect(x - 12., 38., 24., 24.),
            8.,
            color(amber, 0.2),
            color(0, 0.),
        )
    }
    panel(
        rect(x - 4.5, 49., 9., 6.),
        1.,
        color(0, 0.),
        color(lock, 1.),
    );
    line(
        &[
            (x - 2.5, 49.),
            (x - 2.5, 46.),
            (x - 1., 44.8),
            (x + 1., 44.8),
            (x + 2.5, 46.),
            (x + 2.5, if f.locked { 49. } else { 46.8 }),
        ],
        lock,
    );
    if f.show_dot {
        panel(
            rect(426., 45., 10., 10.),
            5.,
            color(0, 0.),
            color(muted, 1.),
        );
        solid(rect(429.5, 48.5, 3., 3.), 1.5, muted);
    }
    if f.drawer.is_some() {
        line(&[(453., 52.), (457., 48.), (461., 52.)], muted);
    } else {
        line(&[(453., 48.), (457., 52.), (461., 48.)], muted);
    }
    let y = 72.;
    let bar_h = (f.drawer.as_ref().map_or(h, |d| d.top as f32) - y - 10.).max(24.);
    let has_prog = f.progress > 0.;
    let mid = y + bar_h * 0.5 - if has_prog { 1.8 } else { 0. };
    let status_rect = rect(15., y, 454., bar_h);
    let (bg, border) = if f.danger {
        (color(0xf43f5e, 0.18), color(0xfb7185, 0.65))
    } else if light {
        (color(0xffffff, 0.62), color(muted, 0.24))
    } else {
        (color(0xffffff, 0.055), color(0xffffff, 0.13))
    };
    panel(status_rect, 10., bg, border);
    if f.danger {
        fill_radial_glow(
            target,
            status_rect,
            10.,
            (90., mid),
            (160., 26.),
            color(0xf43f5e, 0.18),
            color(0xf43f5e, 0.),
        )?;
    }
    let badge = (f
        .status
        .chars()
        .map(|c| if c.is_ascii() { 6. } else { 10. })
        .sum::<f32>()
        + 28.)
        .clamp(42., 160.);
    let badge_rect = rect(24., mid - 9., badge, 18.);
    fill_linear_rect(
        target,
        badge_rect,
        9.,
        &[
            (0., color(f.accent, if light { 0.18 } else { 0.20 })),
            (1., color(f.accent, if light { 0.08 } else { 0.10 })),
        ],
        false,
    )?;
    panel(badge_rect, 9., color(0, 0.), color(f.accent, 0.36));
    fill_radial_glow(
        target,
        rect(30., mid - 6., 12., 12.),
        6.,
        (36., mid),
        (5.5, 5.5),
        color(f.accent, 0.45),
        color(f.accent, 0.),
    )?;
    solid(rect(33., mid - 3., 6., 6.), 3., f.accent);
    text(
        &f.status,
        rect(43., mid - 9., badge - 24., 18.),
        10.,
        bold,
        if light && !f.danger { ink } else { f.accent },
        false,
    )?;
    let (detail, meta) = f.detail.rsplit_once("  ").unwrap_or((&f.detail, ""));
    let meta_width = meta
        .chars()
        .map(|c| if c.is_ascii() { 6. } else { 10. })
        .sum::<f32>()
        .min(115.);
    text(
        meta,
        rect(458. - meta_width, mid - 7., meta_width, 14.),
        10.,
        medium,
        muted,
        true,
    )?;
    text(
        detail,
        rect(32. + badge, mid - 10., 418. - badge - meta_width, 20.),
        11.8,
        medium,
        pick(0x334155, 0xe2e8f0),
        false,
    )?;
    if has_prog {
        draw_fluid_progress(
            target,
            23.,
            y + bar_h - 4.6,
            438.,
            3.4,
            f.progress,
            f.shimmer,
            f.accent,
            f.danger,
            light,
        )?;
    }
    Ok(())
}
type LinePainter<'a> = dyn Fn(&[(f32, f32)], u32) + 'a;
type TextPainter<'a> =
    dyn Fn(&str, D2D_RECT_F, f32, DWRITE_FONT_WEIGHT, u32, bool) -> Result<()> + 'a;
type RightTextPainter<'a> =
    dyn Fn(&str, D2D_RECT_F, f32, DWRITE_FONT_WEIGHT, u32) -> Result<()> + 'a;
struct DrawerPaint<'a> {
    target: &'a ID2D1RenderTarget,
    d2d: &'a ID2D1Factory,
    h: f32,
    light: bool,
    pick: &'a dyn Fn(u32, u32) -> u32,
    panel: &'a dyn Fn(D2D_RECT_F, f32, D2D1_COLOR_F, D2D1_COLOR_F),
    solid: &'a dyn Fn(D2D_RECT_F, f32, u32),
    line: &'a LinePainter<'a>,
    text: &'a TextPainter<'a>,
    text_right: &'a RightTextPainter<'a>,
    bold: DWRITE_FONT_WEIGHT,
    medium: DWRITE_FONT_WEIGHT,
    ink: u32,
    muted: u32,
    sky: u32,
    green: u32,
    amber: u32,
    surface: u32,
    border: D2D1_COLOR_F,

    y: f32,
    fish: bool,
    beach: bool,
    apple: bool,
}
fn draw_strategy(
    ctx: &DrawerPaint<'_>,
    drawer: &crate::Drawer,
    s: &crate::StrategyPanel,
) -> Result<()> {
    let DrawerPaint {
        pick,
        panel,
        line,
        text,
        bold,
        medium,
        ink,
        muted,
        sky,
        y,
        ..
    } = *ctx;
    let apple = ctx.apple;
    let teal = if apple {
        0xf5f5f7
    } else {
        pick(0x125e5c, 0x80e8db)
    };
    let chip = |name: &str, area, selected| {
        if selected {
            if apple {
                panel(area, 9., color(0xffffff, 0.14), color(0xffffff, 0.20));
            } else {
                panel(area, 10., color(sky, 0.11), color(0, 0.));
            }
        }
        text(
            name,
            area,
            9.8,
            bold,
            if selected {
                if apple { ink } else { sky }
            } else {
                muted
            },
            true,
        )
    };
    let width = (360 / s.scopes.len().max(1)).min(96) as f32;
    for (i, name) in s.scopes.iter().enumerate() {
        chip(
            name,
            rect(15. + i as f32 * width, y + 46., width - 2., 23.),
            s.scope == i,
        )?;
    }
    panel(
        rect(382., y + 45., 87., 25.),
        12.,
        color(muted, 0.1),
        color(0, 0.),
    );
    for (i, default_name) in ["效率", "上鱼率"].iter().enumerate() {
        let name = if s.goal_labels[i].is_empty() {
            *default_name
        } else {
            s.goal_labels[i].as_str()
        };
        chip(
            name,
            rect(383. + i as f32 * 43., y + 46., 42., 23.),
            s.goal == i,
        )?;
    }
    if ctx.apple {
        panel(
            rect(15., y + 77., 454., 69.),
            14.,
            color(sky, 0.07),
            color(sky, 0.22),
        );
    } else {
        panel(
            rect(15., y + 77., 454., 69.),
            14.,
            color(0x14b8a6, 0.09),
            color(0x14b8a6, 0.36),
        );
    }
    let v = y + 88.;
    line(
        &[
            (31., v),
            (38., v),
            (37., v + 5.),
            (34.5, v + 7.),
            (32., v + 5.),
            (31., v),
        ],
        teal,
    );
    line(&[(34.5, v + 7.), (34.5, v + 10.)], teal);
    line(&[(31., v + 10.), (38., v + 10.)], teal);
    line(
        &[(31., v + 1.), (28., v + 1.), (30., v + 4.), (32., v + 4.)],
        teal,
    );
    line(
        &[(38., v + 1.), (41., v + 1.), (39., v + 4.), (37., v + 4.)],
        teal,
    );
    text(
        &s.header[0],
        rect(45., y + 83., 185., 20.),
        10.,
        bold,
        teal,
        false,
    )?;
    text(
        &s.header[1],
        rect(255., y + 83., 204., 20.),
        10.,
        bold,
        teal,
        true,
    )?;
    text(
        &s.header[2],
        rect(28., y + 102., 312., 21.),
        12.,
        bold,
        teal,
        false,
    )?;
    text(
        &s.header[3],
        rect(344., y + 102., 114., 21.),
        12.,
        bold,
        teal,
        true,
    )?;
    text(
        &s.header[4],
        rect(28., y + 122., 428., 18.),
        10.,
        medium,
        teal,
        false,
    )?;
    for (i, name) in s.views.iter().enumerate() {
        chip(
            name,
            rect(15. + 40. * i as f32, y + 153., 38., 22.),
            s.view == i,
        )?;
    }
    {
        text(
            if s.view == 0 {
                "各项最高值 · 含小样本"
            } else {
                "按所选指标排序"
            },
            rect(319., y + 153., 150., 22.),
            10.,
            medium,
            muted,
            true,
        )?;
    }
    panel(
        rect(15., y + 181., 454., 134.),
        13.,
        color(muted, 0.075),
        color(0, 0.),
    );
    if s.rows.is_empty() {
        text(
            "暂无完整记录",
            rect(25., y + 224., 434., 28.),
            11.,
            medium,
            muted,
            true,
        )?;
    }
    for (i, row) in s.rows.iter().enumerate() {
        let top = y + 181. + 26.8 * i as f32;
        if i > 0 {
            panel(
                rect(23., top, 438., 1.),
                0.,
                color(muted, 0.16),
                color(0, 0.),
            );
        }
        text(&row[0], rect(23., top, 34., 26.), 9.5, medium, muted, false)?;
        text(
            &row[1],
            rect(58., top, if s.view == 0 { 276. } else { 214. }, 26.),
            10.,
            bold,
            ink,
            false,
        )?;
        text(
            &row[2],
            rect(
                if s.view == 0 { 335. } else { 273. },
                top,
                if s.view == 0 { 44. } else { 106. },
                26.,
            ),
            9.5,
            medium,
            muted,
            true,
        )?;
        text(&row[3], rect(379., top, 84., 26.), 10., bold, ink, true)?;
    }
    text(
        &s.minimum,
        rect(15., y + 318., 407., 22.),
        9.4,
        medium,
        muted,
        false,
    )?;
    let more_rect = rect(418., y + 320., 48., 17.);
    if ctx.apple {
        panel(more_rect, 8.5, color(0xffffff, 0.10), color(0xffffff, 0.16));
        text(&drawer.more, more_rect, 9.2, bold, 0xf5f5f7, true)?;
    } else {
        panel(
            more_rect,
            8.5,
            color(sky, if ctx.light { 0.12 } else { 0.14 }),
            color(sky, 0.30),
        );
        text(&drawer.more, more_rect, 9.2, bold, sky, true)?;
    }

    Ok(())
}
fn draw_versions(
    ctx: &DrawerPaint<'_>,
    drawer: &crate::Drawer,
    versions: &crate::VersionList,
) -> Result<()> {
    let DrawerPaint {
        target,
        h,
        pick,
        panel,
        text,
        bold,
        medium,
        ink,
        muted,
        sky,
        green,
        amber,
        y,
        ..
    } = *ctx;
    let card = |a| (ctx.panel)(a, 13., color(ctx.surface, 0.45), ctx.border);
    let apple = ctx.apple;
    let best_rgb = if apple { sky } else { amber };
    text(
        &format!("版本对比 ({}个版本)", versions.count),
        rect(16., y + 42., 210., 23.),
        10.5,
        bold,
        ink,
        false,
    )?;
    let mode_labels: Vec<&str> = if versions.modes.is_empty() {
        vec!["全部", "海岸", "街市", "鱼塘", "定点", "常驻"]
    } else {
        versions.modes.iter().map(String::as_str).collect()
    };
    let mode_start = 469. - 35. * mode_labels.len() as f32;
    for (i, name) in mode_labels.iter().enumerate() {
        let area = rect(mode_start + 35. * i as f32, y + 45., 33., 18.);
        if drawer.mode == i {
            if apple {
                panel(area, 9., color(0xffffff, 0.13), color(0xffffff, 0.18));
            } else {
                panel(area, 7., color(sky, 0.12), color(sky, 0.18));
            }
        }
        text(
            name,
            area,
            9.5,
            bold,
            if drawer.mode == i {
                if apple { ink } else { sky }
            } else {
                muted
            },
            true,
        )?;
    }
    for (i, v) in versions.cards.iter().enumerate() {
        let top = y + 71. + 76. * i as f32;
        card(rect(15., top, 454., 70.));
        text(
            &v.title,
            rect(26., top + 3., 100., 23.),
            11.,
            bold,
            if v.best { best_rgb } else { sky },
            false,
        )?;
        text(
            &v.summary,
            rect(128., top + 3., 155., 23.),
            10.,
            medium,
            muted,
            false,
        )?;
        text(
            &v.rate,
            rect(284., top + 3., 83., 23.),
            12.,
            bold,
            ink,
            true,
        )?;
        if let Some(delta) = v.delta {
            let rgb = if delta < 0. {
                pick(0xd61b53, 0xff849e)
            } else if delta > 0. {
                green
            } else {
                muted
            };
            let area = rect(375., top + 6., 80., 17.);
            panel(area, 8., color(rgb, 0.12), color(rgb, 0.2));
            text(&format!("{delta:+.1}%"), area, 10., bold, rgb, true)?;
        }
        panel(
            rect(26., top + 30., 430., 6.),
            3.,
            color(muted, 0.18),
            color(0, 0.),
        );
        gradient(
            target,
            rect(26., top + 30., 430. * v.fraction, 6.),
            if v.best { best_rgb } else { sky },
            if apple { 0x5e5ce6 } else { 0x38dbab },
            false,
        )?;
        text(
            &v.detail,
            rect(26., top + 39., if v.best { 358. } else { 428. }, 25.),
            9.4,
            medium,
            ink,
            false,
        )?;
        if v.best {
            text(
                "效率最佳",
                rect(382., top + 39., 74., 25.),
                10.,
                bold,
                best_rgb,
                true,
            )?;
        }
    }
    let more_rect = rect(418., h - 25., 48., 17.);
    if apple {
        panel(more_rect, 8.5, color(0xffffff, 0.10), color(0xffffff, 0.16));
        text(&drawer.more, more_rect, 9.2, bold, 0xf5f5f7, true)?;
    } else {
        panel(
            more_rect,
            8.5,
            color(sky, if ctx.light { 0.12 } else { 0.14 }),
            color(sky, 0.30),
        );
        text(&drawer.more, more_rect, 9.2, bold, sky, true)?;
    }

    Ok(())
}
fn draw_history(
    ctx: &DrawerPaint<'_>,
    drawer: &crate::Drawer,
    history: &crate::History,
) -> Result<()> {
    let DrawerPaint {
        target,
        h,
        pick,
        panel,
        solid,
        text,
        bold,
        medium,
        ink,
        muted,
        sky,
        green,
        amber,
        y,
        ..
    } = *ctx;
    let card = |a: D2D_RECT_F| -> Result<()> {
        fill_linear_rect(
            target,
            a,
            13.,
            &[
                (0., color(ctx.surface, if ctx.light { 0.56 } else { 0.50 })),
                (1., color(ctx.surface, if ctx.light { 0.40 } else { 0.36 })),
            ],
            true,
        )?;
        panel(a, 13., color(0, 0.), ctx.border);
        fill_linear_rect(
            target,
            rect(a.left + 13., a.top + 0.8, (a.right - a.left - 26.).max(20.), 1.0),
            0.5,
            &[
                (0., color(0xffffff, 0.)),
                (0.5, color(0xffffff, if ctx.light { 0.72 } else { 0.16 })),
                (1., color(0xffffff, 0.)),
            ],
            false,
        )?;
        Ok(())
    };
    let apple = ctx.apple;
    let purple = pick(0x9333ea, 0xd8b4fe);
    let red = pick(0xd61b53, 0xff849e);
    let avg_rgb = if apple { sky } else { amber };
    let tint = |area, rgb| panel(area, 7., color(rgb, 0.12), color(rgb, 0.18));
    text(
        &format!("单次场次对比 ({}场)", history.count),
        rect(16., y + 42., 141., 23.),
        10.5,
        bold,
        ink,
        false,
    )?;
    let extra = h > 555.;
    if !drawer.metrics.is_empty() {
        let extra_rect = rect(160., y + 45., 86., 18.);
        panel(
            extra_rect,
            9.,
            color(if extra { sky } else { muted }, if extra { 0.14 } else { 0.08 }),
            color(if extra { sky } else { muted }, if extra { 0.34 } else { 0.14 }),
        );
        text(
            if extra {
                "收起指标 −"
            } else {
                "更多指标 +"
            },
            extra_rect,
            8.8,
            bold,
            if extra { sky } else { muted },
            true,
        )?;
    }
    let mode_labels: Vec<&str> = if history.modes.is_empty() {
        vec!["全部", "海岸", "街市", "鱼塘", "定点", "常驻"]
    } else {
        history.modes.iter().map(String::as_str).collect()
    };
    let mode_start = 469. - 35. * mode_labels.len() as f32;
    for (i, name) in mode_labels.iter().enumerate() {
        let area = rect(mode_start + 35. * i as f32, y + 45., 33., 18.);
        if history.mode == i {
            if apple {
                panel(area, 9., color(0xffffff, 0.13), color(0xffffff, 0.18));
            } else {
                tint(area, sky);
            }
        }
        text(
            name,
            area,
            9.5,
            bold,
            if history.mode == i {
                if apple { ink } else { sky }
            } else {
                muted
            },
            true,
        )?;
    }
    card(rect(15., y + 71., 454., 128.))?;
    let rate_unit = if history.unit.is_empty() {
        "条/时"
    } else {
        history.unit.as_str()
    };
    text(
        &format!("近期场次效率 ({rate_unit}) · 点击柱子设为对比项 B"),
        rect(26., y + 76., 300., 20.),
        9.5,
        medium,
        muted,
        false,
    )?;
    if history.average > 0. {
        let avg_rect = rect(362., y + 78., 96., 16.);
        panel(avg_rect, 8., color(avg_rgb, 0.14), color(avg_rgb, 0.28));
        text(
            &format!("均效 {:.1}/时", history.average),
            avg_rect,
            9.0,
            bold,
            if apple { ink } else { avg_rgb },
            true,
        )?;
    }
    let peak = history
        .recent
        .iter()
        .fold(history.average, |m, b| m.max(b.cph));
    let max = (peak * 1.15 / 10.).ceil().max(1.) * 10.;
    let slot = 438. / history.recent.len().max(1) as f32;
    for (i, bar) in history.recent.iter().enumerate() {
        let x = 23. + slot * i as f32;
        let rgb = if bar.key == 0 {
            sky
        } else if bar.selected {
            purple
        } else if bar.cph >= history.average {
            green
        } else {
            muted
        };
        let value = if bar.cph > 0. {
            format!("{:.0}", bar.cph.round())
        } else {
            "—".into()
        };
        text(&value, rect(x, y + 98., slot, 17.), 9., bold, if apple { ink } else { rgb }, true)?;
        let raw_height = 65. * bar.cph / max;
        if bar.cph > 0. {
            let height = raw_height.max(5.0);
            let width = (slot * 0.6).min(38.);
            let left = x + (slot - width) / 2.;
            let top = y + 180. - height;
            let bar_rect = rect(left, top, width, height);
            let start = if apple {
                if bar.key == 0 {
                    0x0a84ff
                } else if bar.selected {
                    0xbf5af2
                } else if bar.cph >= history.average {
                    0x5e5ce6
                } else {
                    0x8e8e93
                }
            } else if bar.key == 0 {
                0x4dc8ff
            } else if bar.selected {
                0xe879f9
            } else if bar.cph >= history.average {
                0x34d399
            } else {
                0x94a3b8
            };
            fill_linear_rect(
                target,
                bar_rect,
                5.0_f32.min(height * 0.5),
                &[(0., color(start, 0.96)), (1., color(rgb, 0.82))],
                true,
            )?;
            if bar.key == 0 || bar.selected {
                panel(bar_rect, 5.0_f32.min(height * 0.5), color(0, 0.), color(start, 0.85));
            }
        }
        let label = if bar.key == 0 {
            "本次 A"
        } else if bar.selected {
            "B对比"
        } else {
            &bar.time
        };
        text(label, rect(x, y + 180., slot, 15.), 8.5, bold, if apple { muted } else { rgb }, true)?;
    }
    if history.average > 0. {
        for i in 0..73 {
            solid(
                rect(
                    23. + i as f32 * 6.,
                    y + 180. - 65. * history.average / max,
                    3.,
                    1.,
                ),
                0.,
                avg_rgb,
            );
        }
    }
    card(rect(15., y + 207., 454., (h - y - 237.).max(80.)))?;
    if drawer.metrics.is_empty() {
        if let Some((label, _)) = drawer.rows.first() {
            text(
                label,
                rect(25., y + 220., 430., 38.),
                11.,
                medium,
                muted,
                true,
            )?;
        }
    }
    for (i, [name, version]) in history.names.iter().take(2).enumerate() {
        let x = 26. + i as f32 * 183.;
        let rgb = if i == 0 { sky } else { purple };
        tint(rect(x, y + 216., 15., 16.), rgb);
        text(
            if i == 0 { "A" } else { "B" },
            rect(x, y + 216., 15., 16.),
            9.,
            bold,
            rgb,
            true,
        )?;
        text(
            name,
            rect(x + 18., y + 214., 69., 20.),
            9.5,
            bold,
            ink,
            false,
        )?;
        if !version.is_empty() {
            tint(rect(x + 88., y + 216., 79., 16.), rgb);
            text(
                version,
                rect(x + 88., y + 216., 79., 16.),
                9.,
                bold,
                rgb,
                true,
            )?;
        }
    }
    if history.best != 0 {
        tint(rect(392., y + 216., 66., 16.), amber);
        text(
            "对比最佳",
            rect(392., y + 216., 66., 16.),
            9.,
            bold,
            amber,
            true,
        )?;
    }
    for (i, m) in drawer
        .metrics
        .iter()
        .take(if extra { 8 } else { 4 })
        .enumerate()
    {
        let cy = y + 251. + i as f32 * 34.5;
        text(
            m.label,
            rect(25., cy - 10., 52., 20.),
            9.5,
            bold,
            muted,
            false,
        )?;
        for j in 0..2 {
            let v = cy - 8. + 16. * j as f32;
            let rgb = if j == 0 { sky } else { purple };
            panel(
                rect(78., v - 2.5, 251., 5.),
                2.5,
                color(muted, 0.20),
                color(0, 0.),
            );
            if m.bars[j] > 0. {
                gradient(
                    target,
                    rect(78., v - 2.5, m.bars[j] * 2.51, 5.),
                    rgb,
                    if apple {
                        if j == 0 { 0x64d2ff } else { 0xd946ef }
                    } else if j == 0 {
                        0x56deff
                    } else {
                        0xe879f9
                    },
                    false,
                )?;
            }
            text(
                &m.values[j],
                rect(331., v - 8., 65., 16.),
                9.5,
                bold,
                if apple { ink } else { rgb },
                true,
            )?;
        }
        let rgb = if m.improvement > 0. {
            green
        } else if m.improvement < 0. {
            red
        } else {
            muted
        };
        let area = rect(396., cy - 8., 63., 16.);
        tint(area, rgb);
        let arrow = if m.delta.starts_with('+') {
            "↗ "
        } else if m.delta.starts_with('-') {
            "↘ "
        } else {
            ""
        };
        text(&format!("{arrow}{}", m.delta), area, 9., bold, rgb, true)?;
    }
    let more_rect = rect(418., h - 25., 48., 17.);
    if apple {
        panel(more_rect, 8.5, color(0xffffff, 0.10), color(0xffffff, 0.16));
        text(&drawer.more, more_rect, 9.2, bold, 0xf5f5f7, true)?;
    } else {
        panel(
            more_rect,
            8.5,
            color(sky, if ctx.light { 0.12 } else { 0.14 }),
            color(sky, 0.30),
        );
        text(&drawer.more, more_rect, 9.2, bold, sky, true)?;
    }

    Ok(())
}
fn draw_species_panel(
    ctx: &DrawerPaint<'_>,
    drawer: &crate::Drawer,
    sp: &crate::SpeciesPanel,
) -> Result<()> {
    let DrawerPaint {
        target,
        light,
        pick,
        panel,
        solid,
        text,
        text_right,
        bold,
        medium,
        ink,
        muted,
        sky,
        amber,
        surface,
        border,
        y,
        ..
    } = *ctx;
    let apple = ctx.apple;
    let fuchsia = if apple { 0xff375f } else { pick(0xc026d3, 0xe879f9) };
    let fuchsia_hi = if apple { 0xff6480 } else { pick(0xe879f9, 0xf5d0fe) };
    let fuchsia_ink = if apple { 0xf5f5f7 } else { pick(0x86198f, 0xf5d0fe) };
    let gold_accent = if apple { 0x0a84ff } else { amber };
    let gold_hi = if apple { 0x64d2ff } else { pick(0xfbbf24, 0xfef08a) };
    let gold_ink = if apple { 0xf5f5f7 } else { pick(0xb45309, 0xfde68a) };
    let purple = if apple { 0xbf5af2 } else { pick(0x9333ea, 0xc084fc) };
    let purple_hi = if apple { 0xd0a3ff } else { pick(0xc084fc, 0xe9d5ff) };
    let purple_ink = if apple { 0xf5f5f7 } else { pick(0x6b21a8, 0xe9d5ff) };

    // Main frosted glass species card with subtle top glass specular edge
    let card_rect = rect(15., y + 190., 454., 202.);
    fill_linear_rect(
        target,
        card_rect,
        13.,
        &[
            (0., color(surface, if light { 0.56 } else { 0.50 })),
            (1., color(surface, if light { 0.40 } else { 0.36 })),
        ],
        true,
    )?;
    panel(card_rect, 13., color(0, 0.), border);
    fill_linear_rect(
        target,
        rect(28., y + 190.8, 428., 1.0),
        0.5,
        &[
            (0., color(0xffffff, 0.)),
            (0.5, color(0xffffff, if light { 0.72 } else { 0.16 })),
            (1., color(0xffffff, 0.)),
        ],
        false,
    )?;

    // Header: title + soft pill badge for "(N 种 · M 条/只)"
    let title_w = (sp
        .title
        .chars()
        .map(|c| if c.is_ascii() { 6. } else { 10.8 })
        .sum::<f32>()
        + 4.)
        .clamp(48., 118.);
    text(
        &sp.title,
        rect(25., y + 196., title_w, 20.),
        10.5,
        bold,
        ink,
        false,
    )?;
    if !sp.meta.is_empty() {
        let meta_w = (sp
            .meta
            .chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9.2 })
            .sum::<f32>()
            + 12.)
            .clamp(46., (192. - title_w).max(46.));
        let meta_rect = rect(25. + title_w + 3., y + 198., meta_w, 16.);
        panel(
            meta_rect,
            8.,
            color(muted, if light { 0.11 } else { 0.13 }),
            color(muted, 0.18),
        );
        text(&sp.meta, meta_rect, 8.6, medium, muted, true)?;
    }

    // 4 rarity filter pills: 全部 | • 焕彩 N | • 金 N | • 紫 N
    let all_accent = if apple { 0xf5f5f7 } else { sky };
    let pill_specs = [
        (224., 44., all_accent, 0x7dd3fc),
        (271., 62., fuchsia, fuchsia_hi),
        (336., 58., gold_accent, gold_hi),
        (397., 62., purple, purple_hi),
    ];
    for (i, (px, pw, rgb, hi)) in pill_specs.into_iter().enumerate() {
        let active = sp.filter as usize == i;
        let area = rect(px, y + 197., pw, 18.);
        if active {
            fill_linear_rect(
                target,
                area,
                9.,
                &[
                    (0., color(rgb, if light { 0.22 } else { 0.24 })),
                    (1., color(hi, if light { 0.14 } else { 0.12 })),
                ],
                false,
            )?;
            panel(area, 9., color(0, 0.), color(rgb, 0.52));
        } else {
            panel(
                area,
                9.,
                color(muted, if light { 0.08 } else { 0.09 }),
                color(muted, 0.13),
            );
        }
        let label = sp.filters.get(i).map(String::as_str).unwrap_or_default();
        let pill_font = if label.chars().count() > 6 { 7.8 } else { 8.8 };
        if i > 0 {
            let dot_alpha = if active { 1.0 } else { 0.72 };
            panel(
                rect(px + 6., y + 203.75, 4.5, 4.5),
                2.25,
                color(rgb, dot_alpha),
                color(0, 0.),
            );
            text(
                label,
                rect(px + 12., y + 197., pw - 14., 18.),
                pill_font,
                bold,
                if active {
                    if apple { ink } else { rgb }
                } else {
                    muted
                },
                true,
            )?;
        } else {
            text(
                label,
                area,
                pill_font,
                bold,
                if active {
                    if apple { ink } else { rgb }
                } else {
                    muted
                },
                true,
            )?;
        }
    }

    // Fluid 4-segment rarity proportion bar (5.5px luminous gradient segments + glass sheen)
    let bar_x = 25.;
    let bar_y = y + 220.;
    let bar_w = 434.;
    let bar_h = 5.5;
    panel(
        rect(bar_x, bar_y, bar_w, bar_h),
        2.75,
        color(muted, 0.14),
        color(muted, 0.10),
    );
    let total_count: u64 = sp.counts.iter().sum();
    if total_count > 0 {
        let seg_grads = [
            (fuchsia, fuchsia_hi),
            (gold_accent, gold_hi),
            (purple, purple_hi),
            (pick(0x64748b, 0x475569), pick(0x94a3b8, 0x94a3b8)),
        ];
        let mut widths = [0.0f32; 4];
        let mut active_indices = Vec::new();
        for (i, &c) in sp.counts.iter().enumerate() {
            if c > 0 {
                let min_w = if i < 3 { 12.0 } else { 6.0 };
                widths[i] = (bar_w * c as f32 / total_count as f32).max(min_w);
                active_indices.push(i);
            }
        }
        let gap = 2.5;
        let avail_w = (bar_w - gap * active_indices.len().saturating_sub(1) as f32).max(4.);
        let sum_w: f32 = widths.iter().sum();
        if sum_w > 0. {
            let scale = avail_w / sum_w;
            for w in &mut widths {
                *w *= scale;
            }
        }
        let mut cursor = bar_x;
        for (pos, &i) in active_indices.iter().enumerate() {
            let mut w = widths[i];
            if pos + 1 == active_indices.len() {
                w = (bar_x + bar_w - cursor).max(2.);
            }
            let alpha = if i == 3 { 0.68 } else { 0.96 };
            let (c0, c1) = seg_grads[i];
            fill_linear_rect(
                target,
                rect(cursor, bar_y, w, bar_h),
                2.75,
                &[(0., color(c0, alpha)), (1., color(c1, alpha))],
                false,
            )?;
            fill_linear_rect(
                target,
                rect(cursor + 1., bar_y + 0.5, (w - 2.).max(1.), 1.1),
                0.55,
                &[(0., color(0xffffff, 0.34)), (1., color(0xffffff, 0.14))],
                false,
            )?;
            cursor += w + gap;
        }
    }

    // Gold / Purple / Radiant drop-rate metrics strip
    draw_species_rarity_rates(
        ctx,
        sp,
        total_count,
        fuchsia,
        fuchsia_ink,
        gold_ink,
        purple,
        purple_ink,
    )?;

    // 2-column structured species cards (5 visible rows × 2 columns = 10 items) with creature icons
    if sp.items.is_empty() {
        let msg = if total_count == 0 {
            &sp.empty
        } else {
            &sp.empty_filter
        };
        text(msg, rect(25., y + 292., 434., 42.), 10.5, medium, muted, true)?;
    } else {
        let col_x = [25., 246.];
        let cell_w = 213.;
        let cell_h = 24.0;
        for (idx, item) in sp.items.iter().take(10).enumerate() {
            let row_idx = idx / 2;
            let col_idx = idx % 2;
            let cx = col_x[col_idx];
            let ry = y + 249. + row_idx as f32 * 26.8;
            let cell = rect(cx, ry, cell_w, cell_h);

            let (accent_bar, dot_rgb, name_rgb, bg_left, bg_right, edge_col, count_bg) =
                if apple {
                    let accent = if item.radiant {
                        fuchsia
                    } else if item.rarity == "gold" {
                        gold_accent
                    } else if item.rarity == "purple" {
                        purple
                    } else {
                        0x8e8e93
                    };
                    (
                        accent,
                        accent,
                        ink,
                        color(0xffffff, if light { 0.08 } else { 0.065 }),
                        color(0xffffff, if light { 0.03 } else { 0.035 }),
                        color(0xffffff, if light { 0.14 } else { 0.10 }),
                        color(0xffffff, if light { 0.10 } else { 0.075 }),
                    )
                } else if item.radiant {
                    (
                        fuchsia,
                        fuchsia,
                        fuchsia_ink,
                        color(0xd946ef, if light { 0.15 } else { 0.20 }),
                        color(0x38bdf8, if light { 0.08 } else { 0.10 }),
                        color(fuchsia, 0.52),
                        color(fuchsia, if light { 0.14 } else { 0.22 }),
                    )
                } else if item.rarity == "gold" {
                    (
                        amber,
                        amber,
                        gold_ink,
                        color(0xf59e0b, if light { 0.12 } else { 0.14 }),
                        color(0xf59e0b, if light { 0.03 } else { 0.04 }),
                        color(amber, if light { 0.28 } else { 0.26 }),
                        color(amber, if light { 0.12 } else { 0.14 }),
                    )
                } else if item.rarity == "purple" {
                    (
                        purple,
                        purple,
                        purple_ink,
                        color(0xa855f7, if light { 0.11 } else { 0.14 }),
                        color(0xa855f7, if light { 0.03 } else { 0.04 }),
                        color(purple, if light { 0.24 } else { 0.28 }),
                        color(purple, if light { 0.12 } else { 0.14 }),
                    )
                } else {
                    (
                        sky,
                        sky,
                        ink,
                        color(muted, if light { 0.08 } else { 0.10 }),
                        color(muted, if light { 0.03 } else { 0.05 }),
                        color(muted, if light { 0.15 } else { 0.14 }),
                        color(muted, if light { 0.10 } else { 0.14 }),
                    )
                };

            fill_linear_rect(target, cell, 7.5, &[(0., bg_left), (1., bg_right)], false)?;
            if item.radiant {
                draw_linear_border(
                    target,
                    cell,
                    7.5,
                    &[
                        (0., color(0xf0abfc, if light { 0.72 } else { 0.76 })),
                        (0.5, color(0xc084fc, if light { 0.56 } else { 0.62 })),
                        (1., color(0x38bdf8, if light { 0.60 } else { 0.68 })),
                    ],
                    1.15,
                )?;
            } else {
                panel(cell, 7.5, color(0, 0.), edge_col);
            }

            // Left rarity bar is omitted in the Apple layout; rarity lives in the avatar.
            if !apple {
                fill_linear_rect(
                    target,
                    rect(cx + 3.2, ry + 4.2, 2.4, cell_h - 8.4),
                    1.2,
                    &[
                        (0., color(accent_bar, 0.95)),
                        (1., color(if item.radiant { 0x38bdf8 } else { accent_bar }, 0.65)),
                    ],
                    true,
                )?;
            }

            // Creature icon avatar (19×19 rounded rarity-framed sprite with vector fallback)
            draw_creature_avatar(
                target,
                panel,
                ctx.line,
                solid,
                rect(cx + 8.5, ry + 2.5, 19., 19.),
                item.icon.as_deref(),
                dot_rgb,
                light,
                item.radiant,
                ctx.beach,
            )?;

            let badge_width = |tag: &str, min_w: f32, max_w: f32| {
                (tag.chars()
                    .map(|c| if c.is_ascii() { 5.0 } else { 8.6 })
                    .sum::<f32>()
                    + 7.)
                    .clamp(min_w, max_w)
            };
            let name_left = if item.radiant {
                let tag = if sp.radiant_badge.is_empty() {
                    "焕彩"
                } else {
                    sp.radiant_badge.as_str()
                };
                let badge_w = badge_width(tag, 24., 40.);
                let badge_rect = rect(cx + 30.5, ry + 4.8, badge_w, 14.4);
                fill_linear_rect(
                    target,
                    badge_rect,
                    4.2,
                    &[
                        (0., color(0xd946ef, if light { 0.24 } else { 0.34 })),
                        (1., color(0x8b5cf6, if light { 0.18 } else { 0.26 })),
                    ],
                    false,
                )?;
                panel(badge_rect, 4.2, color(0, 0.), color(fuchsia_hi, 0.55));
                text(tag, badge_rect, 7.4, bold, fuchsia_ink, true)?;
                cx + 33.5 + badge_w
            } else {
                cx + 31.0
            };

            let chip_x = cx + 131.;
            let chip_w = 27.;
            text(
                &item.name,
                rect(name_left, ry, (chip_x - name_left - 3.).max(28.), cell_h),
                9.5,
                bold,
                name_rgb,
                false,
            )?;

            // Subtle structured count chip
            let chip_rect = rect(chip_x, ry + 4.4, chip_w, 15.2);
            panel(chip_rect, 4.8, count_bg, color(0, 0.));
            text(
                &format!("×{}", item.count),
                chip_rect,
                8.6,
                bold,
                if item.radiant { fuchsia_ink } else { ink },
                true,
            )?;

            let priced = item.revenue.starts_with('≈');
            text_right(
                &item.revenue,
                rect(cx + 159., ry, 48., cell_h),
                9.0,
                bold,
                if priced {
                    if apple { ink } else { amber }
                } else {
                    muted
                },
            )?;
        }
    }

    // Subtle horizontal gradient hairline divider + bottom summary bar
    draw_species_latest_footer(
        ctx,
        drawer,
        sp,
        fuchsia,
        fuchsia_hi,
        fuchsia_ink,
        gold_hi,
        gold_ink,
        purple,
        purple_ink,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_species_rarity_rates(
    ctx: &DrawerPaint<'_>,
    sp: &crate::SpeciesPanel,
    total_count: u64,
    fuchsia: u32,
    fuchsia_ink: u32,
    gold_ink: u32,
    purple: u32,
    purple_ink: u32,
) -> Result<()> {
    let DrawerPaint {
        light,
        panel,
        solid,
        text,
        text_right,
        bold,
        medium,
        muted,
        amber,
        y,
        ..
    } = *ctx;
    let apple = ctx.apple;
    let gold_dot = if apple { 0x0a84ff } else { amber };
    let rate_y = y + 229.;
    let gold_n = if sp.gold_total > 0 {
        sp.gold_total
    } else {
        sp.counts[1]
    };
    let purple_n = if sp.purple_total > 0 {
        sp.purple_total
    } else {
        sp.counts[2]
    };
    let radiant_n = sp.counts[0];
    let pct_str = |n: u64| -> String {
        if total_count > 0 {
            format!("{:.1}%", ((n as f64 / total_count as f64) * 100.).min(100.))
        } else {
            "—".into()
        }
    };
    let mut rx = 25.;
    let rate_chips: Vec<(String, u32, u32, bool)> = vec![
        (format!("出金 {}", pct_str(gold_n)), gold_dot, gold_ink, gold_n > 0),
        (
            format!("出紫 {}", pct_str(purple_n)),
            purple,
            purple_ink,
            purple_n > 0,
        ),
    ];
    for (label, dot_col, ink_col, active_val) in rate_chips {
        let cw = (label
            .chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9.0 })
            .sum::<f32>()
            + 18.)
            .clamp(66., 112.);
        let cr = rect(rx, rate_y, cw, 15.);
        panel(
            cr,
            7.5,
            color(
                if active_val { dot_col } else { muted },
                if active_val {
                    if light { 0.11 } else { 0.14 }
                } else {
                    0.07
                },
            ),
            color(
                if active_val { dot_col } else { muted },
                if active_val { 0.30 } else { 0.12 },
            ),
        );
        solid(
            rect(rx + 5.5, rate_y + 5.2, 4.6, 4.6),
            2.3,
            if active_val { dot_col } else { muted },
        );
        text(
            &label,
            rect(rx + 12., rate_y, cw - 15., 15.),
            8.4,
            bold,
            if active_val { ink_col } else { muted },
            false,
        )?;
        rx += cw + 6.;
    }
    if radiant_n > 0 {
        let label = format!(
            "{} {}",
            if sp.radiant_badge.is_empty() {
                "焕彩"
            } else {
                sp.radiant_badge.as_str()
            },
            pct_str(radiant_n)
        );
        let cw = (label
            .chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9.0 })
            .sum::<f32>()
            + 18.)
            .clamp(68., 118.);
        let cr = rect(rx, rate_y, cw, 15.);
        panel(
            cr,
            7.5,
            color(fuchsia, if light { 0.14 } else { 0.18 }),
            color(fuchsia, 0.42),
        );
        solid(rect(rx + 5.5, rate_y + 5.2, 4.6, 4.6), 2.3, fuchsia);
        text(
            &label,
            rect(rx + 12., rate_y, cw - 15., 15.),
            8.4,
            bold,
            fuchsia_ink,
            false,
        )?;
    }
    if total_count > 0 {
        let combined = (gold_n + purple_n).min(total_count);
        text_right(
            &format!("金紫合计 {:.1}%", (combined as f64 / total_count as f64) * 100.),
            rect(340., rate_y, 119., 15.),
            8.4,
            medium,
            muted,
        )?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn draw_species_latest_footer(
    ctx: &DrawerPaint<'_>,
    drawer: &crate::Drawer,
    sp: &crate::SpeciesPanel,
    fuchsia: u32,
    fuchsia_hi: u32,
    fuchsia_ink: u32,
    gold_hi: u32,
    gold_ink: u32,
    purple: u32,
    purple_ink: u32,
) -> Result<()> {
    let DrawerPaint {
        target,
        h,
        light,
        panel,
        solid,
        text,
        text_right,
        bold,
        medium,
        ink,
        muted,
        sky,
        amber,
        ..
    } = *ctx;
    let apple = ctx.apple;
    let gold_accent = if apple { 0x0a84ff } else { amber };
    let badge_width = |tag: &str, min_w: f32, max_w: f32| {
        (tag.chars()
            .map(|c| if c.is_ascii() { 5.2 } else { 9.5 })
            .sum::<f32>()
            + 8.)
            .clamp(min_w, max_w)
    };
    let fy = h - 29.;
    fill_linear_rect(
        target,
        rect(24., fy - 3.5, 436., 1.0),
        0.5,
        &[
            (0., color(muted, 0.)),
            (0.2, color(muted, if light { 0.20 } else { 0.16 })),
            (0.8, color(muted, if light { 0.20 } else { 0.16 })),
            (1., color(muted, 0.)),
        ],
        false,
    )?;

    // Bottom summary bar: [最新] time [avatar] [焕彩] name   |   catchRate summary   |   [更多]
    if !sp.latest_name.is_empty() {
        let latest_tag = if sp.latest_badge.is_empty() {
            "最新"
        } else {
            sp.latest_badge.as_str()
        };
        let lb_w = badge_width(latest_tag, 28., 48.);
        let badge = rect(18., fy + 3., lb_w, 15.);
        fill_linear_rect(
            target,
            badge,
            4.5,
            &[
                (0., color(gold_accent, if light { 0.20 } else { 0.24 })),
                (1., color(gold_hi, if light { 0.10 } else { 0.12 })),
            ],
            false,
        )?;
        panel(badge, 4.5, color(0, 0.), color(gold_accent, 0.42));
        text(
            latest_tag,
            badge,
            8.0,
            bold,
            if apple { ink } else { amber },
            true,
        )?;
        let mut nx = 18. + lb_w + 4.;
        if !sp.latest_time.is_empty() {
            text(&sp.latest_time, rect(nx, fy, 33., 21.), 9.0, medium, muted, false)?;
            nx += 35.;
        }
        let latest_accent = if sp.latest_radiant {
            fuchsia
        } else if sp.latest_rarity == "gold" {
            gold_accent
        } else if sp.latest_rarity == "purple" {
            purple
        } else {
            sky
        };
        draw_creature_avatar(
            target,
            panel,
            ctx.line,
            solid,
            rect(nx, fy + 2.5, 16., 16.),
            sp.latest_icon.as_deref(),
            latest_accent,
            light,
            sp.latest_radiant,
            ctx.beach,
        )?;
        nx += 20.;
        if sp.latest_radiant {
            let tag = if sp.radiant_badge.is_empty() {
                "焕彩"
            } else {
                sp.radiant_badge.as_str()
            };
            let rb_w = badge_width(tag, 26., 44.);
            let rb = rect(nx, fy + 3., rb_w, 15.);
            fill_linear_rect(
                target,
                rb,
                4.5,
                &[
                    (0., color(0xd946ef, if light { 0.22 } else { 0.30 })),
                    (1., color(0x8b5cf6, if light { 0.16 } else { 0.22 })),
                ],
                false,
            )?;
            panel(rb, 4.5, color(0, 0.), color(fuchsia_hi, 0.50));
            text(tag, rb, 7.6, bold, fuchsia_ink, true)?;
            nx += rb_w + 4.;
        }
        let latest_rgb = if sp.latest_radiant {
            fuchsia_ink
        } else if sp.latest_rarity == "gold" {
            gold_ink
        } else if sp.latest_rarity == "purple" {
            purple_ink
        } else {
            ink
        };
        text(
            &sp.latest_name,
            rect(nx, fy, (242. - nx).max(40.), 21.),
            9.5,
            bold,
            latest_rgb,
            false,
        )?;
    }
    if !sp.summary.is_empty() {
        text_right(
            &sp.summary,
            rect(244., fy, 168., 21.),
            9.0,
            medium,
            muted,
        )?;
    }
    let more_rect = rect(418., fy + 2., 48., 17.);
    if apple {
        panel(more_rect, 8.5, color(0xffffff, 0.10), color(0xffffff, 0.16));
        text(&drawer.more, more_rect, 9.2, bold, 0xf5f5f7, true)?;
    } else {
        panel(
            more_rect,
            8.5,
            color(sky, if light { 0.12 } else { 0.14 }),
            color(sky, 0.30),
        );
        text(&drawer.more, more_rect, 9.2, bold, sky, true)?;
    }
    Ok(())
}

fn draw_trend_and_rows(ctx: &DrawerPaint<'_>, drawer: &crate::Drawer) -> Result<()> {
    let DrawerPaint {
        target,
        d2d,
        h,
        light,
        panel,
        solid,
        text,
        bold,
        medium,
        ink,
        muted,
        sky,
        green,
        surface,
        border,
        y,
        fish,
        apple,
        ..
    } = *ctx;
    let card = |a| (ctx.panel)(a, 13., color(ctx.surface, 0.45), ctx.border);
    let trend = fish && drawer.controls[0].1;
    let footer = if fish { h - 29. } else { y + 2. };
    if !(trend && drawer.species.is_some()) {
        text(
            &drawer.more,
            rect(399., footer, 72., 24.),
            11.,
            bold,
            if apple { 0xf5f5f7 } else { sky },
            true,
        )?;
    }
    if trend {
        let trend_card = rect(15., y + 44., 454., 140.);
        fill_linear_rect(
            target,
            trend_card,
            13.,
            &[
                (0., color(surface, if light { 0.56 } else { 0.50 })),
                (1., color(surface, if light { 0.40 } else { 0.36 })),
            ],
            true,
        )?;
        panel(trend_card, 13., color(0, 0.), border);
        fill_linear_rect(
            target,
            rect(28., y + 44.8, 428., 1.0),
            0.5,
            &[
                (0., color(0xffffff, 0.)),
                (0.5, color(0xffffff, if light { 0.72 } else { 0.16 })),
                (1., color(0xffffff, 0.)),
            ],
            false,
        )?;
        text(
            &drawer.trend_title,
            rect(29., y + 47., 105., 20.),
            11.,
            bold,
            ink,
            false,
        )?;
        let palette = if apple {
            [0x0a84ff, 0xbf5af2, 0xff375f, 0x5e5ce6]
        } else {
            [0x34d399, 0x38bdf8, 0xfbbf24, 0xfb7185]
        };
        for (i, label) in drawer.trend_labels.iter().take(4).enumerate() {
            let x = 134. + 84. * i as f32;
            let active = drawer.hidden & (1 << i) == 0;
            panel(
                rect(x, y + 49., 79., 17.),
                8.5,
                if active {
                    color(palette[i], if light { 0.11 } else { 0.13 })
                } else {
                    color(surface, 0.35)
                },
                if active {
                    color(palette[i], 0.36)
                } else {
                    color(muted, 0.16)
                },
            );
            solid(
                rect(x + 6., y + 54.8, 5.5, 5.5),
                2.75,
                if active { palette[i] } else { muted },
            );
            text(
                label,
                rect(x + 12., y + 48., 66., 18.),
                if label.chars().count() > 10 { 8. } else { 9. },
                medium,
                if active { ink } else { muted },
                true,
            )?;
            if !active {
                panel(
                    rect(x + 21., y + 57.2, 46., 1.0),
                    0.5,
                    color(muted, 0.58),
                    color(0, 0.),
                );
            }
        }
        let pts = &drawer.trend;
        if pts.is_empty() {
            text(
                &drawer.trend_empty,
                rect(24., y + 90., 436., 62.),
                11.,
                medium,
                muted,
                true,
            )?;
        } else {
            let rate =
                (pts.iter().fold(10_f32, |m, p| m.max(p[1]).max(p[2])) * 1.15 / 10.).ceil() * 10.;
            let count =
                (pts.iter().fold(6_f32, |m, p| m.max(p[3]).max(p[4])) * 1.18 / 5.).ceil() * 5.;
            // Dual Y-axis unit micro-labels (matching v0.3.0-beta.2 IslandTrendChart)
            if !drawer.unit.is_empty() {
                text(
                    &drawer.unit,
                    rect(18., y + 66., 40., 12.),
                    7.8,
                    medium,
                    muted,
                    true,
                )?;
            }
            let right_unit = if drawer.count_unit.is_empty() {
                if ctx.beach { "只" } else { "条" }
            } else {
                drawer.count_unit.as_str()
            };
            text(
                right_unit,
                rect(424., y + 66., 38., 12.),
                7.8,
                medium,
                muted,
                true,
            )?;
            let grid_dash = make_dash_style(d2d, &[3.0, 3.0])?;
            for n in 0..=2 {
                let a = n as f32 / 2.;
                let gy = y + 155. - a * 73.;
                if n == 0 {
                    panel(
                        rect(58., gy, 368., 1.),
                        0.,
                        color(muted, 0.24),
                        color(0, 0.),
                    );
                } else {
                    unsafe {
                        let gbrush = target.CreateSolidColorBrush(&color(muted, 0.16), None)?;
                        target.DrawLine(
                            d2d_point!(58., gy),
                            d2d_point!(426., gy),
                            &gbrush,
                            1.0,
                            &grid_dash,
                        );
                    }
                }
                for (x, peak) in [(18., rate), (426., count)] {
                    text(
                        &format!("{:.0}", a * peak),
                        rect(x, gy - 7.5, 38., 15.),
                        8.6,
                        medium,
                        muted,
                        true,
                    )?;
                }
            }
            let px = |i: usize| {
                if pts.len() == 1 {
                    242.
                } else {
                    58. + 368. * i as f32 / (pts.len() - 1) as f32
                }
            };
            for (i, p) in pts.iter().enumerate() {
                let is_hovered = drawer.point == Some(i);
                text(
                    &format!("{:02}:00", p[0] as u32),
                    rect(px(i) - 18., y + 158., 36., 16.),
                    8.6,
                    if is_hovered { bold } else { medium },
                    if is_hovered { ink } else { muted },
                    true,
                )?;
            }
            let series_styles: [(f32, Option<&[f32]>); 4] = [
                (2.0, None),
                (1.6, Some(&[4.0, 3.0])),
                (1.5, None),
                (1.35, Some(&[3.0, 2.5])),
            ];
            for (k, &rgb) in palette.iter().enumerate() {
                if drawer.hidden & (1 << k) != 0 {
                    continue;
                }
                let coords: Vec<(f32, f32)> = pts
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let x = px(i);
                        let denom = if k < 2 { rate } else { count };
                        let v = y + 155. - 73. * (p[k + 1] / denom).clamp(0., 1.);
                        (x, v)
                    })
                    .collect();
                if k < 2 && coords.len() >= 2 {
                    fill_smooth_trend_area(
                        target,
                        d2d,
                        &coords,
                        y + 155.,
                        y + 82.,
                        rgb,
                        if k == 0 {
                            if light { 0.22 } else { 0.24 }
                        } else if light {
                            0.09
                        } else {
                            0.10
                        },
                    )?;
                }
                let (stroke_w, dash) = series_styles[k];
                if coords.len() >= 2 {
                    stroke_smooth_trend_line(target, d2d, &coords, rgb, 0.96, stroke_w, dash)?;
                }
                let last_idx = coords.len().saturating_sub(1);
                for (i, &(x, v)) in coords.iter().enumerate() {
                    let emphasized = drawer.point == Some(i) || (drawer.point.is_none() && i == last_idx && k == 0);
                    let halo = if emphasized { 5.4 } else { 3.6 };
                    let dot = if emphasized { 2.7 } else { 2.0 };
                    panel(
                        rect(x - halo, v - halo, halo * 2., halo * 2.),
                        halo,
                        color(rgb, if emphasized { 0.34 } else { 0.20 }),
                        color(0, 0.),
                    );
                    solid(rect(x - dot, v - dot, dot * 2., dot * 2.), dot, rgb);
                    solid(rect(x - 0.85, v - 0.85, 1.7, 1.7), 0.85, 0xffffff);
                }
            }
            if let Some(i) = drawer.point.filter(|i| *i < pts.len()) {
                let p = pts[i];
                let guide_dash = make_dash_style(d2d, &[3.0, 2.5])?;
                unsafe {
                    let gbrush = target.CreateSolidColorBrush(&color(sky, 0.55), None)?;
                    target.DrawLine(
                        d2d_point!(px(i), y + 74.),
                        d2d_point!(px(i), y + 157.),
                        &gbrush,
                        1.1,
                        &guide_dash,
                    );
                }
                let left = if px(i) < 242. { 158. } else { 60. };
                let tip_rect = rect(left, y + 76., 264., 46.);
                panel(
                    tip_rect,
                    9.,
                    color(
                        if light {
                            0xffffff
                        } else if apple {
                            0x1c1c1e
                        } else {
                            0x0c1424
                        },
                        0.96,
                    ),
                    if apple {
                        color(0xffffff, 0.16)
                    } else {
                        color(sky, if light { 0.32 } else { 0.42 })
                    },
                );
                panel(
                    rect(left + 6., y + 82., 36., 34.),
                    6.,
                    color(sky, 0.14),
                    color(sky, 0.28),
                );
                text(
                    &format!("{:02}:00", p[0] as u32),
                    rect(left + 6., y + 82., 36., 34.),
                    9.2,
                    bold,
                    if apple { ink } else { sky },
                    true,
                )?;
                for k in 0..4 {
                    let label = drawer.trend_labels.get(k).map_or("", String::as_str);
                    let value = if k < 2 {
                        format!("{:.1}{}", p[k + 1], drawer.unit)
                    } else {
                        format!("{:.0}", p[k + 1])
                    };
                    let kx = left + 47. + (k % 2) as f32 * 106.;
                    let ky = y + 79. + (k / 2) as f32 * 20.;
                    solid(rect(kx, ky + 7., 4.2, 4.2), 2.1, palette[k]);
                    text(
                        label,
                        rect(kx + 7., ky, 44., 18.),
                        8.2,
                        medium,
                        muted,
                        false,
                    )?;
                    text(
                        &value,
                        rect(kx + 50., ky, 54., 18.),
                        8.8,
                        bold,
                        if apple { ink } else { palette[k] },
                        false,
                    )?;
                }
            }
        }
        if let Some(sp) = &drawer.species {
            return draw_species_panel(ctx, drawer, sp);
        }
        text(
            drawer.filters.first().map_or("", String::as_str),
            rect(20., y + 190., 430., 22.),
            11.,
            bold,
            ink,
            false,
        )?;
    } else if fish || drawer.debug {
        let w = 454. / drawer.filters.len().max(1) as f32;
        for (i, label) in drawer.filters.iter().enumerate() {
            let a = rect(
                15. + i as f32 * w,
                y + if fish { 42. } else { 34. },
                w - 3.,
                23.,
            );
            panel(a, 10., color(muted, 0.12), border);
            text(label, a, 10., medium, ink, true)?;
        }
    }
    let top = y + if trend {
        215.
    } else if fish || drawer.debug {
        69.
    } else {
        33.
    };
    let show_detail = drawer.debug && drawer.selection.is_some();
    if fish || drawer.debug {
        card(rect(
            15.,
            top - 3.,
            454.,
            h - top - if show_detail { 105. } else { 27. },
        ));
    }
    if let Some((title, detail)) = &drawer.selection {
        card(rect(15., h - 98., 454., 67.));
        text(title, rect(26., h - 92., 432., 24.), 11., bold, ink, false)?;
        text(
            detail,
            rect(26., h - 67., 432., 24.),
            10.,
            medium,
            muted,
            false,
        )?;
    }
    for (i, (label, warn)) in drawer.rows.iter().enumerate() {
        let ry = top + i as f32 * 23.;
        if drawer.selection.as_ref().is_some_and(|s| s.0 == *label) {
            panel(
                rect(18., ry, 448., 22.),
                7.,
                color(green, 0.12),
                color(green, 0.30),
            );
        } else if i % 2 == 1 {
            panel(
                rect(18., ry, 448., 22.),
                6.,
                color(muted, 0.06),
                color(0, 0.),
            );
        }
        text(
            label,
            rect(23., ry, 438., 22.),
            11.,
            medium,
            if *warn { 0xf97373 } else { ink },
            false,
        )?;
    }
    text(
        &drawer.status,
        rect(
            if fish { 152. } else { 16. },
            h - 23.,
            if fish { 110. } else { 452. },
            18.,
        ),
        10.,
        medium,
        muted,
        true,
    )?;

    Ok(())
}

fn draw_drawer(ctx: &DrawerPaint<'_>, drawer: &crate::Drawer, f: &Capsule) -> Result<()> {
    let DrawerPaint {
        y,
        fish,
        panel,
        muted,
        border,
        pick,
        sky,
        line,
        solid,
        text,
        bold,
        medium,
        ink,
        surface,
        apple,
        ..
    } = *ctx;
    let width = if fish {
        113.5
    } else {
        306. / drawer.controls.len().max(1) as f32
    };
    if apple {
        // Apple segmented capsule: one frosted track, a white-glass selected pill,
        // and words only (the old coloured icons are removed).
        panel(
            rect(15., y + 7., 454., 27.),
            13.5,
            color(0xffffff, 0.065),
            color(0xffffff, 0.10),
        );
    } else if fish {
        panel(
            rect(15., y + 8., 454., 29.),
            12.,
            color(muted, 0.13),
            border,
        );
    }
    for (i, (label, selected)) in drawer.controls.iter().enumerate() {
        let area = if apple {
            rect(
                15. + i as f32 * (454. / drawer.controls.len().max(1) as f32) + 3.,
                y + 10.,
                (454. / drawer.controls.len().max(1) as f32) - 6.,
                21.,
            )
        } else {
            rect(
                if fish { 18. } else { 10. } + i as f32 * width,
                y + if fish { 11. } else { 5. },
                width - 6.,
                22.,
            )
        };
        if *selected {
            if apple {
                fill_linear_rect(
                    ctx.target,
                    area,
                    10.5,
                    &[
                        (0., color(0xffffff, 0.17)),
                        (1., color(0xffffff, 0.10)),
                    ],
                    true,
                )?;
                panel(area, 10.5, color(0, 0.), color(0xffffff, 0.22));
            } else {
                fill_linear_rect(
                    ctx.target,
                    area,
                    10.,
                    &[
                        (0., color(pick(0xffffff, 0x3b4d66), 0.96)),
                        (1., color(pick(0xf1f5f9, 0x283548), 0.96)),
                    ],
                    true,
                )?;
                panel(area, 10., color(0, 0.), color(sky, if ctx.light { 0.34 } else { 0.32 }));
            }
        }
        if apple {
            text(
                label,
                area,
                10.5,
                if *selected { bold } else { medium },
                if *selected { 0xf5f5f7 } else { 0x98989d },
                true,
            )?;
            continue;
        }
        let rgb = if *selected { sky } else { muted };
        if fish {
            let x = 45. + i as f32 * width;
            let v = y + 22.;
            match i {
                0 => line(
                    &[
                        (x, v + 3.),
                        (x + 4., v - 1.),
                        (x + 7., v + 1.),
                        (x + 11., v - 4.),
                    ],
                    rgb,
                ),
                1 => {
                    line(
                        &[
                            (x, v - 3.),
                            (x + 4., v - 3.),
                            (x + 4., v + 3.),
                            (x + 10., v + 3.),
                        ],
                        rgb,
                    );
                    for a in [x, x + 10.] {
                        solid(
                            rect(a - 2., v + if a == x { -5. } else { 1. }, 4., 4.),
                            2.,
                            rgb,
                        );
                    }
                }
                2 => {
                    line(
                        &[
                            (x, v - 1.),
                            (x + 5., v - 4.),
                            (x + 10., v - 1.),
                            (x + 5., v + 2.),
                            (x, v - 1.),
                        ],
                        rgb,
                    );
                    line(&[(x, v + 2.), (x + 5., v + 5.), (x + 10., v + 2.)], rgb);
                }
                _ => line(
                    &[
                        (x, v + 3.),
                        (x + 8., v + 3.),
                        (x + 8., v),
                        (x + 2., v),
                        (x + 2., v - 4.),
                        (x + 10., v - 4.),
                    ],
                    rgb,
                ),
            }
            text(
                label,
                rect(x + 14., v - 11., 53., 22.),
                10.,
                bold,
                rgb,
                true,
            )?;
        } else {
            text(label, area, 10., bold, rgb, true)?;
        }
    }
    if let Some(s) = &drawer.strategy {
        draw_strategy(ctx, drawer, s)?;
    } else if let Some(versions) = &drawer.versions {
        draw_versions(ctx, drawer, versions)?;
    } else if let Some(history) = &drawer.history {
        draw_history(ctx, drawer, history)?;
    } else {
        draw_trend_and_rows(ctx, drawer)?;
    }
    if drawer.menu {
        // Sleek floating glass quick-action pill anchored at bottom-right above "更多"
        // so the top 4-tab switcher is never obscured.
        let menu_rect = rect(152., ctx.h - 66., 314., 32.);
        fill_linear_rect(
            ctx.target,
            menu_rect,
            10.,
            &[
                (0., color(surface, if ctx.light { 0.97 } else { 0.96 })),
                (1., color(pick(0xf1f5f9, 0x0f172a), 0.96)),
            ],
            true,
        )?;
        panel(menu_rect, 10., color(0, 0.), color(sky, if ctx.light { 0.34 } else { 0.40 }));
        fill_linear_rect(
            ctx.target,
            rect(164., ctx.h - 65.2, 290., 1.0),
            0.5,
            &[
                (0., color(0xffffff, 0.)),
                (0.5, color(0xffffff, if ctx.light { 0.80 } else { 0.22 })),
                (1., color(0xffffff, 0.)),
            ],
            false,
        )?;
        let labels = if drawer.more.chars().any(|c| ('一'..='鿿').contains(&c)) {
            [
                "返回顶部",
                if f.locked { "解锁" } else { "锁定" },
                "收起",
                "关闭",
            ]
        } else {
            [
                "Top",
                if f.locked { "Unlock" } else { "Lock" },
                "Collapse",
                "Close",
            ]
        };
        let seg_w = 314. / 4.;
        for (i, label) in labels.iter().enumerate() {
            if i > 0 {
                panel(
                    rect(152. + i as f32 * seg_w, ctx.h - 58., 1., 16.),
                    0.5,
                    color(muted, 0.22),
                    color(0, 0.),
                );
            }
            text(
                label,
                rect(152. + i as f32 * seg_w, ctx.h - 66., seg_w, 32.),
                9.8,
                bold,
                if i == 3 { muted } else { ink },
                true,
            )?;
        }
    }
    if let Some(t) = drawer.scrollbar() {
        // Match the transparent track and neutral thumb of the WebView theme.
        // Keep the pointer target wider than the visual mark.
        let (width, alpha) = if drawer.scroll_hover {
            (4., 0.64)
        } else {
            (2., 0.24)
        };
        panel(
            rect(472. - width / 2., t.thumb, width, t.length),
            width / 2.,
            color(muted, alpha),
            color(0, 0.),
        );
    }

    Ok(())
}
