use std::ops::{Add, Div, Mul, Neg, Sub};

/// A position, or Euler angles in degrees as the client sends rotations.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(default))]
pub struct Vec2 {
    pub x: f32,
    pub y: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0);

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    pub fn length(self) -> f32 {
        self.distance(Self::ZERO)
    }

    pub fn distance(self, other: Self) -> f32 {
        self.distance_squared(other).sqrt()
    }

    pub fn distance_squared(self, other: Self) -> f32 {
        let delta = self - other;
        delta.x * delta.x + delta.y * delta.y + delta.z * delta.z
    }

    /// The ground plane, which block rects and areas use.
    pub const fn xz(self) -> Vec2 {
        Vec2::new(self.x, self.z)
    }
}

impl Vec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    pub fn length(self) -> f32 {
        self.x.hypot(self.y)
    }

    pub fn distance(self, other: Self) -> f32 {
        (self - other).length()
    }
}

macro_rules! vector_ops {
    ($name:ident { $($axis:ident),+ }) => {
        impl Add for $name {
            type Output = Self;

            fn add(self, rhs: Self) -> Self {
                Self { $($axis: self.$axis + rhs.$axis),+ }
            }
        }

        impl Sub for $name {
            type Output = Self;

            fn sub(self, rhs: Self) -> Self {
                Self { $($axis: self.$axis - rhs.$axis),+ }
            }
        }

        impl Neg for $name {
            type Output = Self;

            fn neg(self) -> Self {
                Self { $($axis: -self.$axis),+ }
            }
        }

        impl Mul<f32> for $name {
            type Output = Self;

            fn mul(self, rhs: f32) -> Self {
                Self { $($axis: self.$axis * rhs),+ }
            }
        }

        impl Div<f32> for $name {
            type Output = Self;

            fn div(self, rhs: f32) -> Self {
                Self { $($axis: self.$axis / rhs),+ }
            }
        }
    };
}

vector_ops!(Vec3 { x, y, z });
vector_ops!(Vec2 { x, y });

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vec3_distance_matches_the_euclidean_formula() {
        let from = Vec3::new(1.0, 2.0, 3.0);
        let to = Vec3::new(4.0, 6.0, 15.0);
        assert_eq!(from.distance_squared(to), 169.0);
        assert_eq!(from.distance(to), 13.0);
        assert_eq!((to - from).length(), 13.0);
        assert_eq!(Vec2::new(3.0, 4.0).distance(Vec2::default()), 5.0);
        assert_eq!(Vec2::new(-3.0, 4.0).length(), 5.0);
    }

    #[cfg(feature = "serde")]
    #[test]
    fn vec3_deserializes_missing_axes_as_zero() {
        let partial: Vec3 = serde_json::from_str(r#"{"x": 1.5, "z": -2.0}"#).unwrap();
        assert_eq!(partial, Vec3::new(1.5, 0.0, -2.0));
        assert_eq!(serde_json::from_str::<Vec3>("{}").unwrap(), Vec3::ZERO);
    }

    #[test]
    fn vec3_xz_drops_the_height() {
        assert_eq!(Vec3::new(1.0, 200.0, 3.0).xz(), Vec2::new(1.0, 3.0));
    }
}
