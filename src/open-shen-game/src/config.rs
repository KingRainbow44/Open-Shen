//! `[game]` and its sections, whose values reach logic crates through world resources, not serde.

use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::Duration;

use open_shen_bootstrap::{ConfigDoc, ConfigError, PluginsConfig};
use open_shen_common::{MAIL_CONTENT_MAX_BYTES, MAIL_SENDER_MAX_BYTES, MAIL_TITLE_MAX_BYTES};
use open_shen_feature_mail::system::MAX_ATTACHMENTS;
use open_shen_i18n::Locale;
use open_shen_lua::VmLimits;
use open_shen_resources::{Lang, ResourcesConfig};
use open_shen_transport::tunnel::TunnelListenConfig;
use open_shen_transport::{BrokerConfig, HotfixConfig, check_hotfix};
use open_shen_types::{TimeZone, UnixMillis};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use tokio::sync::Semaphore;

use crate::login::ping::TIMESCALE_LIMIT;
use crate::runtime::RuntimeConfig;
use crate::save::Backoff;

const TICK_HZ_RANGE: RangeInclusive<u32> = 1..=60;

#[derive(Clone, Debug)]
pub struct GameConfig {
    pub game: GameSections,
    pub resources: ResourcesConfig,
    /// `[broker] heartbeat_interval_ms`, for the game's presence with node.
    pub heartbeat_interval: Duration,
    /// `[[dispatch.hotfix]]` of the same file, for `PlayerLoginRsp`'s version fields.
    pub hotfix: Vec<HotfixConfig>,
    pub plugins: PluginsConfig,
}

/// The `[game]` table.
///
/// Only `[game.tunnel]` has no default, since its `listen` has none.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameSections {
    /// Sent to the client in `PlayerDataNotify`.
    #[serde(default)]
    pub region_id: u32,
    /// Should the game skip worlds and saves, answer the login and echo every other packet?
    #[serde(default)]
    pub echo: bool,
    /// Does the operator accept that `echo` can route real players into a fake world?
    #[serde(default)]
    pub echo_i_know_this_breaks_players: bool,
    #[serde(default)]
    pub runtime: RuntimeConfig,
    pub tunnel: TunnelListenConfig,
    #[serde(default)]
    pub lua: VmLimits,
    #[serde(default)]
    pub world: WorldSection,
    #[serde(default)]
    pub combat: CombatSection,
    #[serde(default)]
    pub ability: AbilitySection,
    #[serde(default)]
    pub groups: GroupsSection,
    #[serde(default)]
    pub audit: AuditSection,
    #[serde(default)]
    pub daily: DailySection,
    #[serde(default)]
    pub dungeon: DungeonSection,
    #[serde(default)]
    pub quest: QuestSection,
    #[serde(default)]
    pub player: PlayerSection,
    #[serde(default)]
    pub craft: CraftSection,
    #[serde(default)]
    pub shop: ShopSection,
    #[serde(default)]
    pub gacha: GachaSection,
    #[serde(default)]
    pub activity: ActivitySection,
    #[serde(default)]
    pub gcg: GcgSection,
    #[serde(default)]
    pub home: HomeSection,
    #[serde(default)]
    pub coop: CoopSection,
    #[serde(default)]
    pub login_save: LoginSaveConfig,
    #[serde(default)]
    pub segment_crc: SegmentCrcSection,
    #[serde(default)]
    pub console: ConsoleConfig,
    #[serde(default)]
    pub mail: MailSection,
    #[serde(default)]
    pub debug: DebugSection,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct WorldSection {
    pub area_polygon_check: bool,
    pub check_unexpected_pos: bool,
    pub climate_meter: bool,
    pub keep_last_valid_across_console_tp: bool,
    pub station_train_state: bool,
    pub strict_point_scene: bool,
    pub strict_force_sync: bool,
    pub strict_projector_owner: bool,
    pub world_spawns: bool,
    pub speed_check: SpeedCheckSection,
    pub drop: DropSection,
    pub gather: GatherSection,
    pub boss: BossSection,
    pub interact_log: InteractLogSection,
}

/// Only `climate_meter` starts on.
impl Default for WorldSection {
    fn default() -> Self {
        Self {
            area_polygon_check: false,
            check_unexpected_pos: false,
            climate_meter: true,
            keep_last_valid_across_console_tp: false,
            station_train_state: false,
            strict_point_scene: false,
            strict_force_sync: false,
            strict_projector_owner: false,
            world_spawns: false,
            speed_check: SpeedCheckSection::default(),
            drop: DropSection::default(),
            gather: GatherSection::default(),
            boss: BossSection::default(),
            interact_log: InteractLogSection::default(),
        }
    }
}

/// World-dungeon's switches, and each one on makes the dungeon rules stricter.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DungeonSection {
    pub single_only_in_co_op: bool,
    pub forbid_restart: bool,
    pub refuse_unfinished_entry: bool,
}

/// Player-quest's switch, and on makes the quest rules stricter.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct QuestSection {
    pub strict_unsupported_cond: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SpeedCheckSection {
    pub enforce: bool,
    pub kick: bool,
}

/// How many pieces a drop splits into at most, and the default 30 is inferred.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DropSection {
    pub max_split_count: u32,
}

impl Default for DropSection {
    fn default() -> Self {
        Self { max_split_count: 30 }
    }
}

/// The respawn period of a gather row with no save type.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GatherSection {
    pub respawn_after_ms: u64,
    pub check_every_ms: u64,
}

impl Default for GatherSection {
    fn default() -> Self {
        Self {
            respawn_after_ms: 48 * 60 * 60 * 1000,
            check_every_ms: 60_000,
        }
    }
}

/// When a 40 resin world boss is back: on the spot once its blossom ends, else at a reload.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BossSection {
    pub respawn_after_ms: u64,
    pub reload_after_ms: u64,
}

impl Default for BossSection {
    fn default() -> Self {
        Self { respawn_after_ms: 8_000, reload_after_ms: 10_000 }
    }
}

/// The interact log throttle, and the defaults are guesses.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct InteractLogSection {
    pub interval_ms: u64,
    pub limit: u32,
    pub min_count: u32,
}

