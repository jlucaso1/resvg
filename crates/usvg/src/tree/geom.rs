// Copyright 2018 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Fork-owned geometry types used by the usvg tree.

pub mod path;

use strict_num::ApproxEqUlps;
use svgtypes::{Align, AspectRatio};

/// Approximate zero equality comparisons.
pub trait ApproxZeroUlps: ApproxEqUlps {
    /// Checks if the number is approximately zero.
    fn approx_zero_ulps(&self, ulps: <Self::Flt as strict_num::Ulps>::U) -> bool;
}

impl ApproxZeroUlps for f32 {
    fn approx_zero_ulps(&self, ulps: i32) -> bool {
        self.approx_eq_ulps(&0.0, ulps)
    }
}

impl ApproxZeroUlps for f64 {
    fn approx_zero_ulps(&self, ulps: i64) -> bool {
        self.approx_eq_ulps(&0.0, ulps)
    }
}

/// Checks that the current number is > 0.
pub(crate) trait IsValidLength {
    /// Checks that the current number is > 0.
    fn is_valid_length(&self) -> bool;
}

impl IsValidLength for f32 {
    #[inline]
    fn is_valid_length(&self) -> bool {
        *self > 0.0 && self.is_finite()
    }
}

impl IsValidLength for f64 {
    #[inline]
    fn is_valid_length(&self) -> bool {
        *self > 0.0 && self.is_finite()
    }
}

/// View box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ViewBox {
    /// Value of the `viewBox` attribute.
    pub rect: NonZeroRect,

    /// Value of the `preserveAspectRatio` attribute.
    pub aspect: AspectRatio,
}

impl ViewBox {
    /// Converts `viewBox` into `Transform`.
    pub fn to_transform(&self, img_size: Size) -> Transform {
        let vr = self.rect;

        let sx = img_size.width() / vr.width();
        let sy = img_size.height() / vr.height();

        let (sx, sy) = if self.aspect.align == Align::None {
            (sx, sy)
        } else {
            let s = if self.aspect.slice {
                if sx < sy { sy } else { sx }
            } else {
                if sx > sy { sy } else { sx }
            };

            (s, s)
        };

        let x = -vr.x() * sx;
        let y = -vr.y() * sy;
        let w = img_size.width() - vr.width() * sx;
        let h = img_size.height() - vr.height() * sy;

        let (tx, ty) = aligned_pos(self.aspect.align, x, y, w, h);
        Transform::from_row(sx, 0.0, 0.0, sy, tx, ty)
    }
}

/// A bounding box calculator.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BBox {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl From<Rect> for BBox {
    fn from(r: Rect) -> Self {
        Self {
            left: r.left(),
            top: r.top(),
            right: r.right(),
            bottom: r.bottom(),
        }
    }
}

impl From<NonZeroRect> for BBox {
    fn from(r: NonZeroRect) -> Self {
        Self {
            left: r.left(),
            top: r.top(),
            right: r.right(),
            bottom: r.bottom(),
        }
    }
}

impl Default for BBox {
    fn default() -> Self {
        Self {
            left: f32::MAX,
            top: f32::MAX,
            right: f32::MIN,
            bottom: f32::MIN,
        }
    }
}

impl BBox {
    /// Checks if the bounding box is default, i.e. invalid.
    pub fn is_default(&self) -> bool {
        self.left == f32::MAX
            && self.top == f32::MAX
            && self.right == f32::MIN
            && self.bottom == f32::MIN
    }

    /// Expand the bounding box to the specified bounds.
    #[must_use]
    pub fn expand(&self, r: impl Into<Self>) -> Self {
        self.expand_impl(r.into())
    }

    fn expand_impl(&self, r: Self) -> Self {
        Self {
            left: self.left.min(r.left),
            top: self.top.min(r.top),
            right: self.right.max(r.right),
            bottom: self.bottom.max(r.bottom),
        }
    }

    /// Converts a bounding box into [`Rect`].
    pub fn to_rect(&self) -> Option<Rect> {
        if !self.is_default() {
            Rect::from_ltrb(self.left, self.top, self.right, self.bottom)
        } else {
            None
        }
    }

    /// Converts a bounding box into [`NonZeroRect`].
    pub fn to_non_zero_rect(&self) -> Option<NonZeroRect> {
        if !self.is_default() {
            NonZeroRect::from_ltrb(self.left, self.top, self.right, self.bottom)
        } else {
            None
        }
    }
}

