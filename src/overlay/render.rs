//! 배치 결과를 Direct2D로 메모리 비트맵에 그립니다.
//!
//! 소프트웨어 렌더 타깃을 쓰므로 GPU 메모리를 점유하지 않습니다.

use std::cell::RefCell;
use std::collections::HashMap;

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_ALIASED, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT, D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, HBITMAP, HDC, HGDIOBJ, SelectObject,
};
use windows::core::{BOOL, HSTRING, Result, w};

use super::layout::{Item, Layout, Measure, Rect};
use crate::threshold::Level;

const fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

const TRANSPARENT: D2D1_COLOR_F = rgba(0.0, 0.0, 0.0, 0.0);
const BACKGROUND: D2D1_COLOR_F = rgba(0.06, 0.06, 0.07, 0.80);
const LABEL: D2D1_COLOR_F = rgba(0.66, 0.69, 0.74, 1.0);
const SEPARATOR: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.22);
const BAR_TRACK: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.14);
const BAR_NORMAL: D2D1_COLOR_F = rgba(0.42, 0.74, 1.0, 1.0);
const GRIP: D2D1_COLOR_F = rgba(1.0, 1.0, 1.0, 0.35);
const BADGE: D2D1_COLOR_F = rgba(0.30, 0.85, 0.45, 1.0);

/// 항목 이름의 글자색입니다. 항목을 한눈에 구분하도록 종류마다 다른 색을 씁니다.
/// 주의(노란색)·위험(빨간색)과 헷갈리지 않는 색으로 골랐습니다.
fn label_color(label: &str) -> D2D1_COLOR_F {
    if label.starts_with("CPU") {
        rgba(0.38, 0.72, 1.0, 1.0) // 하늘색
    } else if label.starts_with("RAM") {
        rgba(0.74, 0.58, 1.0, 1.0) // 보라색
    } else if label.starts_with("GPU") {
        rgba(0.46, 0.85, 0.52, 1.0) // 초록색
    } else {
        LABEL
    }
}

/// 값의 글자색입니다. 정상은 흰색, 주의는 노란색, 위험은 빨간색입니다.
fn level_color(level: Level) -> D2D1_COLOR_F {
    match level {
        Level::Normal => rgba(1.0, 1.0, 1.0, 1.0),
        Level::Warning => rgba(1.0, 0.82, 0.25, 1.0),
        Level::Danger => rgba(1.0, 0.36, 0.36, 1.0),
    }
}

fn d2d_rect(r: &Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

/// 글꼴 하나에 대한 DirectWrite 자원입니다.
struct Font {
    family: String,
    size: f32,
    left: IDWriteTextFormat,
    right: IDWriteTextFormat,
    line_height: f32,
    /// 문자열별 폭 캐시입니다. 매 주기 같은 문자열을 다시 재지 않게 합니다.
    widths: RefCell<HashMap<String, f32>>,
}

/// 그림을 그릴 메모리 비트맵과 그 비트맵이 선택된 DC입니다.
struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    width: i32,
    height: i32,
}

impl Surface {
    fn new(width: i32, height: i32) -> Result<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // 음수 높이는 위에서 아래로 저장하는 비트맵을 뜻합니다.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: info는 유효한 32비트 비트맵 정보이고, 만든 DC와 비트맵은 Drop에서 해제합니다.
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = std::ptr::null_mut();
            let bitmap = match CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                Ok(bitmap) => bitmap,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e);
                }
            };
            let previous = SelectObject(dc, bitmap.into());
            Ok(Self {
                dc,
                bitmap,
                previous,
                width,
                height,
            })
        }
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        // SAFETY: new에서 만든 DC와 비트맵을 한 번만 해제합니다.
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

/// 그리기에 덧붙이는 표시입니다.
#[derive(Debug, Clone, Copy, Default)]
pub struct Decorations {
    /// 오른쪽 아래 크기 조절 손잡이를 그립니다.
    pub grip: bool,
    /// 새 버전이 있다는 표시를 그립니다.
    pub update_badge: bool,
}

