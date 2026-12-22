//! Squarified treemap (Bruls, Huizing, van Wijk): areas in proportion, tiles as square as they get.

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn inset(self, by: f32) -> Rect {
        Rect {
            x: self.x + by,
            y: self.y + by,
            w: (self.w - 2.0 * by).max(0.0),
            h: (self.h - 2.0 * by).max(0.0),
        }
    }
}

/// One rect per weight, in the same order. Weights must be sorted, biggest first.
pub fn squarify(weights: &[f64], into: Rect) -> Vec<Rect> {
    let mut out = Vec::with_capacity(weights.len());
    let total: f64 = weights.iter().sum();
    if total <= 0.0 || into.w <= 0.0 || into.h <= 0.0 {
        return vec![
            Rect {
                w: 0.0,
                h: 0.0,
                ..into
            };
            weights.len()
        ];
    }
    let scale = f64::from(into.w) * f64::from(into.h) / total;
    let mut left = into;
    let mut rest = weights;
    while !rest.is_empty() {
        let side = f64::from(left.w.min(left.h)).max(1e-6);
        // Grow the strip while its worst tile gets squarer.
        let mut n = 1;
        let mut sum = rest[0] * scale;
        let mut worst = ratio(rest[0] * scale, sum, side);
        while n < rest.len() {
            let next = sum + rest[n] * scale;
            let r = ratio(rest[0] * scale, next, side).max(ratio(rest[n] * scale, next, side));
            if r > worst {
                break;
            }
            (worst, sum, n) = (r, next, n + 1);
        }
        let thick = if n == rest.len() {
            left.w.max(left.h) // the last strip takes what's left, without rounding gaps
        } else {
            (sum / side) as f32
        };
        let upright = left.w >= left.h;
        let mut at = 0.0f32;
        for w in &rest[..n] {
            let len = if sum > 0.0 {
                (w * scale / sum * side) as f32
            } else {
                0.0
            };
            out.push(if upright {
                Rect {
                    x: left.x,
                    y: left.y + at,
                    w: thick,
                    h: len,
                }
            } else {
                Rect {
                    x: left.x + at,
                    y: left.y,
                    w: len,
                    h: thick,
                }
            });
            at += len;
        }
        if upright {
            left.x += thick;
            left.w = (left.w - thick).max(0.0);
        } else {
            left.y += thick;
            left.h = (left.h - thick).max(0.0);
        }
        rest = &rest[n..];
    }
    out
}

/// How far from square a tile of `area` is in a strip of `sum` along `side`.
fn ratio(area: f64, sum: f64, side: f64) -> f64 {
    let thick = sum / side;
    let len = area / thick.max(1e-9);
    (thick / len.max(1e-9)).max(len / thick.max(1e-9))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOX: Rect = Rect {
        x: 10.0,
        y: 20.0,
        w: 600.0,
        h: 400.0,
    };

    #[test]
    fn areas_are_in_proportion_and_fill_the_box() {
        let w = [6.0, 6.0, 4.0, 3.0, 2.0, 2.0, 1.0];
        let r = squarify(&w, BOX);
        let total: f64 = w.iter().sum();
        for (w, r) in w.iter().zip(&r) {
            let want = w / total * 240_000.0;
            assert!((f64::from(r.w * r.h) - want).abs() < want * 0.01, "{r:?}");
            assert!(
                r.x >= 9.9 && r.y >= 19.9 && r.x + r.w <= 610.1 && r.y + r.h <= 420.1,
                "{r:?}"
            );
        }
    }

    #[test]
    fn tiles_never_overlap() {
        let w: Vec<f64> = (1..60).rev().map(|n| f64::from(n * n)).collect();
        let r = squarify(&w, BOX);
        for (i, a) in r.iter().enumerate() {
            for b in &r[i + 1..] {
                let x = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
                let y = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y);
                assert!(x < 0.05 || y < 0.05, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn nothing_and_no_room_are_fine() {
        assert!(squarify(&[], BOX).is_empty());
        assert_eq!(squarify(&[1.0, 1.0], Rect::default()).len(), 2);
        assert_eq!(squarify(&[0.0], BOX).len(), 1);
    }
}