/// Returns object aligned position.
pub(crate) fn aligned_pos(align: Align, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
    match align {
        Align::None => (x, y),
        Align::XMinYMin => (x, y),
        Align::XMidYMin => (x + w / 2.0, y),
        Align::XMidYMid => (x + w / 2.0, y + h / 2.0),
        Align::XMaxYMin => (x + w, y),
        Align::XMinYMid => (x, y + h / 2.0),
        Align::XMaxYMid => (x + w, y + h / 2.0),
        Align::XMinYMax => (x, y + h),
        Align::XMidYMax => (x + w / 2.0, y + h),
        Align::XMaxYMax => (x + w, y + h),
    }
}

/// A 2D point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// X coordinate.
    pub x: f32,
    /// Y coordinate.
    pub y: f32,
}

impl Point {
    /// Creates a point.
    pub fn from_xy(x: f32, y: f32) -> Self {
        Point { x, y }
    }

    /// Creates a point at 0, 0.
    pub fn zero() -> Self {
        Point { x: 0.0, y: 0.0 }
    }
}

impl From<(f32, f32)> for Point {
    fn from(v: (f32, f32)) -> Self {
        Point { x: v.0, y: v.1 }
    }
}

fn checked_finite_sub(a: f32, b: f32) -> Option<f32> {
    let n = f64::from(a) - f64::from(b);
    if n > f64::from(f32::MIN) && n < f64::from(f32::MAX) {
        Some(n as f32)
    } else {
        None
    }
}

fn saturate_to_i32(v: f32) -> i32 {
    if v.is_nan() {
        0
    } else if v <= i32::MIN as f32 {
        i32::MIN
    } else if v >= i32::MAX as f32 {
        i32::MAX
    } else {
        v as i32
    }
}

/// A size with positive width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    width: f32,
    height: f32,
}

impl Size {
    /// Creates a new `Size`. Returns `None` when a dimension is not positive and finite.
    pub fn from_wh(width: f32, height: f32) -> Option<Self> {
        if width > 0.0 && width.is_finite() && height > 0.0 && height.is_finite() {
            Some(Size { width, height })
        } else {
            None
        }
    }

    /// Returns the width.
    pub fn width(&self) -> f32 {
        self.width
    }

    /// Returns the height.
    pub fn height(&self) -> f32 {
        self.height
    }

    /// Scales the size to fit into `to` keeping the aspect ratio.
    pub fn scale_to(&self, to: Self) -> Self {
        scale_size_f32(*self, to, false)
    }

    /// Expands the size to cover `to` keeping the aspect ratio.
    pub fn expand_to(&self, to: Self) -> Self {
        scale_size_f32(*self, to, true)
    }

    /// Scales by the given factor.
    pub fn scale_by(&self, factor: f32) -> Option<Self> {
        Self::from_wh(self.width * factor, self.height * factor)
    }

    /// Scales to the given width keeping the aspect ratio.
    pub fn scale_to_width(&self, new_width: f32) -> Option<Self> {
        let new_height = new_width * self.height / self.width;
        Self::from_wh(new_width, new_height)
    }

    /// Scales to the given height keeping the aspect ratio.
    pub fn scale_to_height(&self, new_height: f32) -> Option<Self> {
        let new_width = new_height * self.width / self.height;
        Self::from_wh(new_width, new_height)
    }

    /// Converts into an integer size, rounding each dimension.
    pub fn to_int_size(&self) -> IntSize {
        IntSize::from_wh(
            (self.width.round() as u32).max(1),
            (self.height.round() as u32).max(1),
        )
        .unwrap()
    }

    /// Converts into a rectangle.
    pub fn to_rect(&self, x: f32, y: f32) -> Option<Rect> {
        Rect::from_xywh(x, y, self.width, self.height)
    }

    /// Converts into a non-zero rectangle. Returns `None` if empty.
    pub fn to_non_zero_rect(&self, x: f32, y: f32) -> NonZeroRect {
        NonZeroRect::from_xywh(x, y, self.width, self.height).unwrap()
    }
}

