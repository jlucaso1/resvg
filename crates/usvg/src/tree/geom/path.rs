// Copyright 2026 the Resvg Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Path storage and building.

use super::{Point, Rect, Transform};

/// One path segment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathSegment {
    /// Starts a new contour at the point.
    MoveTo(Point),
    /// Adds a line segment to the point.
    LineTo(Point),
    /// Adds a quadratic curve segment.
    QuadTo(Point, Point),
    /// Adds a cubic curve segment.
    CubicTo(Point, Point, Point),
    /// Closes the current contour.
    Close,
}

/// An immutable path with a precomputed bounds over all points,
/// including curve control points.
#[derive(Clone, PartialEq)]
pub struct Path {
    segments: Vec<PathSegment>,
    bounds: Rect,
}

impl Path {
    /// Returns the number of segments.
    pub fn len(&self) -> usize {
        self.segments.len()
    }

    /// Checks that the size is empty.
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Returns the bounds over all points, including curve control points.
    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    /// Returns an iterator over the path segments.
    pub fn segments(&self) -> impl Iterator<Item = PathSegment> + '_ {
        self.segments.iter().copied()
    }

    /// Returns the first point of the first segment.
    pub fn first_point(&self) -> Option<Point> {
        self.segments.first().and_then(|seg| match *seg {
            PathSegment::MoveTo(p) | PathSegment::LineTo(p) => Some(p),
            PathSegment::QuadTo(_, p) => Some(p),
            PathSegment::CubicTo(_, _, p) => Some(p),
            PathSegment::Close => None,
        })
    }

    /// Tight bounds including curve extrema.
    pub fn compute_tight_bounds(&self) -> Option<Rect> {
        if self.segments.is_empty() {
            return None;
        }
        let kurbo_path = self.to_kurbo();
        let r = kurbo::Shape::bounding_box(&kurbo_path);
        Rect::from_ltrb(r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32)
    }

    /// Transforms the value. Returns `None` if the result is invalid.
    pub fn transform(self, ts: Transform) -> Option<Self> {
        if ts.is_identity() {
            return Some(self);
        }

        let mut points: Vec<Point> = Vec::with_capacity(self.segments.len() * 2);
        let mut segments: Vec<PathSegment> = Vec::with_capacity(self.segments.len());
        let map = |p: Point, points: &mut Vec<Point>| {
            let mut p = p;
            ts.map_point(&mut p);
            points.push(p);
            p
        };
        for seg in &self.segments {
            segments.push(match *seg {
                PathSegment::MoveTo(p) => PathSegment::MoveTo(map(p, &mut points)),
                PathSegment::LineTo(p) => PathSegment::LineTo(map(p, &mut points)),
                PathSegment::QuadTo(p1, p2) => {
                    PathSegment::QuadTo(map(p1, &mut points), map(p2, &mut points))
                }
                PathSegment::CubicTo(p1, p2, p3) => PathSegment::CubicTo(
                    map(p1, &mut points),
                    map(p2, &mut points),
                    map(p3, &mut points),
                ),
                PathSegment::Close => PathSegment::Close,
            });
        }

        Some(Path {
            bounds: Rect::from_points(&points)?,
            segments,
        })
    }

    /// Outlines the path as a stroke.
    pub fn stroke(&self, stroke: &Stroke, tolerance: f32) -> Option<Path> {
        // kurbo has no miter-clip join. Miter is used instead, which
        // only differs past the miter limit.
        let join = match stroke.line_join {
            LineJoin::Miter | LineJoin::MiterClip => kurbo::Join::Miter,
            LineJoin::Round => kurbo::Join::Round,
            LineJoin::Bevel => kurbo::Join::Bevel,
        };
        let cap = match stroke.line_cap {
            LineCap::Butt => kurbo::Cap::Butt,
            LineCap::Round => kurbo::Cap::Round,
            LineCap::Square => kurbo::Cap::Square,
        };

        let mut style = kurbo::Stroke::new(f64::from(stroke.width));
        style.join = join;
        style.miter_limit = f64::from(stroke.miter_limit);
        style.start_cap = cap;
        style.end_cap = cap;
        if let Some(dash) = &stroke.dash {
            style.dash_pattern = dash
                .array
                .iter()
                .map(|v| f64::from(*v))
                .collect::<kurbo::Dashes>();
            style.dash_offset = f64::from(dash.offset);
        }

        let outlined = kurbo::stroke(
            self.to_kurbo(),
            &style,
            &kurbo::StrokeOpts::default(),
            f64::from(tolerance),
        );

        let mut builder = PathBuilder::new();
        for el in outlined {
            match el {
                kurbo::PathEl::MoveTo(p) => builder.move_to(p.x as f32, p.y as f32),
                kurbo::PathEl::LineTo(p) => builder.line_to(p.x as f32, p.y as f32),
                kurbo::PathEl::QuadTo(p1, p) => {
                    builder.quad_to(p1.x as f32, p1.y as f32, p.x as f32, p.y as f32)
                }
                kurbo::PathEl::CurveTo(p1, p2, p) => builder.cubic_to(
                    p1.x as f32,
                    p1.y as f32,
                    p2.x as f32,
                    p2.y as f32,
                    p.x as f32,
                    p.y as f32,
                ),
                kurbo::PathEl::ClosePath => builder.close(),
            }
        }
        builder.finish()
    }

    fn to_kurbo(&self) -> kurbo::BezPath {
        let mut out = kurbo::BezPath::new();
        for seg in &self.segments {
            match *seg {
                PathSegment::MoveTo(p) => {
                    out.move_to((f64::from(p.x), f64::from(p.y)));
                }
                PathSegment::LineTo(p) => {
                    out.line_to((f64::from(p.x), f64::from(p.y)));
                }
                PathSegment::QuadTo(p1, p2) => {
                    out.quad_to(
                        (f64::from(p1.x), f64::from(p1.y)),
                        (f64::from(p2.x), f64::from(p2.y)),
                    );
                }
                PathSegment::CubicTo(p1, p2, p3) => {
                    out.curve_to(
                        (f64::from(p1.x), f64::from(p1.y)),
                        (f64::from(p2.x), f64::from(p2.y)),
                        (f64::from(p3.x), f64::from(p3.y)),
                    );
                }
                PathSegment::Close => {
                    out.close_path();
                }
            }
        }
        out
    }
}