impl Default for InteractLogSection {
    fn default() -> Self {
        Self { interval_ms: 60_000, limit: 1, min_count: 1 }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CombatSection {
    pub check_hit_sender: bool,
    pub max_hit_damage: Option<f32>,
    pub recompute_damage: bool,
    pub abyss_kill_limbo_monster: bool,
    /// Monster and gadget server buffs, off by default.
    pub creature_buffs: bool,
}

impl Default for CombatSection {
    fn default() -> Self {
        Self {
            check_hit_sender: false,
            max_hit_damage: None,
            recompute_damage: false,
            abyss_kill_limbo_monster: true,
            creature_buffs: false,
        }
    }
}

/// A modifier id above `max_instanced_modifier_id` is an error, and 4294967295 lifts the bound.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AbilitySection {
    pub max_instanced_modifier_id: u32,
    pub use_server_override_map: bool,
}

impl Default for AbilitySection {
    fn default() -> Self {
        Self {
            max_instanced_modifier_id: 2000,
            use_server_override_map: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GroupsSection {
    pub unload_delay_ms: u64,
    pub max_unloads_per_pass: u32,
    pub pass_every_ms: u64,
    /// Stands in for a vision level name the server does not know, as no 7.2 row names one.
    pub half_remote_level: VisionLevelName,
    /// A group script no world fetched for this long is dropped.
    pub script_idle_ms: u64,
    /// How often idle group scripts are looked for.
    pub script_evict_every_ms: u64,
    /// `SceneNpcBorn` groups no block lists, notified at a guessed suite 1, off by default.
    pub unlisted_npc_born: bool,
    /// An open mp play also registers its born, reborn and reward groups.
    pub mp_play_head_groups: bool,
}

impl Default for GroupsSection {
    fn default() -> Self {
        Self {
            unload_delay_ms: 10_000,
            max_unloads_per_pass: 50,
            pass_every_ms: 1_000,
            half_remote_level: VisionLevelName::Normal,
            script_idle_ms: 300_000,
            script_evict_every_ms: 120_000,
            unlisted_npc_born: false,
            mp_play_head_groups: false,
        }
    }
}

impl GroupsSection {
    pub fn script_idle(&self) -> Duration {
        Duration::from_millis(self.script_idle_ms)
    }

    pub fn script_evict_every(&self) -> Duration {
        Duration::from_millis(self.script_evict_every_ms)
    }
}

/// A vision level by its script name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum VisionLevelName {
    #[serde(rename = "VISION_LEVEL_NORMAL")]
    Normal,
    #[serde(rename = "VISION_LEVEL_LITTLE_REMOTE")]
    LittleRemote,
    #[serde(rename = "VISION_LEVEL_REMOTE")]
    Remote,
    #[serde(rename = "VISION_LEVEL_SUPER")]
    Super,
    #[serde(rename = "VISION_LEVEL_NEARBY")]
    Nearby,
    #[serde(rename = "VISION_LEVEL_SUPER_NEARBY")]
    SuperNearby,
}

/// No `url` means the audit is off.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AuditSection {
    pub url: Option<String>,
    pub timeout_ms: u64,
    pub language: String,
    pub nickname_monthly_limit: u32,
    pub signature_monthly_limit: u32,
    pub auto_pass_hours: u32,
    /// The item rename callout's `queue_key`, empty by default.
    pub rename_queue_key: String,
}

impl Default for AuditSection {
    fn default() -> Self {
        Self {
            url: None,
            timeout_ms: 5_000,
            language: String::new(),
            nickname_monthly_limit: 5,
            signature_monthly_limit: 5,
            auto_pass_hours: 72,
            rename_queue_key: String::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DailySection {
    pub timezone: TimeZone,
}

/// The daily reset is at 4 am, so an unset zone is the host's.
impl Default for DailySection {
    fn default() -> Self {
        Self { timezone: TimeZone::host() }
    }
}

/// The segment CRC check reads its trees from `dir`, and unset is off.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SegmentCrcSection {
    pub dir: Option<PathBuf>,
}

/// Developer switches, all off by default, and none belongs on a public server.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DebugSection {
    pub auto_born: bool,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlayerSection {
    /// On keeps only `needStore` skills' cooldowns across a relog, off brings every one back.
    pub official_cooldown_restore: bool,
    pub bag: BagSection,
    pub teams: TeamsSection,
}

/// Four formal teams and 20 in all, the 7.x limit.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TeamsSection {
    pub default_teams: u32,
    pub max_teams: u32,
}

impl Default for TeamsSection {
    fn default() -> Self {
        Self { default_teams: 4, max_teams: 20 }
    }
}

/// An unset store keeps the pack's 7.2 constant, as the 7.2 pack has no Legendary Key limit.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BagSection {
    pub weapons: Option<BagLimit>,
    pub relics: Option<BagLimit>,
    pub material_kinds: Option<BagLimit>,
    pub furniture_kinds: Option<BagLimit>,
    pub legendary_key_limit: u32,
}

impl Default for BagSection {
    fn default() -> Self {
        Self {
            weapons: None,
            relics: None,
            material_kinds: None,
            furniture_kinds: None,
            legendary_key_limit: 3,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BagLimit {
    pub soft: u32,
    pub hard: u32,
}

/// `rotate_anchor = "2020-10-01T04:00:01+08:00"`.
///
/// Unset keeps each row's own begin time.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ShopSection {
    #[serde(deserialize_with = "rfc3339_millis")]
    pub rotate_anchor: Option<UnixMillis>,
    /// Client top-ups complete at once for free, and when off they are refused with 661.
    pub free_recharge: bool,
    /// The pack's battle pass seasons run while no calendar entry does.
    pub automatic_battle_pass: bool,
}

impl Default for ShopSection {
    fn default() -> Self {
        Self {
            rotate_anchor: None,
            free_recharge: true,
            automatic_battle_pass: true,
        }
    }
}

/// RFC 3339 with its offset, refusing an instant before 1970 as `UnixMillis` cannot hold it.
fn rfc3339_millis<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<UnixMillis>, D::Error> {
    let Some(text) = Option::<String>::deserialize(deserializer)? else {
        return Ok(None);
    };

    let anchor: jiff::Timestamp = text
        .parse()
        .map_err(|error| D::Error::custom(format!("rotate_anchor {text:?}: {error}")))?;
    let millis = u64::try_from(anchor.as_millisecond())
        .map_err(|_| D::Error::custom(format!("rotate_anchor {text:?} is before 1970")))?;

    Ok(Some(UnixMillis(millis)))
}

/// Feature-craft's limits.
///
/// A 0 cap refuses every Escoffier cook.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CraftSection {
    pub escoffier_weekly_cook_cap: u32,
}

impl Default for CraftSection {
    fn default() -> Self {
        Self { escoffier_weekly_cook_cap: 10 }
    }
}

/// Server-side gacha switches, all off by default.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GachaSection {
    /// Refuses a wish past its type's `GachaRestrictConfigData` daily limit with 1410.
    pub general_restrict: bool,
}

/// Feature-activity's switches.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ActivitySection {
    /// 7.2-client stand-in for plots behind pages the client lacks.
    #[serde(alias = "delivery_plot_stand_in")]
    pub retired_page_stand_in: bool,
    /// Bonus activities open only inside `Server/BonusActivitySchedule`.
    pub bonus_activity_windows: bool,
}

/// On: without it the 7.2 client leaves activity 5006 and other retired-page quests stalled.
impl Default for ActivitySection {
    fn default() -> Self {
        Self {
            retired_page_stand_in: true,
            bonus_activity_windows: false,
        }
    }
}

/// Empty means a refused match goes unpunished.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GcgSection {
    pub match_punish_secs: Vec<u64>,
}

/// `Default` ships the stock pool rows and no slot fallback.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HomeSection {
    /// Read only when the 7.2 client gives no `HomeWorldLeastShopExcelConfigData` rows.
    pub limited_shop_pools: Vec<LimitedShopPool>,
    /// Index is trust level - 1.
    pub furniture_make_slots_fallback: Option<Vec<u32>>,
    /// Leaving a room lands at the main house, not the exterior's born point, on by default.
    pub leave_room_at_main_house: bool,
}