/// 시스템에 설치된 글꼴 패밀리 이름 목록입니다. 한국어 이름이 있으면 한국어 이름을 씁니다.
pub fn font_families() -> Result<Vec<String>> {
    // SAFETY: DirectWrite 호출의 포인터 인자는 모두 호출 동안 유효합니다.
    unsafe {
        let factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let mut collection = None;
        factory.GetSystemFontCollection(&mut collection, false)?;
        let collection = collection.expect("성공하면 글꼴 목록을 돌려줍니다");

        let mut families = Vec::new();
        for index in 0..collection.GetFontFamilyCount() {
            let names = collection.GetFontFamily(index)?.GetFamilyNames()?;
            let mut name_index = 0;
            let mut exists = BOOL(0);
            for locale in [w!("ko-kr"), w!("en-us")] {
                names.FindLocaleName(locale, &mut name_index, &mut exists)?;
                if exists.as_bool() {
                    break;
                }
            }
            if !exists.as_bool() {
                name_index = 0;
            }
            let mut name = vec![0u16; names.GetStringLength(name_index)? as usize + 1];
            names.GetString(name_index, &mut name)?;
            name.pop();
            families.push(String::from_utf16_lossy(&name));
        }
        Ok(families)
    }
}

pub struct Renderer {
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    font: Option<Font>,
    surface: Option<Surface>,
    // target이 factory를 참조하므로 마지막에 버립니다.
    _d2d: ID2D1Factory,
}