fn scale_size_f32(s1: Size, s2: Size, expand: bool) -> Size {
    let rw = s2.height * s1.width / s1.height;
    let with_h = if expand {
        rw <= s2.width
    } else {
        rw >= s2.width
    };
    if !with_h {
        Size::from_wh(rw, s2.height).unwrap()
    } else {
        let h = s2.width * s1.height / s1.width;
        Size::from_wh(s2.width, h).unwrap()
    }
}

/// An integer size with positive width and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntSize {
    width: u32,
    height: u32,
}

impl IntSize {
    /// Creates a new `IntSize`. Returns `None` when a dimension is zero.
    pub fn from_wh(width: u32, height: u32) -> Option<Self> {
        if width > 0 && height > 0 {
            Some(IntSize { width, height })
        } else {
            None
        }
    }

    /// Returns the width.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the height.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns width and height.
    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Scales by the given factor.
    pub fn scale_by(&self, factor: f32) -> Option<Self> {
        Self::from_wh(
            (self.width as f32 * factor).round() as u32,
            (self.height as f32 * factor).round() as u32,
        )
    }

    /// Scales to fit the target size keeping the aspect ratio.
    pub fn scale_to(&self, to: Self) -> Self {
        scale_int_size(*self, to, false)
    }

    /// Scales to the given width keeping the aspect ratio.
    pub fn scale_to_width(&self, new_width: u32) -> Option<Self> {
        let new_height = (new_width as f32 * self.height as f32 / self.width as f32).ceil();
        Self::from_wh(new_width, new_height as u32)
    }

    /// Scales to the given height keeping the aspect ratio.
    pub fn scale_to_height(&self, new_height: u32) -> Option<Self> {
        let new_width = (new_height as f32 * self.width as f32 / self.height as f32).ceil();
        Self::from_wh(new_width as u32, new_height)
    }

    /// Converts into a floating point size.
    pub fn to_size(&self) -> Size {
        Size::from_wh(self.width as f32, self.height as f32).unwrap()
    }

    /// Converts into an integer rectangle.
    pub fn to_int_rect(&self, x: i32, y: i32) -> IntRect {
        IntRect::from_xywh(x, y, self.width, self.height).unwrap()
    }
}

fn scale_int_size(s1: IntSize, s2: IntSize, expand: bool) -> IntSize {
    let rw = (s2.height as f32 * s1.width as f32 / s1.height as f32).ceil() as u32;
    let with_h = if expand {
        rw <= s2.width
    } else {
        rw >= s2.width
    };

    if !with_h {
        IntSize::from_wh(rw, s2.height).unwrap()
    } else {
        let h = (s2.width as f32 * s1.height as f32 / s1.width as f32).ceil() as u32;
        IntSize::from_wh(s2.width, h).unwrap()
    }
}