impl Default for HomeSection {
    fn default() -> Self {
        let limited_shop_pools = DEFAULT_SHOP_POOLS
            .iter()
            .map(|&(level, pool_id, count)| LimitedShopPool { level, pool_id, count })
            .collect();
        Self {
            limited_shop_pools,
            furniture_make_slots_fallback: None,
            leave_room_at_main_house: true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitedShopPool {
    pub level: u32,
    pub pool_id: u32,
    pub count: u32,
}

/// The default `HomeWorldLeastShopExcelConfigData` rows: level, pool id, count.
const DEFAULT_SHOP_POOLS: [(u32, u32, u32); 30] = [
    (1, 1, 2),
    (1, 2, 2),
    (1, 3, 2),
    (2, 1, 2),
    (2, 2, 2),
    (2, 3, 2),
    (3, 1, 2),
    (3, 2, 2),
    (3, 3, 2),
    (4, 1, 2),
    (4, 2, 3),
    (4, 3, 2),
    (5, 1, 2),
    (5, 2, 3),
    (5, 3, 2),
    (6, 1, 2),
    (6, 2, 3),
    (6, 3, 2),
    (7, 1, 3),
    (7, 2, 3),
    (7, 3, 2),
    (8, 1, 3),
    (8, 2, 3),
    (8, 3, 2),
    (9, 1, 3),
    (9, 2, 3),
    (9, 3, 2),
    (10, 1, 3),
    (10, 2, 3),
    (10, 3, 2),
];

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CoopSection {
    pub applying_window_ms: u64,
    /// Past the 7.2 client's 10 s apply prompt, so the host client's own decline lands first.
    pub apply_ttl_ms: u64,
    pub enter_ttl_ms: u64,
    /// Refuses a run-out home apply, else the visitor stays on "Pending Approval", on by default.
    pub refuse_home_apply_run_out: bool,
    /// Refuses an apply the 7.2 client would drop after the agree, for a `banType` step.
    pub refuse_quest_banned_apply: bool,
}

impl Default for CoopSection {
    fn default() -> Self {
        Self {
            applying_window_ms: 10_000,
            apply_ttl_ms: 15_000,
            enter_ttl_ms: 60_000,
            refuse_home_apply_run_out: true,
            refuse_quest_banned_apply: false,
        }
    }
}

/// `[game.console]`.
///
/// `chat` and the contact fields need the `feature-social` feature.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ConsoleConfig {
    /// The Server friend that takes console commands in chat; off leaves no such friend.
    pub chat: bool,
    /// The stock binaries skip the stdin reader when false, and in a shell's background job.
    pub stdin: bool,
    pub contact_name: String,
    pub contact_avatar_id: u32,
    pub contact_name_card_id: u32,
    pub reply_timeout_ms: u64,
    /// The caller's language when it has no client: `en-US`, or a text map suffix such as `EN`.
    pub language: String,
    pub color: ConsoleColor,
}

/// `[game.console] color`: the line editor's replies and hints; `NO_COLOR` also turns it off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleColor {
    #[default]
    Auto,
    Never,
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            chat: false,
            stdin: true,
            contact_name: "Server".to_owned(),
            // The traveler's head icon.
            contact_avatar_id: 10000005,
            // The starting name card every player holds.
            contact_name_card_id: 210001,
            reply_timeout_ms: 10_000,
            language: "en-US".to_owned(),
            color: ConsoleColor::Auto,
        }
    }
}

impl ConsoleConfig {
    /// `None` for a name that is no 7.2 text map, which the config load refuses.
    pub fn lang(&self) -> Option<Lang> {
        let suffix = Lang::ALL
            .into_iter()
            .find(|lang| lang.suffix().eq_ignore_ascii_case(&self.language));

        suffix.or_else(|| Locale::from_tag(&self.language).map(Lang::from))
    }

    pub fn reply_timeout(&self) -> Duration {
        Duration::from_millis(self.reply_timeout_ms)
    }
}

/// `[game.mail]`, read into feature-mail's `MailSettings`.
#[derive(Clone, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MailSection {
    pub overflow_expire_days: u32,
    /// `None` keeps feature-mail's own overflow text.
    pub overflow: Option<MailTextSection>,
    /// `ActionReasonType` name to `MailExcelConfigData` id.
    pub overflow_by_reason: BTreeMap<String, u32>,
    pub first_login: Vec<FirstLoginMail>,
}

