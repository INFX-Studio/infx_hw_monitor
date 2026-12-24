// 프로그램 아이콘을 코드로 그립니다.
//
// 이 파일은 `build.rs`에서도 `include!`로 불러 exe 아이콘(.ico)을 만드는 데 쓰므로
// 표준 라이브러리만 사용합니다.

/// 색상(RGBA, 0.0~1.0)입니다.
type Color = [f32; 4];

const BACKGROUND: Color = [0.11, 0.12, 0.15, 1.0];
const BARS: [(f32, Color); 3] = [
    (0.34, [0.42, 0.74, 1.0, 1.0]),
    (0.58, [1.0, 0.82, 0.25, 1.0]),
    (0.46, [1.0, 0.36, 0.36, 1.0]),
];
const BADGE: Color = [0.30, 0.85, 0.45, 1.0];
const CLEAR: Color = [0.0; 4];

/// 아이콘 안의 한 점(0.0~1.0 좌표)의 색을 정합니다.
fn sample(u: f32, v: f32, badge: bool) -> Color {
    // 새 버전 표시: 오른쪽 위의 초록색 원
    if badge && (u - 0.76).hypot(v - 0.24) < 0.24 {
        return BADGE;
    }

    // 모서리가 둥근 사각형 배경
    const EDGE: f32 = 0.03;
    const RADIUS: f32 = 0.2;
    let inner = EDGE + RADIUS;
    let dx = (inner - u).max(u - (1.0 - inner)).max(0.0);
    let dy = (inner - v).max(v - (1.0 - inner)).max(0.0);
    if dx.hypot(dy) > RADIUS {
        return CLEAR;
    }

    // 높이가 다른 막대 세 개
    const BOTTOM: f32 = 0.8;
    for (index, (height, color)) in BARS.iter().enumerate() {
        let left = 0.2 + index as f32 * 0.22;
        if (left..left + 0.16).contains(&u) && (BOTTOM - height..BOTTOM).contains(&v) {
            return *color;
        }
    }
    BACKGROUND
}

/// `size`×`size` 크기의 아이콘을 RGBA 바이트(행 우선, 위에서 아래로)로 그립니다.
/// `badge`가 참이면 새 버전 표시를 붙입니다.
pub fn rgba(size: u32, badge: bool) -> Vec<u8> {
    // 가장자리를 부드럽게 하려고 픽셀마다 4×4 지점의 색을 평균합니다.
    const GRID: u32 = 4;
    let mut pixels = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let mut sum = [0.0f32; 4];
            for sy in 0..GRID {
                for sx in 0..GRID {
                    let u = (x as f32 + (sx as f32 + 0.5) / GRID as f32) / size as f32;
                    let v = (y as f32 + (sy as f32 + 0.5) / GRID as f32) / size as f32;
                    let [r, g, b, a] = sample(u, v, badge);
                    sum[0] += r * a;
                    sum[1] += g * a;
                    sum[2] += b * a;
                    sum[3] += a;
                }
            }
            let alpha = sum[3] / (GRID * GRID) as f32;
            for channel in &sum[..3] {
                let value = if sum[3] > 0.0 { channel / sum[3] } else { 0.0 };
                pixels.push((value * 255.0).round() as u8);
            }
            pixels.push((alpha * 255.0).round() as u8);
        }
    }
    pixels
}
