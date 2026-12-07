use open_shen_ecs::prelude::*;

/// `[game.world]`, inserted by the game; every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct WorldSceneConfig {
    /// Stricter than the table check.
    pub area_polygon_check: bool,
    /// Stricter than checking only the distance to a trans point.
    pub strict_point_scene: bool,
    /// A force synced non-avatar must be one the sender controls.
    pub strict_force_sync: bool,
    /// No warmth slows the meter until `ResistClimateMixin` exists.
    pub climate_meter: bool,
    pub check_unexpected_pos: bool,
    pub speed_check: SpeedCheckConfig,
}

/// Whether a failed move speed check drags or kicks the player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeedCheckConfig {
    pub enforce: bool,
    pub kick: bool,
}