/// An axis-aligned rectangle. Zero width or height is allowed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl Rect {
    /// Creates a rectangle from edge coordinates. Returns `None` if invalid.
    pub fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Option<Self> {
        if left.is_finite()
            && top.is_finite()
            && right.is_finite()
            && bottom.is_finite()
            && left <= right
            && top <= bottom
        {
            checked_finite_sub(right, left)?;
            checked_finite_sub(bottom, top)?;
            Some(Rect {
                left,
                top,
                right,
                bottom,
            })
        } else {
            None
        }
    }

    /// Creates a rectangle from position and size. Returns `None` if invalid.
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Option<Self> {
        Rect::from_ltrb(x, y, w + x, h + y)
    }

    /// Creates a rectangle covering all points. Returns `None` for an empty slice or non-finite points.
    pub fn from_points(points: &[Point]) -> Option<Self> {
        if points.is_empty() {
            return None;
        }
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;
        for p in points {
            if !p.x.is_finite() || !p.y.is_finite() {
                return None;
            }
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
        Rect::from_ltrb(min_x, min_y, max_x, max_y)
    }

    /// Returns the left edge.
    pub fn left(&self) -> f32 {
        self.left
    }

    /// Returns the top edge.
    pub fn top(&self) -> f32 {
        self.top
    }

    /// Returns the right edge.
    pub fn right(&self) -> f32 {
        self.right
    }

    /// Returns the bottom edge.
    pub fn bottom(&self) -> f32 {
        self.bottom
    }

    /// Returns the x position.
    pub fn x(&self) -> f32 {
        self.left
    }

    /// Returns the y position.
    pub fn y(&self) -> f32 {
        self.top
    }

    /// Returns the width.
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    /// Returns the height.
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Checks that the size is empty.
    pub fn is_empty(&self) -> bool {
        self.left == self.right || self.top == self.bottom
    }

    /// Converts into an integer rectangle by rounding.
    pub fn round(&self) -> Option<IntRect> {
        let left = saturate_to_i32(self.left.round());
        let top = saturate_to_i32(self.top.round());
        let right = saturate_to_i32(self.right.round());
        let bottom = saturate_to_i32(self.bottom.round());
        IntRect::from_xywh(
            left,
            top,
            (right.saturating_sub(left)).max(1) as u32,
            (bottom.saturating_sub(top)).max(1) as u32,
        )
    }

    /// Converts into an integer rectangle rounding outwards.
    pub fn round_out(&self) -> Option<IntRect> {
        let left = saturate_to_i32(self.left.floor());
        let top = saturate_to_i32(self.top.floor());
        let right = saturate_to_i32(self.right.ceil());
        let bottom = saturate_to_i32(self.bottom.ceil());
        IntRect::from_xywh(
            left,
            top,
            (right.saturating_sub(left)).max(1) as u32,
            (bottom.saturating_sub(top)).max(1) as u32,
        )
    }

    /// Returns the intersection. Returns `None` if there is no overlap.
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let left = self.x().max(other.x());
        let top = self.y().max(other.y());
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Rect::from_ltrb(left, top, right, bottom)
    }

    /// Returns the union of both rectangles.
    pub fn join(&self, other: &Self) -> Option<Self> {
        if other.is_empty() {
            return Some(*self);
        }
        if self.is_empty() {
            return Some(*other);
        }

        let left = self.x().min(other.x());
        let top = self.y().min(other.y());
        let right = self.right().max(other.right());
        let bottom = self.bottom().max(other.bottom());
        Rect::from_ltrb(left, top, right, bottom)
    }

    /// Returns the rectangle inset by the given offsets.
    pub fn inset(&self, dx: f32, dy: f32) -> Option<Self> {
        Rect::from_ltrb(
            self.left + dx,
            self.top + dy,
            self.right - dx,
            self.bottom - dy,
        )
    }

    /// Returns the rectangle outset by the given offsets.
    pub fn outset(&self, dx: f32, dy: f32) -> Option<Self> {
        self.inset(-dx, -dy)
    }

    /// Transforms the value. Returns `None` if the result is invalid.
    pub fn transform(&self, ts: Transform) -> Option<Self> {
        if ts.is_identity() {
            Some(*self)
        } else if ts.has_skew() {
            let lt = Point::from_xy(self.left(), self.top());
            let rt = Point::from_xy(self.right(), self.top());
            let lb = Point::from_xy(self.left(), self.bottom());
            let rb = Point::from_xy(self.right(), self.bottom());
            let mut pts = [lt, rt, lb, rb];
            ts.map_points(&mut pts);
            Self::from_points(&pts)
        } else {
            let lt = Point::from_xy(self.left(), self.top());
            let rb = Point::from_xy(self.right(), self.bottom());
            let mut pts = [lt, rb];
            ts.map_points(&mut pts);
            Self::from_points(&pts)
        }
    }

    /// Applies a bounding box transform.
    pub fn bbox_transform(&self, bbox: NonZeroRect) -> Self {
        let x = self.x() * bbox.width() + bbox.x();
        let y = self.y() * bbox.height() + bbox.y();
        let w = self.width() * bbox.width();
        let h = self.height() * bbox.height();
        Self::from_xywh(x, y, w, h).unwrap()
    }

    /// Converts into a non-zero rectangle. Returns `None` if empty.
    pub fn to_non_zero_rect(&self) -> Option<NonZeroRect> {
        NonZeroRect::from_xywh(self.x(), self.y(), self.width(), self.height())
    }
}