impl std::fmt::Debug for Path {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Path")
            .field("segments", &self.segments)
            .field("bounds", &self.bounds)
            .finish()
    }
}

/// Builds a [`Path`].
#[derive(Clone, Debug, Default)]
pub struct PathBuilder {
    segments: Vec<PathSegment>,
    last_move_to: Option<Point>,
    move_to_required: bool,
}

impl PathBuilder {
    /// Creates an empty path builder.
    pub fn new() -> Self {
        PathBuilder {
            segments: Vec::new(),
            last_move_to: None,
            move_to_required: true,
        }
    }

    /// Creates a closed rectangular path.
    pub fn from_rect(rect: Rect) -> Path {
        Path {
            bounds: rect,
            segments: vec![
                PathSegment::MoveTo(Point::from_xy(rect.left(), rect.top())),
                PathSegment::LineTo(Point::from_xy(rect.right(), rect.top())),
                PathSegment::LineTo(Point::from_xy(rect.right(), rect.bottom())),
                PathSegment::LineTo(Point::from_xy(rect.left(), rect.bottom())),
                PathSegment::Close,
            ],
        }
    }

    /// Returns the number of segments.
    pub fn len(&self) -> usize {
        self.segments.len()
    }

    /// Checks that the size is empty.
    pub fn is_empty(&self) -> bool {
        self.segments.is_empty()
    }

    /// Adds the beginning of a contour.
    pub fn move_to(&mut self, x: f32, y: f32) {
        let p = Point::from_xy(x, y);
        if matches!(self.segments.last(), Some(PathSegment::MoveTo(_))) {
            let idx = self.segments.len() - 1;
            self.segments[idx] = PathSegment::MoveTo(p);
        } else {
            self.segments.push(PathSegment::MoveTo(p));
        }
        self.last_move_to = Some(p);
        self.move_to_required = false;
    }

    fn inject_move_to_if_needed(&mut self) {
        if self.move_to_required {
            let p = self.last_move_to.unwrap_or_else(Point::zero);
            self.move_to(p.x, p.y);
        }
    }

    /// Adds a line segment to the given point.
    pub fn line_to(&mut self, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.segments
            .push(PathSegment::LineTo(Point::from_xy(x, y)));
    }

