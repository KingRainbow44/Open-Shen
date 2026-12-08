use open_shen_ecs::prelude::*;

/// `[game.world]`, inserted by the game.
///
/// Every switch is off by default.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct WorldSceneConfig {
    /// Refuse an area entry from a position outside the area's polygon, beyond the table check.
    pub area_polygon_check: bool,
    /// Refuse a point of another scene than the player's, beyond the distance to a trans point.
    pub strict_point_scene: bool,
    /// A force synced non-avatar must be one the sender controls.
    pub strict_force_sync: bool,
    /// No warmth slows the meter until `ResistClimateMixin` exists.
    pub climate_meter: bool,
    /// Send a player found off the open area back to a safe spot in its scene.
    pub check_unexpected_pos: bool,
    /// Looser than official: a console teleport within the scene keeps the last valid position.
    pub keep_last_valid_across_console_tp: bool,
    pub speed_check: SpeedCheckConfig,
}

/// Whether a failed move speed check drags or kicks the player.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpeedCheckConfig {
    pub enforce: bool,
    pub kick: bool,
}