impl Renderer {
    pub fn new() -> Result<Self> {
        // SAFETY: 팩토리와 렌더 타깃 생성은 유효한 인자로 호출합니다.
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let target = d2d.CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                // 좌표를 픽셀 단위로 쓰도록 96 DPI로 고정합니다. 배율은 글자 크기에 반영합니다.
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            })?;
            // 투명 배경 위에서는 ClearType을 쓸 수 없으므로 회색조 안티에일리어싱을 씁니다.
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&TRANSPARENT, None)?;
            Ok(Self {
                dwrite,
                target,
                brush,
                font: None,
                surface: None,
                _d2d: d2d,
            })
        }
    }

    /// 글꼴과 크기(픽셀)를 정합니다. 이전과 같으면 아무것도 하지 않습니다.
    pub fn set_font(&mut self, family: &str, size: f32) -> Result<()> {
        if let Some(font) = &self.font
            && font.family == family
            && font.size == size
        {
            return Ok(());
        }

        let format = |alignment| -> Result<IDWriteTextFormat> {
            // SAFETY: 문자열 인자는 호출 동안 유효합니다.
            unsafe {
                let format = self.dwrite.CreateTextFormat(
                    &HSTRING::from(family),
                    None,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("ko-kr"),
                )?;
                format.SetTextAlignment(alignment)?;
                format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                Ok(format)
            }
        };
        let left = format(DWRITE_TEXT_ALIGNMENT_LEADING)?;
        let right = format(DWRITE_TEXT_ALIGNMENT_TRAILING)?;
        let line_height = self.text_metrics(&left, "0")?.height;

        self.font = Some(Font {
            family: family.to_string(),
            size,
            left,
            right,
            line_height,
            widths: RefCell::new(HashMap::new()),
        });
        Ok(())
    }

    fn text_metrics(&self, format: &IDWriteTextFormat, text: &str) -> Result<DWRITE_TEXT_METRICS> {
        let text: Vec<u16> = text.encode_utf16().collect();
        let mut metrics = DWRITE_TEXT_METRICS::default();
        // SAFETY: text와 format은 호출 동안 유효하고 metrics는 유효한 출력 포인터입니다.
        unsafe {
            self.dwrite
                .CreateTextLayout(&text, format, f32::MAX, f32::MAX)?
                .GetMetrics(&mut metrics)?;
        }
        Ok(metrics)
    }

    fn font(&self) -> &Font {
        self.font.as_ref().expect("set_font를 먼저 호출합니다")
    }

    pub fn line_height(&self) -> f32 {
        self.font().line_height
    }

    /// 문자열의 폭(픽셀)을 구합니다.
    pub fn text_width(&self, text: &str) -> f32 {
        let font = self.font();
        if let Some(width) = font.widths.borrow().get(text) {
            return *width;
        }
        let width = self
            .text_metrics(&font.left, text)
            .map(|m| m.widthIncludingTrailingWhitespace)
            .expect("이미 만든 글꼴로 문자열 폭을 잽니다");
        font.widths.borrow_mut().insert(text.to_string(), width);
        width
    }

    /// 배치 계산에 넘길 글자 크기 정보를 만들어 `f`를 호출합니다.
    pub fn with_measure<T>(&self, f: impl FnOnce(&Measure) -> T) -> T {
        f(&Measure {
            line_height: self.line_height(),
            width: &|text| self.text_width(text),
        })
    }

    /// 배치 결과를 그리고, 그림이 담긴 DC와 크기(픽셀)를 돌려줍니다.
    pub fn draw(&mut self, layout: &Layout, decorations: Decorations) -> Result<(HDC, i32, i32)> {
        let width = layout.width.ceil().max(1.0) as i32;
        let height = layout.height.ceil().max(1.0) as i32;
        if !matches!(&self.surface, Some(s) if s.width == width && s.height == height) {
            self.surface = Some(Surface::new(width, height)?);
        }
        let dc = self.surface.as_ref().expect("바로 위에서 만들었습니다").dc;
        let font = self.font.as_ref().expect("set_font를 먼저 호출합니다");
        let radius = font.line_height * 0.3;

        // SAFETY: dc는 width×height 비트맵이 선택된 유효한 DC이고, 그리기 호출의 인자는
        // 호출 동안 유효합니다.
        unsafe {
            self.target.BindDC(
                dc,
                &RECT {
                    left: 0,
                    top: 0,
                    right: width,
                    bottom: height,
                },
            )?;
            self.target.BeginDraw();
            self.target.Clear(Some(&TRANSPARENT));

            let fill = |rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F| {
                self.brush.SetColor(&color);
                self.target.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect,
                        radiusX: radius,
                        radiusY: radius,
                    },
                    &self.brush,
                );
            };
            let text = |rect: &Rect, text: &str, format: &IDWriteTextFormat, color| {
                let text: Vec<u16> = text.encode_utf16().collect();
                self.brush.SetColor(&color);
                self.target.DrawText(
                    &text,
                    format,
                    &d2d_rect(rect),
                    &self.brush,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            };

            // 배경을 그립니다. 손잡이가 놓이는 배경은 오른쪽 아래 모서리를 각지게 그려서
            // 모서리 끝까지 마우스로 잡을 수 있게 합니다.
            let frame = layout.frame();
            let background = |rect: &Rect| {
                let whole = d2d_rect(rect);
                if !(decorations.grip && *rect == frame) {
                    return fill(whole, radius, BACKGROUND);
                }
                let x = (whole.right - radius).round();
                let y = (whole.bottom - radius).round();
                let left_part = D2D_RECT_F { right: x, ..whole };
                let top_right_part = D2D_RECT_F {
                    left: x,
                    bottom: y,
                    ..whole
                };
                for clip in [left_part, top_right_part] {
                    self.target
                        .PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
                    fill(whole, radius, BACKGROUND);
                    self.target.PopAxisAlignedClip();
                }
                let corner = D2D_RECT_F {
                    left: x,
                    top: y,
                    ..whole
                };
                fill(corner, 0.0, BACKGROUND);
            };

            // 카드형은 카드마다 배경을 그리고, 그 밖에는 창 전체에 배경을 그립니다.
            let has_panels = layout.items.iter().any(|i| matches!(i, Item::Panel { .. }));
            if !has_panels {
                background(&frame);
            }

            for item in &layout.items {
                match item {
                    Item::Panel { rect } => background(rect),
                    Item::Separator { rect } => fill(d2d_rect(rect), 0.0, SEPARATOR),
                    Item::Label { rect, text: label } => {
                        text(rect, label, &font.left, label_color(label))
                    }
                    Item::Value {
                        rect,
                        text: value,
                        level,
                    } => text(rect, value, &font.right, level_color(*level)),
                    Item::Bar {
                        rect,
                        fraction,
                        level,
                    } => {
                        let bar_radius = rect.h / 2.0;
                        fill(d2d_rect(rect), bar_radius, BAR_TRACK);
                        if *fraction > 0.0 {
                            let filled = Rect {
                                // 둥근 모서리가 찌그러지지 않도록 최소 폭을 막대 높이로 둡니다.
                                w: (rect.w * fraction).max(rect.h),
                                ..*rect
                            };
                            let color = match level {
                                Level::Normal => BAR_NORMAL,
                                other => level_color(*other),
                            };
                            fill(d2d_rect(&filled), bar_radius, color);
                        }
                    }
                }
            }

            let unit = (font.line_height * 0.1).max(1.5);
            if decorations.grip {
                // 오른쪽 아래 모서리에 점 세 개를 계단 모양으로 그립니다.
                for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)] {
                    let right = frame.right() - unit * (1.0 + column * 2.0);
                    let bottom = frame.bottom() - unit * (1.0 + row * 2.0);
                    let dot = D2D_RECT_F {
                        left: right - unit,
                        top: bottom - unit,
                        right,
                        bottom,
                    };
                    fill(dot, 0.0, GRIP);
                }
            }
            if decorations.update_badge {
                // 오른쪽 위 모서리에 작은 원을 그립니다.
                let size = unit * 3.0;
                let badge = D2D_RECT_F {
                    left: width as f32 - size - unit,
                    top: unit,
                    right: width as f32 - unit,
                    bottom: unit + size,
                };
                fill(badge, size / 2.0, BADGE);
            }

            self.target.EndDraw(None, None)?;
        }
        Ok((dc, width, height))
    }
}
