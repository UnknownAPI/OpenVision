//! The standard library's shapes as Rust structures. Their types are
//! registered there; only their fields are known here, as any extension
//! knows them.

// Their definitions are the standard library's; the ones the macro also
// makes are not used and carry no text.
#![allow(dead_code, clippy::empty_docs)]

use crate::record::{Angle, At, Points, record};

record! {
    /// A segment.
    Segment = "std.segment2d", "Segment", "" {
        start: At, "", "";
        end: At, "", "";
    }
}
record! {
    /// A direction.
    Vector = "std.vector2d", "Vector", "" {
        x: f64, "", "";
        y: f64, "", "";
        frame: String, "", "";
    }
}
record! {
    /// An infinite line.
    Line = "std.line2d", "Line", "" {
        origin: At, "", "";
        direction: Vector, "", "";
    }
}
record! {
    /// A circle.
    Circle = "std.circle", "Circle", "" {
        center: At, "", "";
        radius: f64, "", "";
    }
}
record! {
    /// An ellipse.
    Ellipse = "std.ellipse", "Ellipse", "" {
        center: At, "", "";
        semi_major: f64, "", "";
        semi_minor: f64, "", "";
        angle: Angle, "", "";
    }
}
record! {
    /// A closed polygon.
    Polygon = "std.polygon", "Polygon", "" {
        vertices: Points, "", "";
    }
}
record! {
    /// A rectangle along the axes of its frame.
    Rectangle = "std.rectangle", "Rectangle", "" {
        center: At, "", "";
        width: f64, "", "";
        height: f64, "", "";
    }
}
record! {
    /// A pose in the plane.
    Transform = "std.transform2d", "Transform", "" {
        from: String, "", "";
        to: String, "", "";
        x: f64, "", "";
        y: f64, "", "";
        angle: Angle, "", "";
        scale: f64, "", "";
    }
}
record! {
    /// The size of one unit of a frame.
    PixelSize = "std.calibration", "Calibration", "" {
        frame: String, "", "";
        pixel_size: crate::record::Length, "", "";
        id: String, "", "";
        version: i64, "", "";
    }
}
