//! Draws the Travel Mode mark at any size: a battery that is also a suitcase.
//! Drawing it in code keeps it crisp at every display scale.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    Normal,
    Balanced,
    Endurance,
    Boost,
}

pub const ORANGE: [u8; 3] = [0xF9, 0x54, 0x11];
pub const DARK: [u8; 3] = [0x33, 0x33, 0x45];
pub const WHITE: [u8; 3] = [0xFF, 0xFF, 0xFF];

fn round_rect(x: f32, y: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let (qx, qy) = ((x - cx).abs() - hw + r, (y - cy).abs() - hh + r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Straight-alpha RGBA. `line` is the outline colour for the taskbar theme.
pub fn render(size: u32, mark: Mark, line: [u8; 3]) -> Vec<u8> {
    let n = size as f32;
    // Shapes live on a 24-unit grid; strokes never fall below 1.4 pixels.
    let u = 24.0 / n;
    let half = (0.8f32).max(0.7 * u);
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for py in 0..size {
        for px in 0..size {
            let (x, y) = ((px as f32 + 0.5) * u, (py as f32 + 0.5) * u);
            let cover = |d: f32| (0.5 - d / u).clamp(0.0, 1.0);
            let body = round_rect(x, y, 12.0, 14.0, 9.6, 7.6, 2.6);
            let mut outline = cover(body.abs() - half);
            let handle = round_rect(x, y, 12.0, 6.4, 4.0, 3.6, 1.8);
            if y < 6.8 {
                outline = outline.max(cover(handle.abs() - half));
            }
            let inner = |x0: f32, x1: f32| round_rect(x, y, (x0 + x1) / 2.0, 14.0, (x1 - x0) / 2.0, 4.5, 0.9);
            let fill = match mark {
                Mark::Normal => 0.0,
                Mark::Balanced => cover(inner(5.6, 12.0)),
                Mark::Endurance => cover(inner(5.6, 18.4)),
                Mark::Boost => cover(bolt(x, y)),
            };
            let a = outline.max(fill);
            let c = if fill >= outline { ORANGE } else { line };
            out.extend_from_slice(&[c[0], c[1], c[2], (a * 255.0).round() as u8]);
        }
    }
    out
}

fn bolt(x: f32, y: f32) -> f32 {
    const P: [(f32, f32); 6] = [(13.6, 8.4), (8.2, 14.8), (11.6, 14.8), (10.4, 19.6), (15.8, 13.2), (12.4, 13.2)];
    let (mut d, mut inside) = (f32::MAX, false);
    for i in 0..6 {
        let (a, b) = (P[i], P[(i + 1) % 6]);
        let (ex, ey, wx, wy) = (b.0 - a.0, b.1 - a.1, x - a.0, y - a.1);
        let t = ((wx * ex + wy * ey) / (ex * ex + ey * ey)).clamp(0.0, 1.0);
        d = d.min((wx - ex * t).hypot(wy - ey * t));
        if (a.1 > y) != (b.1 > y) && x < ex * (y - a.1) / ey + a.0 {
            inside = !inside;
        }
    }
    if inside { -d } else { d }
}
