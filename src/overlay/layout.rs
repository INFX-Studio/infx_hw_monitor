//! 표시 항목을 가로형, 세로형, 카드형으로 배치합니다.
//!
//! 글자 폭은 밖에서 받아 오므로 이 모듈은 그리기 API에 의존하지 않습니다.
//! 기본 간격은 줄 높이에 비례하므로 글자 크기를 바꾸면 내용이 같은 비율로 바뀝니다. 사용자가 창을 더 크게
//! 정하면 남는 만큼을 여백으로 나눠 넣습니다.

use serde::{Deserialize, Serialize};

use super::metrics::{Metric, Value};
use crate::threshold::Level;

/// 표시 스타일입니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Style {
    /// 모든 항목을 한 줄로 나열합니다.
    #[default]
    Horizontal,
    /// 항목을 한 줄에 하나씩 나열합니다.
    Vertical,
    /// 항목마다 이름, 값, 사용률 막대를 담은 카드로 표시합니다.
    Card,
}

/// 글자 크기 정보입니다.
pub struct Measure<'a> {
    pub line_height: f32,
    pub width: &'a dyn Fn(&str) -> f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn right(&self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
}

/// 그릴 요소 하나입니다.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    /// 항목 이름입니다. 왼쪽 정렬로 그립니다.
    Label { rect: Rect, text: String },
    /// 값입니다. 자리 안에서 오른쪽 정렬로 그립니다.
    Value {
        rect: Rect,
        text: String,
        level: Level,
    },
    /// 사용률 막대입니다. `fraction`은 0.0~1.0입니다.
    Bar {
        rect: Rect,
        fraction: f32,
        level: Level,
    },
    /// 항목 사이 구분선입니다.
    Separator { rect: Rect },
    /// 카드 배경입니다.
    Panel { rect: Rect },
}

/// 배치 결과입니다. `width`와 `height`가 오버레이 창의 크기가 됩니다.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub width: f32,
    pub height: f32,
    pub items: Vec<Item>,
}

impl Layout {
    /// 크기 조절 손잡이가 놓이는 배경 영역입니다.
    /// 카드형에서는 마지막 카드, 그 밖에는 창 전체입니다.
    pub fn frame(&self) -> Rect {
        self.items
            .iter()
            .rev()
            .find_map(|item| match item {
                Item::Panel { rect } => Some(*rect),
                _ => None,
            })
            .unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                w: self.width,
                h: self.height,
            })
    }
}

/// 표시 항목을 스타일에 맞게 배치합니다.
///
/// `min_size`는 사용자가 정한 창 크기입니다. 내용에 필요한 크기보다 크면 남는 만큼을 여백으로
/// 나눠 넣어 그 크기에 맞추고, 작으면 내용에 필요한 크기를 그대로 씁니다. 글자 크기는 바뀌지 않습니다.
pub fn layout(style: Style, metrics: &[Metric], measure: &Measure, min_size: (f32, f32)) -> Layout {
    let build = |extra: (f32, f32)| match style {
        Style::Horizontal => horizontal(metrics, measure, extra),
        Style::Vertical => vertical(metrics, measure, extra),
        Style::Card => card(metrics, measure, extra),
    };
    let natural = build((0.0, 0.0));
    let extra = (
        (min_size.0 - natural.width).max(0.0),
        (min_size.1 - natural.height).max(0.0),
    );
    if extra == (0.0, 0.0) {
        return natural;
    }
    let mut grown = build(extra);
    // 좌표를 더해 구한 크기는 계산 오차로 정한 크기를 아주 조금 넘을 수 있고, 그러면 픽셀로
    // 올림할 때 1픽셀이 늘어납니다. 늘린 방향은 정한 크기를 그대로 씁니다.
    if extra.0 > 0.0 {
        grown.width = min_size.0;
    }
    if extra.1 > 0.0 {
        grown.height = min_size.1;
    }
    grown
}