    /// Adds a quadratic curve segment to the given point.
    pub fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.segments.push(PathSegment::QuadTo(
            Point::from_xy(x1, y1),
            Point::from_xy(x, y),
        ));
    }

    /// Adds a cubic curve segment to the given point.
    pub fn cubic_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.inject_move_to_if_needed();
        self.segments.push(PathSegment::CubicTo(
            Point::from_xy(x1, y1),
            Point::from_xy(x2, y2),
            Point::from_xy(x, y),
        ));
    }

    /// Closes the current contour.
    pub fn close(&mut self) {
        if !self.segments.is_empty() && !matches!(self.segments.last(), Some(PathSegment::Close)) {
            self.segments.push(PathSegment::Close);
        }
        self.move_to_required = true;
    }

    /// Returns the last point, if any.
    pub fn last_point(&self) -> Option<Point> {
        for seg in self.segments.iter().rev() {
            match *seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => return Some(p),
                PathSegment::QuadTo(_, p) => return Some(p),
                PathSegment::CubicTo(_, _, p) => return Some(p),
                PathSegment::Close => {}
            }
        }
        None
    }

    /// Adds a closed rectangle contour.
    pub fn push_rect(&mut self, rect: Rect) {
        self.move_to(rect.left(), rect.top());
        self.line_to(rect.right(), rect.top());
        self.line_to(rect.right(), rect.bottom());
        self.line_to(rect.left(), rect.bottom());
        self.close();
    }

    /// Appends another path.
    pub fn push_path(&mut self, other: &Path) {
        self.last_move_to = other.segments.iter().find_map(|seg| match *seg {
            PathSegment::MoveTo(p) => Some(p),
            _ => None,
        });
        self.segments.extend_from_slice(&other.segments);
    }

    /// Removes all segments.
    pub fn clear(&mut self) {
        self.segments.clear();
        self.last_move_to = None;
        self.move_to_required = true;
    }

    /// Finishes the builder. Returns `None` when the path is empty, has a single segment, or has invalid bounds.
    pub fn finish(self) -> Option<Path> {
        if self.segments.len() <= 1 {
            return None;
        }

        let mut points: Vec<Point> = Vec::new();
        for seg in &self.segments {
            match *seg {
                PathSegment::MoveTo(p) | PathSegment::LineTo(p) => points.push(p),
                PathSegment::QuadTo(p1, p2) => {
                    points.push(p1);
                    points.push(p2);
                }
                PathSegment::CubicTo(p1, p2, p3) => {
                    points.push(p1);
                    points.push(p2);
                    points.push(p3);
                }
                PathSegment::Close => {}
            }
        }

        Some(Path {
            bounds: Rect::from_points(&points)?,
            segments: self.segments,
        })
    }
}

/// Stroke line cap style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineCap {
    /// Flat cap at the contour end.
    Butt,
    /// Round cap.
    Round,
    /// Square cap extending past the contour end.
    Square,
}

impl Default for LineCap {
    fn default() -> Self {
        LineCap::Butt
    }
}

/// Stroke line join style.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineJoin {
    /// Miter join.
    Miter,
    /// Miter join clipped at the miter limit.
    MiterClip,
    /// Round join.
    Round,
    /// Bevel join.
    Bevel,
}

impl Default for LineJoin {
    fn default() -> Self {
        LineJoin::Miter
    }
}

/// Stroke dash pattern. The array holds alternating on and off lengths.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeDash {
    array: Vec<f32>,
    offset: f32,
}

impl StrokeDash {
    /// Creates a dash pattern from alternating on and off lengths.
    /// Returns `None` for an invalid pattern.
    pub fn new(dash_array: Vec<f32>, dash_offset: f32) -> Option<Self> {
        if !dash_offset.is_finite()
            || dash_array.len() < 2
            || dash_array.len() % 2 != 0
            || dash_array.iter().any(|n| *n < 0.0)
        {
            return None;
        }

        let interval_len: f32 = dash_array.iter().sum();
        if !(interval_len > 0.0 && interval_len.is_finite()) {
            return None;
        }

        Some(StrokeDash {
            array: dash_array,
            offset: dash_offset,
        })
    }
}

/// Stroke parameters for outlining a path.
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    /// Stroke width.
    pub width: f32,
    /// Miter limit.
    pub miter_limit: f32,
    /// Line cap style.
    pub line_cap: LineCap,
    /// Line join style.
    pub line_join: LineJoin,
    /// Dash pattern, if any.
    pub dash: Option<StrokeDash>,
}

impl Default for Stroke {
    fn default() -> Self {
        Stroke {
            width: 1.0,
            miter_limit: 4.0,
            line_cap: LineCap::default(),
            line_join: LineJoin::default(),
            dash: None,
        }
    }
}
