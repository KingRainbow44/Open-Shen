//! Official `Quaternion` math for routes: Unity euler degrees in and out.

use open_shen_resources::RotAngleType;
use open_shen_types::Vec3;

/// Official `Quaternion::toAxisAngle` treats a smaller sine as no axis.
const MIN_SINE: f32 = f32::EPSILON;

/// Official `RouteAxisAngle`: a turn of `angle` degrees about `axis`; the default turns nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct AxisAngle {
    pub axis: Vec3,
    pub angle: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    /// Official `Quaternion::fromEuler`: degrees, applied as `y * x * z`, like Unity.
    pub(crate) fn from_euler(euler: Vec3) -> Self {
        let (sx, cx) = (euler.x.to_radians() / 2.0).sin_cos();
        let (sy, cy) = (euler.y.to_radians() / 2.0).sin_cos();
        let (sz, cz) = (euler.z.to_radians() / 2.0).sin_cos();

        Self {
            x: cy * sx * cz + sy * cx * sz,
            y: sy * cx * cz - cy * sx * sz,
            z: cy * cx * sz - sy * sx * cz,
            w: cy * cx * cz + sy * sx * sz,
        }
    }

    /// Official `Quaternion::toEuler`, degrees, not wrapped into `[0, 360)`.
    pub(crate) fn to_euler(self) -> Vec3 {
        let Self { x, y, z, w } = self;
        let pitch_sine = y * z - w * x;
        let pitch = -(2.0 * pitch_sine).clamp(-1.0, 1.0).asin();
        // Official's gimbal lock branch: all the turn goes on y, none on z.
        let euler = if pitch_sine.abs() >= 0.499_999 {
            let (a, b) = (w * z + x * y, w * x - y * z);
            let (c, e) = (x * y - w * z, w * x + y * z);
            Vec3::new(pitch, (b * c + a * e).atan2(b * e - a * c), 0.0)
        } else {
            let yaw = (2.0 * (w * y + x * z)).atan2(w * w + z * z - x * x - y * y);
            let roll = (2.0 * (w * z + x * y)).atan2(w * w + y * y - z * z - x * x);
            Vec3::new(pitch, yaw, roll)
        };

        Vec3::new(
            euler.x.to_degrees(),
            euler.y.to_degrees(),
            euler.z.to_degrees(),
        )
    }

    /// Official `Quaternion::fromAxisAngle`, the angle in degrees.
    pub(crate) fn from_axis_angle(axis: Vec3, angle: f32) -> Self {
        let (s, c) = (angle.to_radians() / 2.0).sin_cos();
        Self {
            x: axis.x * s,
            y: axis.y * s,
            z: axis.z * s,
            w: c,
        }
    }

    /// Official `Quaternion::toAxisAngle`: the angle in degrees, `[0, 360]`.
    fn to_axis_angle(self) -> (Vec3, f32) {
        let w = self.w.clamp(-1.0, 1.0);
        let angle = (2.0 * w.acos()).to_degrees();
        let s = (1.0 - w * w).sqrt();
        if s < MIN_SINE {
            return (Vec3::new(1.0, 0.0, 0.0), angle);
        }

        (Vec3::new(self.x / s, self.y / s, self.z / s), angle)
    }

    fn inverse(self) -> Self {
        let norm = self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w;
        Self {
            x: -self.x / norm,
            y: -self.y / norm,
            z: -self.z / norm,
            w: self.w / norm,
        }
    }
}

impl std::ops::Mul for Quat {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Self {
            x: self.w * rhs.x + self.x * rhs.w + self.y * rhs.z - self.z * rhs.y,
            y: self.w * rhs.y + self.y * rhs.w + self.z * rhs.x - self.x * rhs.z,
            z: self.w * rhs.z + self.z * rhs.w + self.x * rhs.y - self.y * rhs.x,
            w: self.w * rhs.w - self.x * rhs.x - self.y * rhs.y - self.z * rhs.z,
        }
    }
}

/// Official `Quaternion::calcDeltaRotation`: the angle between two euler rotations, `[0, 180]`.
pub(crate) fn delta_degrees(from: Vec3, to: Vec3) -> f32 {
    let turn = Quat::from_euler(from).inverse() * Quat::from_euler(to);
    let angle = turn.to_axis_angle().1 % 360.0;
    if angle > 180.0 { 360.0 - angle } else { angle }
}