/// An axis-aligned rectangle with positive width and height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NonZeroRect {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl NonZeroRect {
    /// Creates a rectangle from edge coordinates. Returns `None` if invalid.
    pub fn from_ltrb(left: f32, top: f32, right: f32, bottom: f32) -> Option<Self> {
        if left.is_finite()
            && top.is_finite()
            && right.is_finite()
            && bottom.is_finite()
            && left < right
            && top < bottom
        {
            checked_finite_sub(right, left)?;
            checked_finite_sub(bottom, top)?;
            Some(NonZeroRect {
                left,
                top,
                right,
                bottom,
            })
        } else {
            None
        }
    }

    /// Creates a rectangle from position and size. Returns `None` if invalid.
    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Option<Self> {
        Self::from_ltrb(x, y, w + x, h + y)
    }

    /// Returns the left edge.
    pub fn left(&self) -> f32 {
        self.left
    }

    /// Returns the top edge.
    pub fn top(&self) -> f32 {
        self.top
    }

    /// Returns the right edge.
    pub fn right(&self) -> f32 {
        self.right
    }

    /// Returns the bottom edge.
    pub fn bottom(&self) -> f32 {
        self.bottom
    }

    /// Returns the x position.
    pub fn x(&self) -> f32 {
        self.left
    }

    /// Returns the y position.
    pub fn y(&self) -> f32 {
        self.top
    }

    /// Returns the width.
    pub fn width(&self) -> f32 {
        self.right - self.left
    }

    /// Returns the height.
    pub fn height(&self) -> f32 {
        self.bottom - self.top
    }

    /// Returns the size.
    pub fn size(&self) -> Size {
        Size::from_wh(self.width(), self.height()).unwrap()
    }

    /// Returns the value translated to the given position.
    pub fn translate_to(&self, x: f32, y: f32) -> Option<Self> {
        Self::from_xywh(x, y, self.width(), self.height())
    }

    /// Transforms the value. Returns `None` if the result is invalid.
    pub fn transform(&self, ts: Transform) -> Option<Self> {
        if ts.is_identity() {
            Some(*self)
        } else {
            self.to_rect().transform(ts)?.to_non_zero_rect()
        }
    }

    /// Applies a bounding box transform.
    pub fn bbox_transform(&self, bbox: NonZeroRect) -> Self {
        let x = self.x() * bbox.width() + bbox.x();
        let y = self.y() * bbox.height() + bbox.y();
        let w = self.width() * bbox.width();
        let h = self.height() * bbox.height();
        Self::from_xywh(x, y, w, h).unwrap()
    }

    /// Converts into a rectangle.
    pub fn to_rect(&self) -> Rect {
        Rect::from_xywh(self.x(), self.y(), self.width(), self.height()).unwrap()
    }

    /// Converts into an integer rectangle.
    pub fn to_int_rect(&self) -> IntRect {
        IntRect::from_xywh(
            saturate_to_i32(self.x().floor()),
            saturate_to_i32(self.y().floor()),
            (self.width().ceil() as u32).max(1),
            (self.height().ceil() as u32).max(1),
        )
        .unwrap()
    }
}

