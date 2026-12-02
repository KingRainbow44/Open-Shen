use open_shen_ecs::prelude::*;

/// `[game.world]`, inserted by the game; every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct WorldSceneConfig {
    /// Stricter than the official table check.
    pub area_polygon_check: bool,
    /// Stricter than official, which checks only the distance to a trans point.
    pub strict_point_scene: bool,
    /// Stricter than official: a force synced non-avatar must be one the sender controls.
    pub strict_force_sync: bool,
    /// Stricter than official until 045's `ResistClimateMixin`: no warmth slows the meter.
    pub climate_meter: bool,
    /// Official `is_check_unexpected_pos`, off in its config too.
    pub check_unexpected_pos: bool,
    pub speed_check: SpeedCheckConfig,
}

/// Official `is_move_speed_check_drag_player` and `is_move_speed_check_kick_player`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeedCheckConfig {
    pub enforce: bool,
    pub kick: bool,
}
