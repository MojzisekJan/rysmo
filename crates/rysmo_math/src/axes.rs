//! The editable drawing coordinate frame, independent of model geometry.
use crate::{Axis, DVec3, EPS, Plane};
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DrawingAxes {
    pub origin: DVec3,
    pub x: DVec3,
    pub y: DVec3,
}
impl Default for DrawingAxes {
    fn default() -> Self {
        Self { origin: DVec3::ZERO, x: DVec3::X, y: DVec3::Y }
    }
}
impl DrawingAxes {
    pub fn new(origin: DVec3, x: DVec3, y: DVec3) -> Option<Self> {
        if !origin.is_finite() || !x.is_finite() || !y.is_finite() || x.length() < EPS {
            return None;
        }
        let x = x.normalize();
        let y = y - x * y.dot(x);
        if y.length() < EPS {
            return None;
        }
        Some(Self { origin, x, y: y.normalize() })
    }
    pub fn basis(self) -> crate::DMat4 {
        crate::DMat4::from_cols(self.x.extend(0.0), self.y.extend(0.0), self.z().extend(0.0), crate::DVec4::W)
    }
    pub fn valid(self) -> bool {
        self.origin.is_finite()
            && self.x.is_finite()
            && self.y.is_finite()
            && (self.x.length() - 1.0).abs() < 1e-6
            && (self.y.length() - 1.0).abs() < 1e-6
            && self.x.dot(self.y).abs() < 1e-6
    }
    pub fn z(self) -> DVec3 {
        self.x.cross(self.y).normalize()
    }
    pub fn dir(self, axis: Axis) -> DVec3 {
        match axis {
            Axis::X => self.x,
            Axis::Y => self.y,
            Axis::Z => self.z(),
        }
    }
    pub fn plane(self) -> Plane {
        Plane::new(self.z(), self.origin)
    }
    pub fn rect_axes(self, plane: &Plane) -> (DVec3, DVec3) {
        let n = plane.normal;
        let axes = [self.x, self.y, self.z()];
        // As in `model_axes`, roundoff in the normal must not decide between equal axes.
        let least = axes.iter().map(|axis| axis.dot(n).abs()).fold(f64::INFINITY, f64::min);
        let axis = axes.into_iter().find(|axis| axis.dot(n).abs() <= least + 1e-12).unwrap_or(self.x);
        let u = (axis - n * axis.dot(n)).normalize();
        (u, n.cross(u))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundoff_in_the_normal_does_not_turn_the_rectangle_axes() {
        let axes = DrawingAxes::default();
        let n = DVec3::new(1.0, 1.0, 0.5).normalize();
        let first = axes.rect_axes(&Plane::new(DVec3::new(0.6, 0.6, 0.8), DVec3::ZERO)).0;
        for normal in [DVec3::new(0.6 + 1e-15, 0.6, 0.8), DVec3::new(0.6, 0.6 + 1e-15, 0.8)] {
            assert!(axes.rect_axes(&Plane::new(normal, DVec3::ZERO)).0.distance(first) < 1e-9);
        }
        assert!(axes.rect_axes(&Plane::new(n, DVec3::ZERO)).0.dot(n).abs() < 1e-12);
    }
}