/// An axis-aligned integer rectangle with positive width and height.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct IntRect {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl IntRect {
    /// Creates a rectangle from position and size. Returns `None` if invalid.
    pub fn from_xywh(x: i32, y: i32, width: u32, height: u32) -> Option<Self> {
        if width == 0 || height == 0 {
            return None;
        }
        let w = i32::try_from(width).ok()?;
        let h = i32::try_from(height).ok()?;
        x.checked_add(w)?;
        y.checked_add(h)?;
        Some(IntRect {
            x,
            y,
            width,
            height,
        })
    }

    /// Creates a rectangle from edge coordinates. Returns `None` if invalid.
    pub fn from_ltrb(left: i32, top: i32, right: i32, bottom: i32) -> Option<Self> {
        let width = u32::try_from(right.checked_sub(left)?).ok()?;
        let height = u32::try_from(bottom.checked_sub(top)?).ok()?;
        IntRect::from_xywh(left, top, width, height)
    }

    /// Returns the x position.
    pub fn x(&self) -> i32 {
        self.x
    }

    /// Returns the y position.
    pub fn y(&self) -> i32 {
        self.y
    }

    /// Returns the width.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Returns the height.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Returns the left edge.
    pub fn left(&self) -> i32 {
        self.x
    }

    /// Returns the top edge.
    pub fn top(&self) -> i32 {
        self.y
    }

    /// Returns the right edge.
    pub fn right(&self) -> i32 {
        self.x + self.width as i32
    }

    /// Returns the bottom edge.
    pub fn bottom(&self) -> i32 {
        self.y + self.height as i32
    }

    /// Returns the size.
    pub fn size(&self) -> IntSize {
        IntSize::from_wh(self.width, self.height).unwrap()
    }

    /// Checks that the rectangle fully contains the other rectangle.
    pub fn contains(&self, other: &Self) -> bool {
        self.x <= other.x
            && self.y <= other.y
            && self.right() >= other.right()
            && self.bottom() >= other.bottom()
    }

    /// Returns the intersection. Returns `None` if there is no overlap.
    pub fn intersect(&self, other: &Self) -> Option<Self> {
        let left = self.x.max(other.x);
        let top = self.y.max(other.y);
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());

        let w = u32::try_from(right.checked_sub(left)?).ok()?;
        let h = u32::try_from(bottom.checked_sub(top)?).ok()?;
        IntRect::from_xywh(left, top, w, h)
    }

    /// Returns the rectangle inset by the given offsets.
    pub fn inset(&self, dx: i32, dy: i32) -> Option<Self> {
        IntRect::from_ltrb(
            self.left().checked_add(dx)?,
            self.top().checked_add(dy)?,
            self.right().checked_sub(dx)?,
            self.bottom().checked_sub(dy)?,
        )
    }

    /// Returns the rectangle outset by the given offsets.
    pub fn make_outset(&self, dx: i32, dy: i32) -> Option<Self> {
        IntRect::from_ltrb(
            self.left().saturating_sub(dx),
            self.top().saturating_sub(dy),
            self.right().saturating_add(dx),
            self.bottom().saturating_add(dy),
        )
    }

    /// Returns the value translated by the given offsets.
    pub fn translate(&self, tx: i32, ty: i32) -> Option<Self> {
        IntRect::from_xywh(
            self.x.checked_add(tx)?,
            self.y.checked_add(ty)?,
            self.width,
            self.height,
        )
    }

    /// Returns the value translated to the given position.
    pub fn translate_to(&self, x: i32, y: i32) -> Option<Self> {
        IntRect::from_xywh(x, y, self.width, self.height)
    }

    /// Converts into a rectangle.
    pub fn to_rect(&self) -> Rect {
        Rect::from_ltrb(
            self.x as f32,
            self.y as f32,
            self.x as f32 + self.width as f32,
            self.y as f32 + self.height as f32,
        )
        .unwrap()
    }
}

/// A 2D affine transform.
///
/// `x' = sx * x + kx * y + tx`, `y' = ky * x + sy * y + ty`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Transform {
    /// Scale x.
    pub sx: f32,
    /// Skew y.
    pub ky: f32,
    /// Skew x.
    pub kx: f32,
    /// Scale y.
    pub sy: f32,
    /// Translate x.
    pub tx: f32,
    /// Translate y.
    pub ty: f32,
}

impl Default for Transform {
    fn default() -> Self {
        Transform {
            sx: 1.0,
            ky: 0.0,
            kx: 0.0,
            sy: 1.0,
            tx: 0.0,
            ty: 0.0,
        }
    }
}

impl Transform {
    /// Returns the identity transform.
    pub fn identity() -> Self {
        Transform::default()
    }

    /// Creates a transform from its six components.
    pub fn from_row(sx: f32, ky: f32, kx: f32, sy: f32, tx: f32, ty: f32) -> Self {
        Transform {
            sx,
            ky,
            kx,
            sy,
            tx,
            ty,
        }
    }

    /// Creates a translating transform.
    pub fn from_translate(tx: f32, ty: f32) -> Self {
        Transform::from_row(1.0, 0.0, 0.0, 1.0, tx, ty)
    }

    /// Creates a scaling transform.
    pub fn from_scale(sx: f32, sy: f32) -> Self {
        Transform::from_row(sx, 0.0, 0.0, sy, 0.0, 0.0)
    }

    /// Creates a skewing transform.
    pub fn from_skew(kx: f32, ky: f32) -> Self {
        Transform::from_row(1.0, ky, kx, 1.0, 0.0, 0.0)
    }

    /// Creates a rotating transform. The angle is in degrees.
    pub fn from_rotate(angle: f32) -> Self {
        let v = angle.to_radians();
        let a = v.cos();
        let b = v.sin();
        Transform::from_row(a, b, -b, a, 0.0, 0.0)
    }