/// Official `RoutePoint::calcQuaternion`: `progress` of the short turn from `from` to `to`.
pub(crate) fn turn_towards(from: Vec3, to: Vec3, progress: f32) -> Vec3 {
    let (axis, angle) = short_turn(from, to);
    let step = Quat::from_axis_angle(axis, progress.clamp(0.0, 1.0) * angle);
    (Quat::from_euler(from) * step).to_euler()
}

/// The axis and angle, at most 180 degrees, that turn `from` into `to`.
fn short_turn(from: Vec3, to: Vec3) -> (Vec3, f32) {
    let turn = Quat::from_euler(from).inverse() * Quat::from_euler(to);
    let (axis, angle) = turn.to_axis_angle();
    if angle > 180.0 {
        return (-axis, 360.0 - angle);
    }

    (axis, angle)
}

/// Official `createHomeGatherBundle`: a child's offset turned by its parent, rotations composed.
pub fn child_pose(
    parent_pos: Vec3,
    parent_rot: Vec3,
    offset: Vec3,
    local_rot: Vec3,
) -> (Vec3, Vec3) {
    let parent = Quat::from_euler(parent_rot);
    let point = Quat {
        x: offset.x,
        y: offset.y,
        z: offset.z,
        w: 0.0,
    };
    let turned = parent * point * parent.inverse();
    let pos = parent_pos + Vec3::new(turned.x, turned.y, turned.z);

    (pos, (parent * Quat::from_euler(local_rot)).to_euler())
}

/// Official `RoutePoint::calcAxisAngle` with `round_n`: the short turn, then whole rounds more.
pub(crate) fn round_turn(from: Vec3, to: Vec3, rounds: i32) -> AxisAngle {
    let (axis, angle) = short_turn(from, to);
    let rounds = match rounds {
        0 => 0.0,
        rounds if rounds > 0 => (rounds - 1) as f32,
        rounds => rounds as f32,
    };

    AxisAngle {
        axis,
        angle: angle + 360.0 * rounds,
    }
}

/// Official `RoutePoint::getAxisByRotAngleType`.
pub(crate) fn angle_axis(kind: RotAngleType) -> Vec3 {
    match kind {
        RotAngleType::X => Vec3::new(1.0, 0.0, 0.0),
        RotAngleType::Y => Vec3::new(0.0, 1.0, 0.0),
        RotAngleType::Z => Vec3::new(0.0, 0.0, 1.0),
    }
}

/// `base` turned by `turn`, with no canonical short way, unlike `spin`.
pub(crate) fn turned(base: Vec3, turn: AxisAngle) -> Vec3 {
    (Quat::from_euler(base) * Quat::from_axis_angle(turn.axis, turn.angle)).to_euler()
}