struct Spacing {
    line: f32,
    /// 창 가장자리 좌우 여백
    pad_x: f32,
    /// 창 가장자리 상하 여백
    pad_y: f32,
    /// 이름과 값, 값과 값 사이
    gap: f32,
    /// 항목과 항목 사이
    group_gap: f32,
}

impl Spacing {
    fn new(measure: &Measure) -> Self {
        let line = measure.line_height;
        Self {
            line,
            pad_x: line * 0.5,
            pad_y: line * 0.2,
            gap: line * 0.35,
            group_gap: line * 0.9,
        }
    }
}

/// 값이 바뀌어도 폭이 흔들리지 않도록 예시 문자열과 실제 문자열 중 넓은 쪽을 자리 폭으로 씁니다.
fn slot_width(value: &Value, measure: &Measure) -> f32 {
    (measure.width)(value.template).max((measure.width)(&value.text))
}

fn value_item(value: &Value, rect: Rect) -> Item {
    Item::Value {
        rect,
        text: value.text.clone(),
        level: value.level,
    }
}

/// 한 줄에 이름과 값들을 왼쪽부터 놓고, 다음 요소가 올 x 좌표를 돌려줍니다.
fn place_line(
    metric: &Metric,
    x: f32,
    y: f32,
    label_width: f32,
    s: &Spacing,
    measure: &Measure,
    items: &mut Vec<Item>,
) -> f32 {
    items.push(Item::Label {
        rect: Rect {
            x,
            y,
            w: label_width,
            h: s.line,
        },
        text: metric.label.clone(),
    });
    let mut x = x + label_width;
    for value in &metric.values {
        x += s.gap;
        let w = slot_width(value, measure);
        items.push(value_item(value, Rect { x, y, w, h: s.line }));
        x += w;
    }
    x
}

fn horizontal(metrics: &[Metric], measure: &Measure, extra: (f32, f32)) -> Layout {
    let s = Spacing::new(measure);
    let separator_width = (s.line * 0.06).max(1.0);
    // 남는 너비는 항목마다 똑같이 나눠 양옆 여백으로, 남는 높이는 위아래 여백으로 넣습니다.
    let spread = extra.0 / metrics.len().max(1) as f32;
    let group_gap = s.group_gap + spread;
    let top = s.pad_y + extra.1 / 2.0;
    let mut items = Vec::new();
    let mut x = s.pad_x + spread / 2.0;

    for (index, metric) in metrics.iter().enumerate() {
        if index > 0 {
            x += group_gap / 2.0;
            items.push(Item::Separator {
                rect: Rect {
                    x: x - separator_width / 2.0,
                    y: top + s.line * 0.15,
                    w: separator_width,
                    h: s.line * 0.7,
                },
            });
            x += group_gap / 2.0;
        }
        let label_width = (measure.width)(&metric.label);
        x = place_line(metric, x, top, label_width, &s, measure, &mut items);
    }

    Layout {
        width: x + spread / 2.0 + s.pad_x,
        height: s.line + s.pad_y * 2.0 + extra.1,
        items,
    }
}

fn vertical(metrics: &[Metric], measure: &Measure, extra: (f32, f32)) -> Layout {
    let s = Spacing::new(measure);
    let label_width = metrics
        .iter()
        .map(|m| (measure.width)(&m.label))
        .fold(0.0, f32::max);
    // 남는 높이는 줄마다 똑같이 나눠 위아래 여백으로, 남는 너비는 양옆 여백으로 넣습니다.
    let spread = extra.1 / metrics.len().max(1) as f32;
    let left = s.pad_x + extra.0 / 2.0;
    let mut items = Vec::new();
    let mut right = left;
    let mut y = s.pad_y + spread / 2.0;

    for metric in metrics {
        let end = place_line(metric, left, y, label_width, &s, measure, &mut items);
        right = right.max(end);
        y += s.line + spread;
    }

    Layout {
        width: right + extra.0 / 2.0 + s.pad_x,
        height: y - spread / 2.0 + s.pad_y,
        items,
    }
}