    /// Creates a rotating transform around a point. The angle is in degrees.
    pub fn from_rotate_at(angle: f32, tx: f32, ty: f32) -> Self {
        Transform::default()
            .pre_translate(tx, ty)
            .pre_concat(Transform::from_rotate(angle))
            .pre_translate(-tx, -ty)
    }

    /// Creates a transform that maps the unit rectangle onto `bbox`.
    pub fn from_bbox(bbox: NonZeroRect) -> Self {
        Transform::from_row(bbox.width(), 0.0, 0.0, bbox.height(), bbox.x(), bbox.y())
    }

    /// Checks that all components are finite.
    pub fn is_finite(&self) -> bool {
        self.sx.is_finite()
            && self.ky.is_finite()
            && self.kx.is_finite()
            && self.sy.is_finite()
            && self.tx.is_finite()
            && self.ty.is_finite()
    }

    /// Checks that the transform is finite and has a non-zero scale.
    pub fn is_valid(&self) -> bool {
        if self.is_finite() {
            let (sx, sy) = self.get_scale();
            !(sx.abs() <= f32::EPSILON || sy.abs() <= f32::EPSILON)
        } else {
            false
        }
    }

    /// Checks that the transform is the identity.
    pub fn is_identity(&self) -> bool {
        *self == Transform::default()
    }

    /// Checks that the transform only scales.
    pub fn is_scale(&self) -> bool {
        self.has_scale() && !self.has_skew() && !self.has_translate()
    }

    /// Checks that the transform only skews.
    pub fn is_skew(&self) -> bool {
        !self.has_scale() && self.has_skew() && !self.has_translate()
    }

    /// Checks that the transform only translates.
    pub fn is_translate(&self) -> bool {
        !self.has_scale() && !self.has_skew() && self.has_translate()
    }

    /// Checks that the transform only scales and translates.
    pub fn is_scale_translate(&self) -> bool {
        (self.has_scale() || self.has_translate()) && !self.has_skew()
    }

    /// Checks that the transform scales.
    pub fn has_scale(&self) -> bool {
        self.sx != 1.0 || self.sy != 1.0
    }

    /// Checks that the transform skews.
    pub fn has_skew(&self) -> bool {
        self.kx != 0.0 || self.ky != 0.0
    }

    /// Checks that the transform translates.
    pub fn has_translate(&self) -> bool {
        self.tx != 0.0 || self.ty != 0.0
    }

    /// Returns the scale factors.
    pub fn get_scale(&self) -> (f32, f32) {
        let x_scale = (self.sx * self.sx + self.kx * self.kx).sqrt();
        let y_scale = (self.ky * self.ky + self.sy * self.sy).sqrt();
        (x_scale, y_scale)
    }

    /// Returns the transform scaled before itself.
    #[must_use]
    pub fn pre_scale(&self, sx: f32, sy: f32) -> Self {
        self.pre_concat(Transform::from_scale(sx, sy))
    }

    /// Returns the transform scaled after itself.
    #[must_use]
    pub fn post_scale(&self, sx: f32, sy: f32) -> Self {
        self.post_concat(Transform::from_scale(sx, sy))
    }

    /// Returns the transform translated before itself.
    #[must_use]
    pub fn pre_translate(&self, tx: f32, ty: f32) -> Self {
        self.pre_concat(Transform::from_translate(tx, ty))
    }

    /// Returns the transform translated after itself.
    #[must_use]
    pub fn post_translate(&self, tx: f32, ty: f32) -> Self {
        self.post_concat(Transform::from_translate(tx, ty))
    }

    /// Returns the transform rotated before itself. The angle is in degrees.
    #[must_use]
    pub fn pre_rotate(&self, angle: f32) -> Self {
        self.pre_concat(Transform::from_rotate(angle))
    }

    /// Returns the transform rotated after itself. The angle is in degrees.
    #[must_use]
    pub fn post_rotate(&self, angle: f32) -> Self {
        self.post_concat(Transform::from_rotate(angle))
    }

    /// Returns the transform rotated around a point before itself. The angle is in degrees.
    #[must_use]
    pub fn pre_rotate_at(&self, angle: f32, tx: f32, ty: f32) -> Self {
        self.pre_concat(Transform::from_rotate_at(angle, tx, ty))
    }

    /// Returns the transform rotated around a point after itself. The angle is in degrees.
    #[must_use]
    pub fn post_rotate_at(&self, angle: f32, tx: f32, ty: f32) -> Self {
        self.post_concat(Transform::from_rotate_at(angle, tx, ty))
    }