/// Official `RouteAxisAngle::canonicalize` then `fromAxisAngle`, applied after `from`.
pub(crate) fn spin(from: Vec3, axis: Vec3, angle: f32) -> Vec3 {
    let (mut axis, mut angle) = (axis, angle % 360.0);
    if angle < 0.0 {
        axis = -axis;
        angle = -angle;
    }
    if angle > 180.0 {
        angle = 360.0 - angle;
        axis = -axis;
    }

    (Quat::from_euler(from) * Quat::from_axis_angle(axis, angle)).to_euler()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(got: Vec3, want: Vec3) {
        let off = got.distance(want);
        assert!(off < 1e-3, "{got:?} vs {want:?}");
    }

    #[test]
    fn euler_angles_survive_a_round_trip_through_a_quaternion() {
        for euler in [
            Vec3::ZERO,
            Vec3::new(0.0, 90.0, 0.0),
            Vec3::new(30.0, 45.0, 60.0),
            Vec3::new(-20.0, -100.0, 10.0),
        ] {
            close(Quat::from_euler(euler).to_euler(), euler);
        }
    }

    #[test]
    fn the_delta_between_two_rotations_is_the_short_angle() {
        let delta = delta_degrees(Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.0, 100.0, 0.0));
        assert!((delta - 90.0).abs() < 1e-3, "{delta}");
        let back = delta_degrees(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 270.0, 0.0));
        assert!((back - 90.0).abs() < 1e-3, "{back}");
        assert!(delta_degrees(Vec3::ZERO, Vec3::ZERO).abs() < 1e-3);
    }

    #[test]
    fn a_child_offset_turns_with_its_parent() {
        let parent_pos = Vec3::new(10.0, 0.0, 10.0);
        let (pos, rot) = child_pose(
            parent_pos,
            Vec3::new(0.0, 90.0, 0.0),
            Vec3::new(1.0, 2.0, 0.0),
            Vec3::new(0.0, 30.0, 0.0),
        );
        close(pos, Vec3::new(10.0, 2.0, 9.0));
        close(rot, Vec3::new(0.0, 120.0, 0.0));
        let (pos, rot) = child_pose(parent_pos, Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0), Vec3::ZERO);
        close(pos, Vec3::new(11.0, 0.0, 10.0));
        close(rot, Vec3::ZERO);
    }

    #[test]
    fn a_turn_towards_takes_the_short_way_by_progress() {
        let from = Vec3::new(0.0, 0.0, 0.0);
        close(
            turn_towards(from, Vec3::new(0.0, 90.0, 0.0), 0.5),
            Vec3::new(0.0, 45.0, 0.0),
        );
        close(
            turn_towards(from, Vec3::new(0.0, 270.0, 0.0), 0.5),
            Vec3::new(0.0, -45.0, 0.0),
        );
        close(
            turn_towards(from, Vec3::new(0.0, 90.0, 0.0), 2.0),
            Vec3::new(0.0, 90.0, 0.0),
        );
        close(turn_towards(from, from, 0.5), from);
    }

    #[test]
    fn a_round_turn_adds_a_full_turn_for_each_round_past_the_first() {
        let quarter = Vec3::new(0.0, 90.0, 0.0);
        let angle = |rounds| round_turn(Vec3::ZERO, quarter, rounds).angle;
        for (rounds, want) in [(0, 90.0), (1, 90.0), (2, 450.0), (3, 810.0), (-1, -270.0)] {
            assert!(
                (angle(rounds) - want).abs() < 1e-3,
                "{rounds}: {}",
                angle(rounds)
            );
        }
        close(
            round_turn(Vec3::ZERO, quarter, 0).axis,
            Vec3::new(0.0, 1.0, 0.0),
        );
        let back = round_turn(Vec3::ZERO, Vec3::new(0.0, 270.0, 0.0), 0);
        assert!((back.angle - 90.0).abs() < 1e-3, "{}", back.angle);
        close(back.axis, Vec3::new(0.0, -1.0, 0.0));
    }

    #[test]
    fn the_rot_angle_axis_is_x_by_default_and_y_or_z_when_named() {
        assert_eq!(
            angle_axis(RotAngleType::default()),
            Vec3::new(1.0, 0.0, 0.0)
        );
        assert_eq!(angle_axis(RotAngleType::Y), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(angle_axis(RotAngleType::Z), Vec3::new(0.0, 0.0, 1.0));
    }

    #[test]
    fn a_turn_applies_its_axis_angle_after_the_base() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        let turn = |angle| AxisAngle { axis: up, angle };
        close(
            turned(Vec3::new(0.0, 10.0, 0.0), turn(30.0)),
            Vec3::new(0.0, 40.0, 0.0),
        );
        close(turned(Vec3::ZERO, turn(270.0)), Vec3::new(0.0, -90.0, 0.0));
        close(
            turned(Vec3::new(0.0, 10.0, 0.0), AxisAngle::default()),
            Vec3::new(0.0, 10.0, 0.0),
        );
    }

    #[test]
    fn a_spin_turns_about_its_axis_after_the_start() {
        let up = Vec3::new(0.0, 1.0, 0.0);
        close(
            spin(Vec3::new(0.0, 10.0, 0.0), up, 30.0),
            Vec3::new(0.0, 40.0, 0.0),
        );
        close(spin(Vec3::ZERO, up, 400.0), Vec3::new(0.0, 40.0, 0.0));
        close(spin(Vec3::ZERO, up, 270.0), Vec3::new(0.0, -90.0, 0.0));
    }
}