impl Default for MailSection {
    fn default() -> Self {
        Self {
            overflow_expire_days: 30,
            overflow: None,
            overflow_by_reason: BTreeMap::new(),
            first_login: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailTextSection {
    pub title: String,
    pub content: String,
    pub sender: String,
}

/// Exactly one of `text` and `template` (a `MailExcelConfigData` id).
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FirstLoginMail {
    pub text: Option<MailTextSection>,
    pub template: Option<u32>,
    #[serde(default)]
    pub items: Vec<MailItemLine>,
    pub expire_days: Option<u32>,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MailItemLine {
    pub item: u32,
    pub count: u32,
}

/// `[game.login_save]`: login, reconnect, ping and save timings.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LoginSaveConfig {
    pub login_timeout_ms: u64,
    pub login_req_timeout_ms: u64,
    /// How long a dropped session is kept for a reconnect.
    pub reconnect_grace_ms: u64,
    pub ping_timeout_ms: u64,
    /// A transfer whose save is not acknowledged by then closes with `TransferFailed`.
    pub transfer_timeout_ms: u64,
    /// Period of the player's housekeeping tick.
    pub check_interval_ms: u64,
    /// Period of the player's periodic save.
    pub save_interval_ms: u64,
    /// Period of the home's periodic save.
    pub home_save_interval_ms: u64,
    pub retry_base_ms: u64,
    pub retry_cap_ms: u64,
    pub save_drain_timeout_ms: u64,
    /// Ping anti-cheat checks, which only log and count.
    pub ping_checks: bool,
    /// The largest client timescale a ping may report.
    pub ping_timescale_limit: f32,
}

impl Default for LoginSaveConfig {
    fn default() -> Self {
        Self {
            login_timeout_ms: 30_000,
            login_req_timeout_ms: 10_000,
            reconnect_grace_ms: 120_000,
            ping_timeout_ms: 120_000,
            transfer_timeout_ms: 30_000,
            check_interval_ms: 1_000,
            save_interval_ms: 60_000,
            home_save_interval_ms: 300_000,
            retry_base_ms: 1_000,
            retry_cap_ms: 60_000,
            save_drain_timeout_ms: 60_000,
            ping_checks: false,
            ping_timescale_limit: TIMESCALE_LIMIT,
        }
    }
}

impl LoginSaveConfig {
    pub fn login_timeout(&self) -> Duration {
        Duration::from_millis(self.login_timeout_ms)
    }

    pub fn login_req_timeout(&self) -> Duration {
        Duration::from_millis(self.login_req_timeout_ms)
    }

    pub fn reconnect_grace(&self) -> Duration {
        Duration::from_millis(self.reconnect_grace_ms)
    }

    pub fn ping_timeout(&self) -> Duration {
        Duration::from_millis(self.ping_timeout_ms)
    }

    pub fn transfer_timeout(&self) -> Duration {
        Duration::from_millis(self.transfer_timeout_ms)
    }

    pub fn check_interval(&self) -> Duration {
        Duration::from_millis(self.check_interval_ms)
    }

    pub fn save_interval(&self) -> Duration {
        Duration::from_millis(self.save_interval_ms)
    }

    pub fn home_save_interval(&self) -> Duration {
        Duration::from_millis(self.home_save_interval_ms)
    }

    pub fn backoff(&self) -> Backoff {
        Backoff {
            base: Duration::from_millis(self.retry_base_ms),
            cap: Duration::from_millis(self.retry_cap_ms),
        }
    }

    pub fn save_drain_timeout(&self) -> Duration {
        Duration::from_millis(self.save_drain_timeout_ms)
    }
}

/// Reads `[game]` (which needs `[game.tunnel]`) and `[resources]`, checking the runtime's limits.
pub fn load_config(doc: &ConfigDoc) -> Result<GameConfig, ConfigError> {
    let game: GameSections = doc.section("game")?;
    check_runtime(&game.runtime)?;
    check_login_save(&game.login_save)?;
    check_combat(&game.combat)?;
    check_lua(&game.lua)?;
    check_groups(&game.groups)?;
    check_audit(&game.audit)?;
    check_console(&game.console)?;
    check_mail(&game.mail)?;
    check_teams(game.player.teams)?;

    let resources = doc.section("resources")?;
    let broker: BrokerConfig = doc.section("broker")?;

    Ok(GameConfig {
        game,
        resources,
        heartbeat_interval: Duration::from_millis(broker.heartbeat_interval_ms),
        hotfix: read_hotfix(doc)?,
        plugins: doc.section_or_default("plugins")?,
    })
}

fn check_runtime(runtime: &RuntimeConfig) -> Result<(), ConfigError> {
    if !TICK_HZ_RANGE.contains(&runtime.tick_hz) {
        return Err(invalid_runtime(
            "tick_hz",
            format!("{} is outside 1..=60", runtime.tick_hz),
        ));
    }

    let at_least_one = [
        ("inbox_capacity", runtime.inbox_capacity as u64),
        ("idle_unload_ms", runtime.idle_unload_ms),
        ("home_idle_unload_ms", runtime.home_idle_unload_ms),
        ("panic_limit", u64::from(runtime.panic_limit)),
        ("panic_window_ms", runtime.panic_window_ms),
        ("max_signals", u64::from(runtime.max_signals)),
        ("max_rounds", u64::from(runtime.max_rounds)),
    ];
    if let Some((key, _)) = at_least_one.into_iter().find(|&(_, value)| value == 0) {
        return Err(invalid_runtime(key, "must be at least 1".into()));
    }

    if runtime.inbox_capacity > Semaphore::MAX_PERMITS {
        let detail = format!(
            "{} is above {}",
            runtime.inbox_capacity,
            Semaphore::MAX_PERMITS
        );
        return Err(invalid_runtime("inbox_capacity", detail));
    }

    Ok(())
}

fn check_login_save(login_save: &LoginSaveConfig) -> Result<(), ConfigError> {
    let positive = [
        ("check_interval_ms", login_save.check_interval_ms),
        ("home_save_interval_ms", login_save.home_save_interval_ms),
        ("retry_base_ms", login_save.retry_base_ms),
    ];
    if let Some((key, _)) = positive.into_iter().find(|&(_, value)| value == 0) {
        return Err(ConfigError::Invalid {
            path: "game.login_save".into(),
            key,
            detail: "must be at least 1".into(),
        });
    }

    let limit = login_save.ping_timescale_limit;
    if !(limit.is_finite() && limit > 0.0) {
        return Err(ConfigError::Invalid {
            path: "game.login_save".into(),
            key: "ping_timescale_limit",
            detail: format!("{limit} is not a positive number"),
        });
    }

    Ok(())
}

fn read_hotfix(doc: &ConfigDoc) -> Result<Vec<HotfixConfig>, ConfigError> {
    let hotfix = match doc.section("dispatch.hotfix") {
        Err(ConfigError::MissingSection(_)) => Vec::new(),
        read => read?,
    };
    check_hotfix(&hotfix).map_err(|detail| ConfigError::Invalid {
        path: "dispatch".into(),
        key: "hotfix",
        detail,
    })?;

    Ok(hotfix)
}

fn check_combat(section: &CombatSection) -> Result<(), ConfigError> {
    match section.max_hit_damage {
        Some(limit) if !(limit.is_finite() && limit > 0.0) => Err(ConfigError::Invalid {
            path: "game.combat".into(),
            key: "max_hit_damage",
            detail: format!("{limit} is not a positive number"),
        }),
        _ => Ok(()),
    }
}

/// mlua reads a zero memory limit as none, and zero instructions fails every call.
fn check_lua(limits: &VmLimits) -> Result<(), ConfigError> {
    let at_least_one = [
        ("memory_bytes", limits.memory_bytes as u64),
        ("instructions_per_call", limits.instructions_per_call),
    ];
    match at_least_one.into_iter().find(|&(_, value)| value == 0) {
        Some((key, _)) => Err(ConfigError::Invalid {
            path: "game.lua".into(),
            key,
            detail: "must be at least 1".into(),
        }),
        None => Ok(()),
    }
}

/// `tokio::time::interval` panics on a zero period.
fn check_groups(section: &GroupsSection) -> Result<(), ConfigError> {
    if section.script_evict_every_ms == 0 {
        return Err(ConfigError::Invalid {
            path: "game.groups".into(),
            key: "script_evict_every_ms",
            detail: "must be at least 1".into(),
        });
    }
    Ok(())
}

/// An `http` or `https` url and a timeout above zero.
fn check_audit(section: &AuditSection) -> Result<(), ConfigError> {
    let invalid = |key, detail| ConfigError::Invalid { path: "game.audit".into(), key, detail };
    if section.timeout_ms == 0 {
        return Err(invalid("timeout_ms", "must be at least 1".into()));
    }

    let Some(url) = &section.url else {
        return Ok(());
    };

    match reqwest::Url::parse(url) {
        Ok(parsed) if matches!(parsed.scheme(), "http" | "https") => Ok(()),
        Ok(parsed) => Err(invalid(
            "url",
            format!("scheme {} is not http or https", parsed.scheme()),
        )),
        Err(error) => Err(invalid("url", format!("not a url: {error}"))),
    }
}

fn check_console(section: &ConsoleConfig) -> Result<(), ConfigError> {
    let invalid = |key, detail| ConfigError::Invalid { path: "game.console".into(), key, detail };
    if section.lang().is_none() {
        let detail = format!("{} is not a client language", section.language);
        return Err(invalid("language", detail));
    }

    if section.reply_timeout_ms == 0 {
        return Err(invalid("reply_timeout_ms", "must be at least 1".into()));
    }

    Ok(())
}

fn check_teams(section: TeamsSection) -> Result<(), ConfigError> {
    let invalid =
        |key, detail| ConfigError::Invalid { path: "game.player.teams".into(), key, detail };

    // Saves keep the born presets, so the formal team count cannot move.
    if section.default_teams != 4 {
        let detail = "formal teams are fixed at 4".into();
        return Err(invalid("default_teams", detail));
    }

    if section.max_teams < section.default_teams {
        let detail = format!("{} is below default_teams", section.max_teams);
        return Err(invalid("max_teams", detail));
    }

    Ok(())
}

fn check_mail(section: &MailSection) -> Result<(), ConfigError> {
    let invalid = |key, detail| ConfigError::Invalid { path: "game.mail".into(), key, detail };
    if let Some(name) = section
        .overflow_by_reason
        .keys()
        .find(|name| crate::multi::mail::reason_named(name).is_none())
    {
        let detail = format!("{name} is not an ActionReasonType name");
        return Err(invalid("overflow_by_reason", detail));
    }

    if let Some(text) = &section.overflow {
        check_mail_text(text).map_err(|detail| invalid("overflow", detail))?;
    }

    for (index, mail) in section.first_login.iter().enumerate() {
        if let Some(text) = &mail.text {
            let detail = |detail| format!("entry {index}: {detail}");
            check_mail_text(text).map_err(|error| invalid("first_login", detail(error)))?;
        }

        if mail.text.is_some() == mail.template.is_some() {
            let detail = format!("entry {index} needs exactly one of text and template");
            return Err(invalid("first_login", detail));
        }

        if mail.items.len() > MAX_ATTACHMENTS {
            let detail = format!("entry {index} carries {} items, over 50", mail.items.len());
            return Err(invalid("first_login", detail));
        }
    }

    Ok(())
}

/// Multi refuses a longer mail, which would drop or park every one sent with this text.
fn check_mail_text(text: &MailTextSection) -> Result<(), String> {
    let limits = [
        ("title", &text.title, MAIL_TITLE_MAX_BYTES),
        ("content", &text.content, MAIL_CONTENT_MAX_BYTES),
        ("sender", &text.sender, MAIL_SENDER_MAX_BYTES),
    ];
    for (name, value, max) in limits {
        if value.len() > max {
            return Err(format!("{name} is {} bytes, over {max}", value.len()));
        }
    }

    Ok(())
}

fn invalid_runtime(key: &'static str, detail: String) -> ConfigError {
    ConfigError::Invalid { path: "game.runtime".into(), key, detail }
}

#[cfg(test)]
mod tests {
    use open_shen_world_group::world_boss::WorldBossConfig;

    use super::*;

    const TUNNEL: &str = "[game.tunnel]\nlisten = \"mem\"\n[resources]\npath = \"pack\"\n\
                          [broker]\nkind = \"in_process\"\n";

    fn load(extra: &str) -> Result<GameConfig, ConfigError> {
        let doc = ConfigDoc::from_parts(&format!("{TUNNEL}{extra}"), []).unwrap();
        load_config(&doc)
    }

    #[test]
    fn a_game_table_with_only_the_tunnel_loads_every_section_default() {
        let config = load("").unwrap();
        let game = &config.game;

        assert_eq!(game.runtime.tick_hz, 10);
        assert_eq!(game.tunnel.listen, "mem");
        assert!(!game.world.area_polygon_check && !game.world.world_spawns);
        assert!(!game.world.keep_last_valid_across_console_tp);
        assert!(!game.world.speed_check.enforce && !game.world.speed_check.kick);
        assert!(!game.dungeon.refuse_unfinished_entry);
        assert_eq!(game.world.drop.max_split_count, 30);
        assert!(!game.combat.check_hit_sender && !game.combat.recompute_damage);
        assert_eq!(game.combat.max_hit_damage, None);
        assert!(game.combat.abyss_kill_limbo_monster);
        assert!(!game.combat.creature_buffs);
        assert_eq!(game.ability.max_instanced_modifier_id, 2000);
        assert!(!game.ability.use_server_override_map);
        assert_eq!(game.groups.unload_delay_ms, 10_000);
        assert_eq!(game.groups.max_unloads_per_pass, 50);
        assert_eq!(game.groups.pass_every_ms, 1_000);
        assert_eq!(game.groups.script_idle(), Duration::from_secs(300));
        assert_eq!(game.groups.script_evict_every(), Duration::from_secs(120));
        assert_eq!(game.audit.url, None);
        assert_eq!(game.audit.timeout_ms, 5_000);
        assert_eq!(game.audit.nickname_monthly_limit, 5);
        assert_eq!(game.audit.signature_monthly_limit, 5);
        assert_eq!(game.audit.auto_pass_hours, 72);
        assert_eq!(game.audit.rename_queue_key, "");
        assert_eq!(game.daily.timezone, TimeZone::host());
        assert_eq!(game.player.bag.weapons, None);
        assert_eq!(game.player.bag.legendary_key_limit, 3);
        assert!(!game.player.official_cooldown_restore);
        assert_eq!(game.region_id, 0);
        assert_eq!(game.shop.rotate_anchor, None);
        assert!(game.gcg.match_punish_secs.is_empty());
        assert!(!game.gacha.general_restrict);
        assert!(!game.quest.strict_unsupported_cond);
        assert!(!game.world.strict_projector_owner);
        assert!(!game.world.station_train_state);
        assert!(game.activity.retired_page_stand_in);
        assert_eq!(game.home.furniture_make_slots_fallback, None);
        assert!(game.home.leave_room_at_main_house);
        assert_eq!(config.resources.path, std::path::Path::new("pack"));
    }

    #[test]
    fn bonus_activity_windows_are_off_by_default_and_on_by_their_key() {
        let on = load("[game.activity]\nbonus_activity_windows = true\n").unwrap();

        assert!(!ActivitySection::default().bonus_activity_windows);
        assert!(on.game.activity.bonus_activity_windows);
    }

    #[test]
    fn the_retired_page_stand_in_is_switched_off_by_its_key_or_the_old_delivery_one() {
        for key in ["retired_page_stand_in", "delivery_plot_stand_in"] {
            let section = format!("[game.activity]\n{key} = false\n");
            let activity = load(&section).unwrap().game.activity;
            assert!(!activity.retired_page_stand_in, "{key}");
        }

        assert!(load("[game.activity]\nunknown = true\n").is_err());
    }

    #[test]
    fn idle_group_script_eviction_reads_its_two_keys_and_refuses_a_zero_period() {
        let section = "[game.groups]\nscript_idle_ms = 1000\nscript_evict_every_ms = 500\n";
        let groups = load(section).unwrap().game.groups;
        let zero = load("[game.groups]\nscript_evict_every_ms = 0\n");

        assert_eq!(groups.script_idle(), Duration::from_secs(1));
        assert_eq!(groups.script_evict_every(), Duration::from_millis(500));
        assert!(load("[game.groups]\nscript_idle_ms = 0\n").is_ok());
        assert!(zero.is_err());
    }

    #[test]
    fn the_console_section_defaults_and_reads_its_language() {
        let console = load("").unwrap().game.console;
        let chinese =
            load("[game.console]\nlanguage = \"chs\"\nstdin = false\ncolor = \"never\"\n").unwrap();

        assert!(!console.chat && console.stdin);
        assert_eq!(console.contact_name, "Server");
        assert_eq!(console.contact_avatar_id, 10000005);
        assert_eq!(console.contact_name_card_id, 210001);
        assert_eq!(console.reply_timeout(), Duration::from_secs(10));
        assert_eq!(console.lang(), Some(Lang::En));
        assert_eq!(chinese.game.console.lang(), Some(Lang::Chs));
        assert!(!chinese.game.console.stdin);
        assert_eq!(console.color, ConsoleColor::Auto);
        assert_eq!(chinese.game.console.color, ConsoleColor::Never);
    }

    #[test]
    fn the_console_language_is_an_en_us_tag_by_default_and_reads_any_client_language_tag() {
        let console = load("").unwrap().game.console;
        let japanese = load("[game.console]\nlanguage = \"ja-JP\"\n").unwrap();
        let taiwanese = load("[game.console]\nlanguage = \"zh_tw\"\n").unwrap();

        assert_eq!(console.language, "en-US");
        assert_eq!(japanese.game.console.lang(), Some(Lang::Jp));
        assert_eq!(taiwanese.game.console.lang(), Some(Lang::Cht));
        assert!(load("[game.console]\nlanguage = \"pt-BR\"\n").is_err());
    }

    #[test]
    fn an_unknown_console_language_or_color_or_a_zero_reply_timeout_is_a_config_error() {
        for section in [
            "language = \"Klingon\"",
            "reply_timeout_ms = 0",
            "color = \"always\"",
        ] {
            let loaded = load(&format!("[game.console]\n{section}\n"));
            assert!(loaded.is_err(), "{section}");
        }
    }

    #[test]
    fn the_game_reads_the_dispatch_hotfix_entries_of_the_shared_file() {
        assert!(load("").unwrap().hotfix.is_empty());
        let dispatch_only = load("[dispatch]\npublic_url = \"x\"\n").unwrap();
        assert!(dispatch_only.hotfix.is_empty());

        let entry = "[[dispatch.hotfix]]\nversion = \"OSRELWin7.2.0\"\nclient_data_version = 5\n\
                     [dispatch.hotfix.res_version_config]\nversion = 6\n";
        let hotfix = load(entry).unwrap().hotfix;
        assert_eq!(hotfix.len(), 1);
        assert_eq!(hotfix[0].version, "OSRELWin7.2.0");
        assert_eq!(hotfix[0].client_data_version, 5);
        assert_eq!(hotfix[0].res_version_config.as_ref().unwrap().version, 6);

        let typo = load("[[dispatch.hotfix]]\nversion = \"OSRELWin7.2.0\"\nclient_md5 = \"\"\n");
        assert!(typo.is_err());
    }

    #[test]
    fn the_game_refuses_an_empty_or_duplicate_hotfix_version() {
        assert!(load("[[dispatch.hotfix]]\nversion = \"\"\n").is_err());
        let entry = "[[dispatch.hotfix]]\nversion = \"OSRELWin7.2.0\"\n";
        assert!(load(&entry.repeat(2)).is_err());
    }

    #[test]
    fn a_missing_tunnel_section_is_a_config_error() {
        let text = "[game.runtime]\ntick_hz = 10\n[resources]\npath = \"pack\"\n";
        let doc = ConfigDoc::from_parts(text, []).unwrap();
        let error = load_config(&doc).unwrap_err();
        assert!(error.to_string().contains("tunnel"), "{error}");
    }

    #[test]
    fn a_tick_rate_of_zero_is_a_config_error() {
        let error = load("[game.runtime]\ntick_hz = 0\n").unwrap_err();
        assert!(
            matches!(error, ConfigError::Invalid { key: "tick_hz", .. }),
            "{error}"
        );
        assert!(load("[game.runtime]\ntick_hz = 61\n").is_err());
        assert!(load("[game.runtime]\ntick_hz = 60\n").is_ok());
    }

    #[test]
    fn a_hit_damage_cap_that_is_not_a_positive_number_is_a_config_error() {
        for bad in ["0.0", "-1.0", "nan", "inf"] {
            let error = load(&format!("[game.combat]\nmax_hit_damage = {bad}\n")).unwrap_err();
            assert!(
                matches!(error, ConfigError::Invalid { key: "max_hit_damage", .. }),
                "{bad}: {error}"
            );
        }
        assert!(load("[game.combat]\nmax_hit_damage = 5000.0\n").is_ok());
    }

    #[test]
    fn an_inbox_capacity_of_zero_is_a_config_error() {
        let error = load("[game.runtime]\ninbox_capacity = 0\n").unwrap_err();
        assert!(
            matches!(error, ConfigError::Invalid { key: "inbox_capacity", .. }),
            "{error}"
        );
    }

    #[test]
    fn an_inbox_capacity_above_the_channel_limit_is_a_config_error() {
        let text = format!("[game.runtime]\ninbox_capacity = {}\n", i64::MAX);
        let error = load(&text).unwrap_err();
        assert!(
            matches!(error, ConfigError::Invalid { key: "inbox_capacity", .. }),
            "{error}"
        );
    }

    #[test]
    fn a_zero_unload_delay_panic_limit_or_settle_limit_is_a_config_error() {
        let keys = [
            "idle_unload_ms",
            "home_idle_unload_ms",
            "panic_limit",
            "panic_window_ms",
            "max_signals",
            "max_rounds",
        ];
        for key in keys {
            let error = load(&format!("[game.runtime]\n{key} = 0\n")).unwrap_err();
            assert!(
                matches!(error, ConfigError::Invalid { key: found, .. } if found == key),
                "{error}"
            );
        }
    }

    #[test]
    fn an_audit_url_without_an_http_scheme_is_a_config_error() {
        for url in ["audit.local/check", "", "ftp://audit.local/check"] {
            let error = load(&format!("[game.audit]\nurl = \"{url}\"\n")).unwrap_err();
            assert!(
                matches!(error, ConfigError::Invalid { key: "url", .. }),
                "{url}: {error}"
            );
        }

        for url in ["http://audit.local/check", "https://audit.local/check"] {
            assert!(load(&format!("[game.audit]\nurl = \"{url}\"\n")).is_ok());
        }
    }

    #[test]
    fn a_zero_audit_timeout_is_a_config_error() {
        let error = load("[game.audit]\ntimeout_ms = 0\n").unwrap_err();
        assert!(
            matches!(error, ConfigError::Invalid { key: "timeout_ms", .. }),
            "{error}"
        );
    }

    #[test]
    fn the_daily_time_zone_reads_an_iana_name_and_refuses_an_unknown_one() {
        let new_york = load("[game.daily]\ntimezone = \"America/New_York\"\n").unwrap();
        assert_eq!(
            new_york.game.daily.timezone,
            "America/New_York".parse().unwrap()
        );

        let error = load("[game.daily]\ntimezone = \"Mars/Olympus_Mons\"\n").unwrap_err();
        assert!(error.to_string().contains("Mars/Olympus_Mons"), "{error}");
    }

    #[test]
    fn a_shop_rotate_anchor_reads_as_unix_millis() {
        let shop = "[game.shop]\nrotate_anchor = \"2020-10-01T04:00:01+08:00\"\n";
        let config = load(shop).unwrap();

        assert_eq!(
            config.game.shop.rotate_anchor,
            Some(UnixMillis(1_601_496_001_000))
        );
    }

    #[test]
    fn a_rotate_anchor_that_is_not_rfc_3339_or_before_1970_is_refused() {
        for anchor in ["2020-10-01 04:00:01", "1969-12-31T23:59:59Z"] {
            let shop = format!("[game.shop]\nrotate_anchor = \"{anchor}\"\n");
            let error = load(&shop).unwrap_err();
            assert!(error.to_string().contains("rotate_anchor"), "{error}");
        }
    }

    #[test]
    fn an_unknown_game_section_is_rejected() {
        let error = load("[game.weather]\nrain = true\n").unwrap_err();
        assert!(error.to_string().contains("weather"), "{error}");
    }

    #[test]
    fn the_lua_section_defaults_to_64_mib_and_five_million_instructions() {
        let lua = load("").unwrap().game.lua;
        assert_eq!(lua.memory_bytes, 64 << 20);
        assert_eq!(lua.instructions_per_call, 5_000_000);
    }

    #[test]
    fn a_zero_lua_memory_or_instruction_limit_is_a_config_error() {
        for key in ["memory_bytes", "instructions_per_call"] {
            let error = load(&format!("[game.lua]\n{key} = 0\n")).unwrap_err();
            assert!(
                matches!(&error, ConfigError::Invalid { path, key: found, .. }
                    if path == "game.lua" && *found == key),
                "{error}"
            );
        }
        assert!(load("[game.lua]\nmemory_bytes = 1\ninstructions_per_call = 1\n").is_ok());
    }

    #[test]
    fn the_interact_log_defaults_to_one_line_per_minute() {
        let log = load("").unwrap().game.world.interact_log;
        assert_eq!((log.interval_ms, log.limit, log.min_count), (60_000, 1, 1));
        let log = load("[game.world.interact_log]\nlimit = 3\n")
            .unwrap()
            .game
            .world
            .interact_log;
        assert_eq!((log.interval_ms, log.limit), (60_000, 3));
    }

    #[test]
    fn a_world_boss_defaults_to_the_same_delays_as_the_group_crate() {
        let boss = load("").unwrap().game.world.boss;
        let config = WorldBossConfig::default();

        assert_eq!(
            Duration::from_millis(boss.respawn_after_ms),
            config.respawn_after
        );
        assert_eq!(
            Duration::from_millis(boss.reload_after_ms),
            config.reload_after
        );
    }

    #[test]
    fn gather_points_default_to_a_48_hour_respawn_checked_every_minute() {
        let gather = load("").unwrap().game.world.gather;
        assert_eq!(gather.respawn_after_ms, 48 * 3_600_000);
        assert_eq!(gather.check_every_ms, 60_000);
        let gather = load(
            "[game.world.gather]
check_every_ms = 5000
",
        )
        .unwrap()
        .game
        .world
        .gather;
        assert_eq!(
            (gather.respawn_after_ms, gather.check_every_ms),
            (48 * 3_600_000, 5_000)
        );
    }

    #[test]
    fn the_escoffier_weekly_cook_cap_defaults_to_ten() {
        assert_eq!(load("").unwrap().game.craft.escoffier_weekly_cook_cap, 10);
        let capped = load("[game.craft]\nescoffier_weekly_cook_cap = 7\n").unwrap();
        assert_eq!(capped.game.craft.escoffier_weekly_cook_cap, 7);
    }

    #[test]
    fn free_recharge_defaults_to_true() {
        assert!(load("").unwrap().game.shop.free_recharge);
        let off = load("[game.shop]\nfree_recharge = false\n").unwrap();
        assert!(!off.game.shop.free_recharge);
    }

    #[test]
    fn the_battle_pass_runs_by_itself_unless_switched_off() {
        assert!(load("").unwrap().game.shop.automatic_battle_pass);
        let off = load("[game.shop]\nautomatic_battle_pass = false\n").unwrap();
        assert!(!off.game.shop.automatic_battle_pass);
    }

    #[test]
    fn half_remote_level_reads_a_vision_level_script_name() {
        let groups = load("").unwrap().game.groups;
        assert_eq!(groups.half_remote_level, VisionLevelName::Normal);
        let groups = load("[game.groups]\nhalf_remote_level = \"VISION_LEVEL_LITTLE_REMOTE\"\n")
            .unwrap()
            .game
            .groups;
        assert_eq!(groups.half_remote_level, VisionLevelName::LittleRemote);
        assert!(load("[game.groups]\nhalf_remote_level = \"Normal\"\n").is_err());
    }

    #[test]
    fn unlisted_npc_born_groups_stay_off_unless_switched_on() {
        assert!(!load("").unwrap().game.groups.unlisted_npc_born);
        let on = load("[game.groups]\nunlisted_npc_born = true\n").unwrap();
        assert!(on.game.groups.unlisted_npc_born);
    }

    #[test]
    fn the_home_pools_default_to_the_stock_rows() {
        let pools = load("").unwrap().game.home.limited_shop_pools;
        assert_eq!(pools.len(), 30);
        let level_four = LimitedShopPool { level: 4, pool_id: 2, count: 3 };
        assert!(pools.contains(&level_four));
    }

    #[test]
    fn the_coop_section_defaults_to_the_stock_windows_with_the_run_out_refusal_on() {
        let coop = load("").unwrap().game.coop;
        assert_eq!(coop.applying_window_ms, 10_000);
        assert_eq!(coop.apply_ttl_ms, 15_000);
        assert_eq!(coop.enter_ttl_ms, 60_000);
        assert!(coop.refuse_home_apply_run_out);
        assert!(!coop.refuse_quest_banned_apply);
        let coop = load("[game.coop]\napply_ttl_ms = 30000\n")
            .unwrap()
            .game
            .coop;
        assert_eq!((coop.apply_ttl_ms, coop.enter_ttl_ms), (30_000, 60_000));
    }

    #[test]
    fn the_team_section_defaults_to_four_presets_of_twenty_teams() {
        let teams = load("").unwrap().game.player.teams;
        assert_eq!((teams.default_teams, teams.max_teams), (4, 20));
        let teams = load("[game.player.teams]\nmax_teams = 10\n")
            .unwrap()
            .game
            .player
            .teams;
        assert_eq!((teams.default_teams, teams.max_teams), (4, 10));
    }

    #[test]
    fn the_team_section_refuses_other_than_four_formal_teams_and_fewer_teams_than_formal() {
        let refused = |extra: &str| match load(extra) {
            Err(ConfigError::Invalid { path, key, .. }) => (path, key),
            other => panic!("expected an invalid team section, got {other:?}"),
        };

        for formal in [0, 3, 5] {
            let odd = refused(&format!("[game.player.teams]\ndefault_teams = {formal}\n"));
            assert_eq!(odd, ("game.player.teams".into(), "default_teams"));
        }

        let short = refused("[game.player.teams]\nmax_teams = 3\n");
        assert_eq!(short, ("game.player.teams".into(), "max_teams"));
        assert!(load("[game.player.teams]\ndefault_teams = 4\nmax_teams = 4\n").is_ok());
    }

    #[test]
    fn the_stock_mail_section_sends_no_first_login_mails() {
        let mail = load("[game.mail]\n").unwrap().game.mail;
        assert!(mail.first_login.is_empty());
        assert!(mail.overflow.is_none() && mail.overflow_by_reason.is_empty());
        assert_eq!(mail.overflow_expire_days, 30);
    }

    #[test]
    fn the_mail_section_reads_first_login_mails_and_overflow_templates() {
        let mail = load(
            "[game.mail]\noverflow_by_reason = { GACHA = 1001 }\n\
             [[game.mail.first_login]]\ntext = { title = \"Hi\", content = \"\", sender = \"P\" }\n\
             items = [{ item = 201, count = 1600 }]\n\
             [[game.mail.first_login]]\ntemplate = 1002\n",
        )
        .unwrap()
        .game
        .mail;
        assert_eq!(mail.overflow_by_reason["GACHA"], 1001);
        assert_eq!(mail.first_login.len(), 2);
        assert_eq!(mail.first_login[0].items[0].count, 1600);
        assert_eq!(mail.first_login[1].template, Some(1002));
    }

    #[test]
    fn the_mail_section_refuses_an_unknown_reason_or_a_mail_without_one_content() {
        assert!(load("[game.mail]\noverflow_by_reason = { NOT_A_REASON = 1 }\n").is_err());
        assert!(load("[[game.mail.first_login]]\nitems = []\n").is_err());
        let both = "[[game.mail.first_login]]\ntemplate = 1\n\
                    text = { title = \"\", content = \"\", sender = \"\" }\n";
        assert!(load(both).is_err());
        let items: Vec<String> = (1..=51)
            .map(|id| format!("{{ item = {id}, count = 1 }}"))
            .collect();
        let many = format!(
            "[[game.mail.first_login]]\ntemplate = 1\nitems = [{}]\n",
            items.join(", ")
        );
        assert!(load(&many).is_err());
    }

    #[test]
    fn the_mail_section_refuses_text_over_the_limits_multi_enforces() {
        let text = |title: usize, content: usize, sender: usize| {
            let (title, content, sender) =
                ("t".repeat(title), "c".repeat(content), "s".repeat(sender));
            format!("{{ title = \"{title}\", content = \"{content}\", sender = \"{sender}\" }}")
        };

        let overflow = |text: String| format!("[game.mail]\noverflow = {text}\n");
        let first_login = |text: String| format!("[[game.mail.first_login]]\ntext = {text}\n");

        assert!(load(&overflow(text(300, 3000, 60))).is_ok());
        assert!(load(&first_login(text(300, 3000, 60))).is_ok());
        assert!(load(&overflow(text(301, 1, 1))).is_err());
        assert!(load(&first_login(text(1, 3001, 1))).is_err());
        assert!(load(&first_login(text(1, 1, 61))).is_err());
    }

    #[test]
    fn login_save_defaults_hold_the_stock_values() {
        let config = load("").unwrap();
        let login_save = config.game.login_save;
        assert_eq!(login_save.reconnect_grace(), Duration::from_secs(120));
        assert_eq!(login_save.ping_timeout(), Duration::from_secs(120));
        assert_eq!(login_save.transfer_timeout(), Duration::from_secs(30));
        assert_eq!(login_save.check_interval(), Duration::from_secs(1));
        assert_eq!(login_save.save_interval(), Duration::from_secs(60));
        assert_eq!(login_save.save_drain_timeout(), Duration::from_secs(60));
        assert_eq!(login_save.ping_timescale_limit, 2.0);
        assert_eq!(config.heartbeat_interval, Duration::from_secs(5));
    }

    #[test]
    fn a_timescale_limit_that_is_not_a_positive_number_is_refused() {
        for limit in ["0.0", "-1.0", "nan", "inf"] {
            let text = format!("[game.login_save]\nping_timescale_limit = {limit}\n");
            let error = load(&text).unwrap_err();
            assert!(
                error.to_string().contains("ping_timescale_limit"),
                "{error}"
            );
        }

        let config = load("[game.login_save]\nping_timescale_limit = 3.5\n").unwrap();
        assert_eq!(config.game.login_save.ping_timescale_limit, 3.5);
    }

    #[test]
    fn save_drain_timeout_replaces_the_old_shutdown_timeout_key() {
        let config = load("[game.login_save]\nsave_drain_timeout_ms = 5000\n").unwrap();
        assert_eq!(config.game.login_save.save_drain_timeout_ms, 5000);
        assert!(load("[game.login_save]\nshutdown_timeout_ms = 5000\n").is_err());
    }

    #[test]
    fn the_home_saves_every_five_minutes_unless_configured() {
        let default = load("").unwrap().game.login_save;
        let set = load("[game.login_save]\nhome_save_interval_ms = 1000\n").unwrap();
        let error = load("[game.login_save]\nhome_save_interval_ms = 0\n").unwrap_err();

        assert_eq!(default.home_save_interval(), Duration::from_secs(300));
        assert_eq!(
            set.game.login_save.home_save_interval(),
            Duration::from_secs(1)
        );
        assert!(
            error.to_string().contains("home_save_interval_ms"),
            "{error}"
        );
    }

    #[test]
    fn a_zero_check_interval_is_refused() {
        let error = load("[game.login_save]\ncheck_interval_ms = 0\n").unwrap_err();
        assert!(error.to_string().contains("check_interval_ms"), "{error}");
    }

    #[test]
    fn the_heartbeat_interval_is_read_from_the_broker_section() {
        let config = load("heartbeat_interval_ms = 750\n").unwrap();
        assert_eq!(config.heartbeat_interval, Duration::from_millis(750));
    }

    #[test]
    fn a_bag_override_replaces_only_its_own_store() {
        let bag = load("[game.player.bag]\nweapons = { soft = 1, hard = 2 }\n")
            .unwrap()
            .game
            .player
            .bag;
        assert_eq!(bag.weapons, Some(BagLimit { soft: 1, hard: 2 }));
        assert_eq!(bag.relics, None);
        assert_eq!(bag.legendary_key_limit, 3);
    }

    #[test]
    fn the_region_id_and_the_legendary_key_limit_are_read_from_the_game_table() {
        let game = load("[game]\nregion_id = 9\n[game.player.bag]\nlegendary_key_limit = 5\n")
            .unwrap()
            .game;
        assert_eq!(game.region_id, 9);
        assert_eq!(game.player.bag.legendary_key_limit, 5);
    }
}