    /// `self` applied after `other`.
    #[must_use]
    pub fn pre_concat(&self, other: Self) -> Self {
        concat_transforms(*self, other)
    }

    /// `other` applied after `self`.
    #[must_use]
    pub fn post_concat(&self, other: Self) -> Self {
        concat_transforms(other, *self)
    }

    /// Maps a point in place.
    pub fn map_point(&self, point: &mut Point) {
        if self.is_identity() {
            return;
        }
        if self.is_translate() {
            point.x += self.tx;
            point.y += self.ty;
        } else if self.is_scale_translate() {
            point.x = point.x * self.sx + self.tx;
            point.y = point.y * self.sy + self.ty;
        } else {
            let x = point.x * self.sx + point.y * self.kx + self.tx;
            let y = point.x * self.ky + point.y * self.sy + self.ty;
            point.x = x;
            point.y = y;
        }
    }

    /// Maps points in place.
    pub fn map_points(&self, points: &mut [Point]) {
        if points.is_empty() || self.is_identity() {
            return;
        }
        if self.is_translate() {
            for p in points {
                p.x += self.tx;
                p.y += self.ty;
            }
        } else if self.is_scale_translate() {
            for p in points {
                p.x = p.x * self.sx + self.tx;
                p.y = p.y * self.sy + self.ty;
            }
        } else {
            for p in points {
                let x = p.x * self.sx + p.y * self.kx + self.tx;
                let y = p.x * self.ky + p.y * self.sy + self.ty;
                p.x = x;
                p.y = y;
            }
        }
    }

    /// Returns the inverted transform. Returns `None` when the transform is not invertible.
    pub fn invert(&self) -> Option<Self> {
        if self.is_identity() {
            return Some(*self);
        }

        if self.is_scale_translate() && self.has_scale() && self.sx != 0.0 && self.sy != 0.0 {
            let inv_x = 1.0 / self.sx;
            let inv_y = 1.0 / self.sy;
            return Some(Transform::from_row(
                inv_x,
                0.0,
                0.0,
                inv_y,
                -self.tx * inv_x,
                -self.ty * inv_y,
            ));
        }

        let det = f64::from(self.sx) * f64::from(self.sy) - f64::from(self.kx) * f64::from(self.ky);
        if det == 0.0 || !det.is_finite() || det.abs() <= 1e-36 {
            return None;
        }
        let inv_det = 1.0 / det;
        let inv = Transform::from_row(
            (f64::from(self.sy) * inv_det) as f32,
            (-f64::from(self.ky) * inv_det) as f32,
            (-f64::from(self.kx) * inv_det) as f32,
            (f64::from(self.sx) * inv_det) as f32,
            ((f64::from(self.kx) * f64::from(self.ty) - f64::from(self.sx) * f64::from(self.tx))
                * inv_det) as f32,
            ((f64::from(self.ky) * f64::from(self.tx) - f64::from(self.sx) * f64::from(self.ty))
                * inv_det) as f32,
        );
        if inv.is_finite() { Some(inv) } else { None }
    }
}

fn concat_transforms(a: Transform, b: Transform) -> Transform {
    if a.is_identity() {
        b
    } else if b.is_identity() {
        a
    } else if !a.has_skew() && !b.has_skew() {
        Transform::from_row(
            a.sx * b.sx,
            0.0,
            0.0,
            a.sy * b.sy,
            a.sx * b.tx + a.tx,
            a.sy * b.ty + a.ty,
        )
    } else {
        Transform::from_row(
            mul_add_mul(a.sx, b.sx, a.kx, b.ky),
            mul_add_mul(a.ky, b.sx, a.sy, b.ky),
            mul_add_mul(a.sx, b.kx, a.kx, b.sy),
            mul_add_mul(a.ky, b.kx, a.sy, b.sy),
            mul_add_mul(a.sx, b.tx, a.kx, b.ty) + a.tx,
            mul_add_mul(a.ky, b.tx, a.sy, b.ty) + a.ty,
        )
    }
}

fn mul_add_mul(a: f32, b: f32, c: f32, d: f32) -> f32 {
    (f64::from(a) * f64::from(b) + f64::from(c) * f64::from(d)) as f32
}
