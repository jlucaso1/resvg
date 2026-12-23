// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

/// Affine transform in f64, derived from the usvg transform type.
///
/// `x' = a*x + c*y + e`, `y' = b*x + d*y + f`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub e: f64,
    pub f: f64,
}

impl Affine {
    pub const IDENTITY: Self = Self {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        e: 0.0,
        f: 0.0,
    };

    pub fn from_transform(ts: tiny_skia::Transform) -> Self {
        Self {
            a: f64::from(ts.sx),
            b: f64::from(ts.ky),
            c: f64::from(ts.kx),
            d: f64::from(ts.sy),
            e: f64::from(ts.tx),
            f: f64::from(ts.ty),
        }
    }

    pub fn apply(self, x: f64, y: f64) -> (f64, f64) {
        (
            self.a * x + self.c * y + self.e,
            self.b * x + self.d * y + self.f,
        )
    }

    /// `self * other`, meaning `other` applies first.
    pub fn concat(self, other: Self) -> Self {
        Self {
            a: self.a * other.a + self.c * other.b,
            b: self.b * other.a + self.d * other.b,
            c: self.a * other.c + self.c * other.d,
            d: self.b * other.c + self.d * other.d,
            e: self.a * other.e + self.c * other.f + self.e,
            f: self.b * other.e + self.d * other.f + self.f,
        }
    }

    pub fn inverse(self) -> Option<Self> {
        let det = self.a * self.d - self.b * self.c;
        if det == 0.0 || !det.is_finite() {
            return None;
        }
        let inv = Self {
            a: self.d / det,
            b: -self.b / det,
            c: -self.c / det,
            d: self.a / det,
            e: 0.0,
            f: 0.0,
        };
        let (e, f) = inv.apply(-self.e, -self.f);
        Some(Self { e, f, ..inv })
    }

    /// Largest singular value of the linear part. Used to turn a
    /// device-space tolerance into a user-space tolerance.
    pub fn max_scale(self) -> f64 {
        let a = self.a;
        let b = self.b;
        let c = self.c;
        let d = self.d;
        // Singular values of a 2x2 matrix from the eigenvalues of M^T M.
        let m00 = a * a + b * b;
        let m01 = a * c + b * d;
        let m11 = c * c + d * d;
        let trace = m00 + m11;
        let det = m00 * m11 - m01 * m01;
        let disc = ((trace / 2.0) * (trace / 2.0) - det).max(0.0).sqrt();
        (trace / 2.0 + disc).max(0.0).sqrt()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_roundtrip() {
        let ts = Affine {
            a: 2.0,
            b: 0.5,
            c: -0.25,
            d: 3.0,
            e: 10.0,
            f: -4.0,
        };
        let inv = ts.inverse().unwrap();
        let p = ts.apply(3.0, 7.0);
        let q = inv.apply(p.0, p.1);
        assert!((q.0 - 3.0).abs() < 1e-9 && (q.1 - 7.0).abs() < 1e-9);
        let id = ts.concat(inv);
        assert!((id.a - 1.0).abs() < 1e-9 && (id.d - 1.0).abs() < 1e-9);
        assert!(id.e.abs() < 1e-9 && id.f.abs() < 1e-9);
    }

    #[test]
    fn matches_transform_fields() {
        let ts = tiny_skia::Transform::from_row(2.0, 0.5, -1.0, 3.0, 10.0, 20.0);
        let aff = Affine::from_transform(ts);
        let mut p = tiny_skia::Point::from_xy(4.0, 5.0);
        ts.map_point(&mut p);
        let q = aff.apply(4.0, 5.0);
        assert!((q.0 - f64::from(p.x)).abs() < 1e-9);
        assert!((q.1 - f64::from(p.y)).abs() < 1e-9);
    }
}
