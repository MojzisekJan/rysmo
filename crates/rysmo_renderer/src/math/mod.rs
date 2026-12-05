//! Renderer geometry primitives, retained from the source snapshot.
pub mod abstract_line;
pub mod approx;
pub mod bbox;
pub mod mat;
pub mod mat_ext;
pub mod quat;
pub mod ray;
pub mod scalar;
pub mod util;
pub mod vec;
pub use crate::assert_approx_eq;
pub use vec::{Vec2d, Vec2f, Vec3d, Vec3f};