fn card(metrics: &[Metric], measure: &Measure, extra: (f32, f32)) -> Layout {
    let s = Spacing::new(measure);
    let outer = s.line * 0.25;
    let inner = s.line * 0.45;
    let card_gap = s.line * 0.3;
    let bar_height = s.line * 0.2;
    let bar_margin = s.line * 0.12;
    let min_width = s.line * 5.5;

    // 카드 높이를 가장 큰 카드에 맞춥니다.
    let content_height = |metric: &Metric| {
        metric
            .values
            .iter()
            .map(|v| s.line + v.bar.map_or(0.0, |_| bar_height + bar_margin * 2.0))
            .sum::<f32>()
    };
    // 남는 너비는 카드마다 똑같이 나눠 넓히고, 남는 높이는 카드 안 위아래 여백으로 넣습니다.
    let widen = extra.0 / metrics.len().max(1) as f32;
    let card_height =
        metrics.iter().map(content_height).fold(0.0, f32::max) + inner * 2.0 + extra.1;
    let content_top = outer + inner + extra.1 / 2.0;

    let mut items = Vec::new();
    let mut x = outer;
    for (index, metric) in metrics.iter().enumerate() {
        if index > 0 {
            x += card_gap;
        }

        // 첫 줄에는 이름과 첫 번째 값이 함께 놓입니다.
        let label_width = (measure.width)(&metric.label);
        let content_width = metric
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let slot = slot_width(v, measure);
                if i == 0 {
                    label_width + s.gap + slot
                } else {
                    slot
                }
            })
            .fold(label_width, f32::max);
        let card_width = (content_width + inner * 2.0).max(min_width) + widen;

        items.push(Item::Panel {
            rect: Rect {
                x,
                y: outer,
                w: card_width,
                h: card_height,
            },
        });
        items.push(Item::Label {
            rect: Rect {
                x: x + inner,
                y: content_top,
                w: label_width,
                h: s.line,
            },
            text: metric.label.clone(),
        });

        let content_right = x + card_width - inner;
        let mut y = content_top;
        for value in &metric.values {
            let slot = slot_width(value, measure);
            items.push(value_item(
                value,
                Rect {
                    x: content_right - slot,
                    y,
                    w: slot,
                    h: s.line,
                },
            ));
            y += s.line;

            if let Some(fraction) = value.bar {
                items.push(Item::Bar {
                    rect: Rect {
                        x: x + inner,
                        y: y + bar_margin,
                        w: card_width - inner * 2.0,
                        h: bar_height,
                    },
                    fraction: fraction.clamp(0.0, 1.0),
                    level: value.level,
                });
                y += bar_height + bar_margin * 2.0;
            }
        }
        x += card_width;
    }

    Layout {
        width: x + outer,
        height: card_height + outer * 2.0,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 글자 하나를 폭 10, 줄 높이를 20으로 보는 측정기입니다.
    fn measure() -> Measure<'static> {
        Measure {
            line_height: 20.0,
            width: &|text| text.chars().count() as f32 * 10.0,
        }
    }

    fn value(text: &str, template: &'static str, bar: Option<f32>) -> Value {
        Value {
            text: text.into(),
            template,
            level: Level::Normal,
            bar,
        }
    }

    fn metrics(cpu_percent: &str) -> Vec<Metric> {
        vec![
            Metric {
                label: "CPU".into(),
                values: vec![
                    value(cpu_percent, "100%", Some(0.5)),
                    value("4.72GHz", "0.00GHz", None),
                ],
            },
            Metric {
                label: "RAM".into(),
                values: vec![value("79%", "100%", Some(0.79))],
            },
            Metric {
                label: "GPU".into(),
                values: vec![
                    value("12%", "100%", Some(0.12)),
                    value("3.1/8.0GB", "00.0/00.0GB", Some(0.39)),
                ],
            },
        ]
    }

    fn rect(item: &Item) -> Rect {
        match item {
            Item::Label { rect, .. }
            | Item::Value { rect, .. }
            | Item::Bar { rect, .. }
            | Item::Separator { rect }
            | Item::Panel { rect } => *rect,
        }
    }

    fn texts(layout: &Layout) -> Vec<(&str, Rect)> {
        layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Label { rect, text } | Item::Value { rect, text, .. } => {
                    Some((text.as_str(), *rect))
                }
                _ => None,
            })
            .collect()
    }

    fn count(layout: &Layout, predicate: fn(&Item) -> bool) -> usize {
        layout.items.iter().filter(|item| predicate(item)).count()
    }

    fn assert_inside(layout: &Layout) {
        for item in &layout.items {
            let r = rect(item);
            assert!(r.x >= 0.0 && r.y >= 0.0, "{item:?}");
            assert!(r.right() <= layout.width + 0.01, "{item:?}");
            assert!(r.bottom() <= layout.height + 0.01, "{item:?}");
        }
    }

    #[test]
    fn 가로형은_모든_글자를_한_줄에_왼쪽부터_순서대로_놓는다() {
        let layout = layout(Style::Horizontal, &metrics("23%"), &measure(), (0.0, 0.0));
        let texts = texts(&layout);

        let order: Vec<_> = texts.iter().map(|(text, _)| *text).collect();
        assert_eq!(
            order,
            [
                "CPU",
                "23%",
                "4.72GHz",
                "RAM",
                "79%",
                "GPU",
                "12%",
                "3.1/8.0GB"
            ]
        );
        assert!(
            texts
                .iter()
                .all(|(_, r)| r.y == texts[0].1.y && r.h == 20.0)
        );
        for pair in texts.windows(2) {
            assert!(pair[0].1.right() <= pair[1].1.x, "{pair:?}");
        }
        assert_inside(&layout);
    }

    #[test]
    fn 가로형은_항목_사이에만_구분선을_넣는다() {
        let layout = layout(Style::Horizontal, &metrics("23%"), &measure(), (0.0, 0.0));
        assert_eq!(count(&layout, |i| matches!(i, Item::Separator { .. })), 2);
        assert_eq!(count(&layout, |i| matches!(i, Item::Bar { .. })), 0);
        assert_eq!(count(&layout, |i| matches!(i, Item::Panel { .. })), 0);
    }

    #[test]
    fn 가로형_높이는_한_줄과_상하_여백이다() {
        let layout = layout(Style::Horizontal, &metrics("23%"), &measure(), (0.0, 0.0));
        assert_eq!(layout.height, 20.0 + 4.0 * 2.0);
    }

    #[test]
    fn 세로형은_항목을_한_줄에_하나씩_놓고_이름을_같은_위치에_맞춘다() {
        let layout = layout(Style::Vertical, &metrics("23%"), &measure(), (0.0, 0.0));
        let labels: Vec<Rect> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Label { rect, .. } => Some(*rect),
                _ => None,
            })
            .collect();

        assert_eq!(labels.len(), 3);
        assert!(labels.iter().all(|r| r.x == labels[0].x));
        assert_eq!(labels[1].y - labels[0].y, 20.0);
        assert_eq!(labels[2].y - labels[1].y, 20.0);
        assert_eq!(layout.height, 20.0 * 3.0 + 4.0 * 2.0);
        assert_inside(&layout);
    }

    #[test]
    fn 세로형에서_값은_같은_줄의_이름_오른쪽에_놓인다() {
        let layout = layout(Style::Vertical, &metrics("23%"), &measure(), (0.0, 0.0));
        let texts = texts(&layout);
        let find = |text: &str| texts.iter().find(|(t, _)| *t == text).unwrap().1;

        assert_eq!(find("79%").y, find("RAM").y);
        assert!(find("79%").x >= find("RAM").right());
        assert_eq!(find("3.1/8.0GB").y, find("GPU").y);
        assert!(find("3.1/8.0GB").x >= find("12%").right());
    }

    #[test]
    fn 카드형은_항목마다_같은_높이의_카드를_겹치지_않게_놓는다() {
        let layout = layout(Style::Card, &metrics("23%"), &measure(), (0.0, 0.0));
        let panels: Vec<Rect> = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Panel { rect } => Some(*rect),
                _ => None,
            })
            .collect();

        assert_eq!(panels.len(), 3);
        assert!(
            panels
                .iter()
                .all(|p| p.h == panels[0].h && p.y == panels[0].y)
        );
        for pair in panels.windows(2) {
            assert!(pair[0].right() < pair[1].x);
        }
        assert_inside(&layout);
    }

    #[test]
    fn 카드형은_막대가_있는_값마다_카드_안에_막대를_그린다() {
        let layout = layout(Style::Card, &metrics("23%"), &measure(), (0.0, 0.0));
        let mut panel = None;
        let mut bars = Vec::new();
        for item in &layout.items {
            match item {
                Item::Panel { rect } => panel = Some(*rect),
                Item::Bar { rect, fraction, .. } => {
                    let p = panel.unwrap();
                    assert!(rect.x >= p.x && rect.right() <= p.right());
                    assert!(rect.y >= p.y && rect.bottom() <= p.bottom());
                    bars.push(*fraction);
                }
                _ => {}
            }
        }
        // CPU 사용률, 메모리, GPU 사용률, 전용 GPU 메모리
        assert_eq!(bars, [0.5, 0.79, 0.12, 0.39]);
    }

    #[test]
    fn 막대_비율은_0에서_1_사이로_자른다() {
        let metrics = vec![Metric {
            label: "CPU".into(),
            values: vec![value("131%", "100%", Some(1.31))],
        }];
        let layout = layout(Style::Card, &metrics, &measure(), (0.0, 0.0));
        assert!(
            layout
                .items
                .iter()
                .any(|i| matches!(i, Item::Bar { fraction, .. } if *fraction == 1.0))
        );
    }

    #[test]
    fn 값의_자릿수가_바뀌어도_전체_크기가_바뀌지_않는다() {
        for style in [Style::Horizontal, Style::Vertical, Style::Card] {
            let short = layout(style, &metrics("9%"), &measure(), (0.0, 0.0));
            let long = layout(style, &metrics("100%"), &measure(), (0.0, 0.0));
            assert_eq!((short.width, short.height), (long.width, long.height));
        }
    }

    #[test]
    fn 값의_자리_폭은_예시_문자열_폭_이상이다() {
        let layout = layout(Style::Horizontal, &metrics("9%"), &measure(), (0.0, 0.0));
        let texts = texts(&layout);
        let (_, slot) = texts.iter().find(|(text, _)| *text == "9%").unwrap();
        assert_eq!(slot.w, 40.0);
    }

    #[test]
    fn 줄_높이를_두_배로_하면_전체_크기도_두_배가_된다() {
        let double = Measure {
            line_height: 40.0,
            width: &|text| text.chars().count() as f32 * 20.0,
        };
        for style in [Style::Horizontal, Style::Vertical, Style::Card] {
            let base = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            let scaled = layout(style, &metrics("23%"), &double, (0.0, 0.0));
            assert!((scaled.width - base.width * 2.0).abs() < 0.01);
            assert!((scaled.height - base.height * 2.0).abs() < 0.01);
        }
    }

    #[test]
    fn 손잡이_영역은_카드형에서는_마지막_카드이고_그_밖에는_창_전체다() {
        for style in [Style::Horizontal, Style::Vertical] {
            let layout = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            let frame = layout.frame();
            assert_eq!((frame.x, frame.y), (0.0, 0.0));
            assert_eq!((frame.w, frame.h), (layout.width, layout.height));
        }

        let layout = layout(Style::Card, &metrics("23%"), &measure(), (0.0, 0.0));
        let last_panel = layout
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Panel { rect } => Some(*rect),
                _ => None,
            })
            .next_back()
            .unwrap();
        assert_eq!(layout.frame(), last_panel);
        assert!(layout.frame().right() < layout.width);
    }

    fn rect_of(item: &Item) -> Rect {
        match item {
            Item::Label { rect, .. }
            | Item::Value { rect, .. }
            | Item::Bar { rect, .. }
            | Item::Separator { rect }
            | Item::Panel { rect } => *rect,
        }
    }

    const STYLES: [Style; 3] = [Style::Horizontal, Style::Vertical, Style::Card];

    #[test]
    fn 정한_크기가_내용보다_크면_그_크기에_맞추고_내용은_안에_놓는다() {
        for style in STYLES {
            let natural = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            let target = (natural.width + 137.0, natural.height + 53.0);
            let grown = layout(style, &metrics("23%"), &measure(), target);

            assert_eq!((grown.width, grown.height), target, "{style:?}");
            assert_eq!(grown.items.len(), natural.items.len());
            for item in &grown.items {
                let rect = rect_of(item);
                assert!(rect.x >= 0.0 && rect.y >= 0.0, "{style:?} {item:?}");
                assert!(rect.right() <= grown.width + 0.01, "{style:?} {item:?}");
                assert!(rect.bottom() <= grown.height + 0.01, "{style:?} {item:?}");
            }
        }
    }

    #[test]
    fn 정한_크기가_내용보다_작으면_내용_크기를_그대로_쓴다() {
        for style in STYLES {
            let natural = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            assert_eq!(
                layout(style, &metrics("23%"), &measure(), (1.0, 1.0)),
                natural
            );
        }
    }

    #[test]
    fn 한쪽_방향만_커도_그_방향만_늘린다() {
        for style in STYLES {
            let natural = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            let wide = layout(
                style,
                &metrics("23%"),
                &measure(),
                (natural.width + 80.0, 0.0),
            );
            assert!(
                (wide.width - natural.width - 80.0).abs() < 0.01,
                "{style:?}"
            );
            assert_eq!(wide.height, natural.height, "{style:?}");
        }
    }

    #[test]
    fn 여백을_늘려도_글자와_막대_높이는_바뀌지_않는다() {
        for style in STYLES {
            let natural = layout(style, &metrics("23%"), &measure(), (0.0, 0.0));
            let grown = layout(
                style,
                &metrics("23%"),
                &measure(),
                (natural.width + 200.0, natural.height + 100.0),
            );
            for (before, after) in natural.items.iter().zip(&grown.items) {
                if matches!(before, Item::Panel { .. }) {
                    continue;
                }
                assert_eq!(rect_of(before).h, rect_of(after).h, "{style:?}");
                if matches!(before, Item::Label { .. } | Item::Value { .. }) {
                    assert_eq!(rect_of(before).w, rect_of(after).w, "{style:?}");
                }
            }
        }
    }

    #[test]
    fn 카드형은_남는_너비를_카드마다_똑같이_나눈다() {
        let natural = layout(Style::Card, &metrics("23%"), &measure(), (0.0, 0.0));
        let grown = layout(
            Style::Card,
            &metrics("23%"),
            &measure(),
            (natural.width + 90.0, 0.0),
        );
        let panels = |layout: &Layout| -> Vec<f32> {
            layout
                .items
                .iter()
                .filter_map(|item| match item {
                    Item::Panel { rect } => Some(rect.w),
                    _ => None,
                })
                .collect()
        };
        let (before, after) = (panels(&natural), panels(&grown));
        let each = 90.0 / before.len() as f32;
        for (b, a) in before.iter().zip(&after) {
            assert!((a - b - each).abs() < 0.01);
        }
    }

    #[test]
    fn 항목이_없어도_크기는_0보다_크다() {
        for style in [Style::Horizontal, Style::Vertical, Style::Card] {
            let layout = layout(style, &[], &measure(), (0.0, 0.0));
            assert!(layout.width > 0.0 && layout.height > 0.0);
            assert!(layout.items.is_empty());
        }
    }
}
