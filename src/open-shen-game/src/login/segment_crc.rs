//! The official segment CRC check: tree roots at login, each mismatch asked again by halves.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::{fs, io};

use open_shen_ecs::prelude::{Component, Entity, HandlerCtx, Outbox, Recipient, Resource, World};
use open_shen_proto::game::{
    CheckSegmentCRCNotify, CheckSegmentCRCReq, SegmentCRCInfo, SegmentInfo,
};
use open_shen_types::Uid;
use tracing::{debug, warn};

use crate::runtime::throttle;

/// The official `segment_crc_max_interact_count` default.
const MAX_INTERACT_COUNT: u32 = 20;
/// Official stops halving once its notify holds more segments than this.
const MAX_NOTIFY_SEGMENTS: usize = 99;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Segment {
    offset: u32,
    size: u32,
}

#[derive(Debug)]
struct Node {
    crc: String,
    halves: Option<[Segment; 2]>,
}

/// One module's tree; `parse` builds only a full tree of distinct halving segments.
#[derive(Debug)]
pub struct SegmentTree {
    root: Segment,
    nodes: HashMap<Segment, Node>,
}

/// Every module's tree by module number; empty keeps the check off.
#[derive(Resource, Clone, Debug, Default)]
pub struct SegmentTrees(Arc<BTreeMap<u32, SegmentTree>>);

/// Runtime only: the official `segment_crc_interact_count_`.
#[derive(Component, Clone, Copy, Debug, Default)]
struct SegmentCrcCount(u32);

#[derive(Debug, PartialEq, Eq)]
enum Verdict {
    Match,
    Mismatch(Option<[Segment; 2]>),
}

#[derive(Debug, thiserror::Error)]
pub enum TreeError {
    #[error("{0}")]
    Io(#[from] io::Error),
    #[error("not a list of [offset, size, crc] strings: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the file name is not a module number")]
    Module,
    #[error("node {0}: offset or size is not hex")]
    Hex(usize),
    #[error("{0} nodes do not fill a full binary tree")]
    NotFull(usize),
    #[error("node {0} is not its parent's half")]
    NotAHalf(usize),
    #[error("node {0} repeats an earlier segment")]
    Repeated(usize),
    #[error("no <module>.json tree")]
    NoTrees,
}

#[derive(Debug, thiserror::Error)]
#[error("segment crc tree {}: {error}", path.display())]
pub struct TreeFileError {
    path: PathBuf,
    error: TreeError,
}

impl SegmentTrees {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl SegmentTree {
    /// Official `generateSegmentCRCTree`'s file: `[offset, size, crc]`, hex, breadth first.
    pub fn parse(json: &str) -> Result<Self, TreeError> {
        let rows: Vec<[String; 3]> = serde_json::from_str(json)?;
        if rows.is_empty() || !(rows.len() + 1).is_power_of_two() {
            return Err(TreeError::NotFull(rows.len()));
        }

        let mut segments = Vec::with_capacity(rows.len());
        for (index, [offset, size, _]) in rows.iter().enumerate() {
            let (Some(offset), Some(size)) = (hex(offset), hex(size)) else {
                return Err(TreeError::Hex(index));
            };
            let segment = Segment { offset, size };
            if index > 0 && !is_half(&segments, index, segment) {
                return Err(TreeError::NotAHalf(index));
            }
            segments.push(segment);
        }

        let mut nodes = HashMap::with_capacity(rows.len());
        for (index, [_, _, crc]) in rows.into_iter().enumerate() {
            let left = 2 * index + 1;
            let halves = segments.get(left).map(|&first| [first, segments[left + 1]]);
            if nodes
                .insert(segments[index], Node { crc, halves })
                .is_some()
            {
                return Err(TreeError::Repeated(index));
            }
        }

        Ok(Self {
            root: segments[0],
            nodes,
        })
    }

    /// Official `checkCRCIsValid`; a segment the tree lacks is a mismatch with no halves.
    fn check(&self, segment: Segment, crc: &str) -> Verdict {
        match self.nodes.get(&segment) {
            Some(node) if node.crc == crc => Verdict::Match,
            Some(node) => Verdict::Mismatch(node.halves),
            None => Verdict::Mismatch(None),
        }
    }
}

/// Official `std::stol(text, 0, 16)`, which also takes a `0x` prefix.
fn hex(text: &str) -> Option<u32> {
    u32::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).ok()
}

/// Official `canBeLeftChild` and `canBeRightChild`: the first half, then the rest.
fn is_half(segments: &[Segment], index: usize, child: Segment) -> bool {
    let parent = segments[(index - 1) / 2];
    let half = parent.size >> 1;
    if index % 2 == 1 {
        return child.offset == parent.offset && child.size == half;
    }

    let left = segments[index - 1];
    child.offset == parent.offset.wrapping_add(half) && child.size == parent.size - left.size
}

/// Each `<module>.json` in `dir`; one bad tree, or none at all, refuses the whole set.
pub fn load(dir: &Path) -> Result<SegmentTrees, TreeFileError> {
    let in_dir = |error: io::Error| TreeFileError {
        path: dir.to_owned(),
        error: error.into(),
    };

    let mut trees = BTreeMap::new();
    for entry in fs::read_dir(dir).map_err(in_dir)? {
        let path = entry.map_err(in_dir)?.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        let (module, tree) = load_file(&path).map_err(|error| TreeFileError { path, error })?;
        trees.insert(module, tree);
    }
    if trees.is_empty() {
        return Err(TreeFileError {
            path: dir.to_owned(),
            error: TreeError::NoTrees,
        });
    }

    Ok(SegmentTrees(Arc::new(trees)))
}

fn load_file(path: &Path) -> Result<(u32, SegmentTree), TreeError> {
    let module = module_of(path).ok_or(TreeError::Module)?;
    let tree = SegmentTree::parse(&fs::read_to_string(path)?)?;

    Ok((module, tree))
}

fn module_of(path: &Path) -> Option<u32> {
    path.file_stem()?.to_str()?.parse().ok()
}

/// Official `startCheckSegmentCrc`: every tree's root, nothing without trees.
pub(crate) fn start(world: &mut World, player: Entity, uid: Uid) {
    let Some(trees) = world.get_resource::<SegmentTrees>() else {
        return;
    };
    let info_list: Vec<_> = trees
        .0
        .iter()
        .map(|(&module, tree)| segment_info(module, tree.root))
        .collect();
    if info_list.is_empty() {
        return;
    }

    world.entity_mut(player).insert(SegmentCrcCount(0));
    let notify = CheckSegmentCRCNotify {
        info_list,
        ..CheckSegmentCRCNotify::default()
    };
    world
        .resource_mut::<Outbox>()
        .send(Recipient::Player(uid), notify);
}

/// Official `onCheckSegmentCRCReq`; a mismatch is only logged.
pub(crate) fn on_check_segment_crc(world: &mut World, ctx: &HandlerCtx, req: CheckSegmentCRCReq) {
    static CAPPED: AtomicU32 = AtomicU32::new(0);

    let Some(trees) = world.get_resource::<SegmentTrees>().cloned() else {
        return;
    };
    if trees.is_empty() {
        debug!("ignored a segment crc request of {}: no trees", ctx.uid.0);
        return;
    }

    let mut entity = world.entity_mut(ctx.player);
    let SegmentCrcCount(count) = entity.get::<SegmentCrcCount>().copied().unwrap_or_default();
    if count > MAX_INTERACT_COUNT {
        if let Some(capped) = throttle(&CAPPED) {
            warn!(
                "player {} sent segment crc request {count} past the cap ({capped} so far)",
                ctx.uid.0
            );
        }
        return;
    }
    entity.insert(SegmentCrcCount(count + 1));

    let info_list = answer(&trees, ctx.uid, &req.info_list);
    if !info_list.is_empty() {
        let notify = CheckSegmentCRCNotify {
            info_list,
            ..CheckSegmentCRCNotify::default()
        };
        world
            .resource_mut::<Outbox>()
            .send(Recipient::Player(ctx.uid), notify);
    }
}

/// The halves every mismatch asks for, stopping once the list passes 99 segments.
fn answer(trees: &SegmentTrees, uid: Uid, infos: &[SegmentCRCInfo]) -> Vec<SegmentInfo> {
    let mut asked = Vec::new();
    for info in infos {
        if info.retcode != 0 {
            debug!(
                "player {} failed segment crc of module {} with {}",
                uid.0, info.module, info.retcode
            );
            continue;
        }
        let Some(tree) = trees.0.get(&info.module) else {
            debug!(
                "player {} sent segment crc of module {}, which has no tree",
                uid.0, info.module
            );
            continue;
        };

        let segment = Segment {
            offset: info.offset,
            size: info.size,
        };
        let Verdict::Mismatch(halves) = tree.check(segment, &info.crc) else {
            continue;
        };
        report_mismatch(uid, info);

        let Some(halves) = halves else {
            continue;
        };
        asked.extend(halves.map(|half| segment_info(info.module, half)));
        if asked.len() > MAX_NOTIFY_SEGMENTS {
            warn!(
                "segment crc notify of player {} cut at {} segments",
                uid.0,
                asked.len()
            );
            break;
        }
    }

    asked
}

/// Logs only, as the official anti-cheat log does; the session stays open.
fn report_mismatch(uid: Uid, info: &SegmentCRCInfo) {
    static MISMATCHES: AtomicU32 = AtomicU32::new(0);

    if let Some(count) = throttle(&MISMATCHES) {
        warn!(
            "segment crc mismatch: player {} module {} offset {:#x} size {:#x} crc {:?} ({count} so far)",
            uid.0, info.module, info.offset, info.size, info.crc
        );
    }
}

fn segment_info(module: u32, segment: Segment) -> SegmentInfo {
    SegmentInfo {
        offset: segment.offset,
        module,
        size: segment.size,
        ..SegmentInfo::default()
    }
}

#[cfg(test)]
mod tests {
    use open_shen_proto::Packet;
    use open_shen_types::ClientSeq;

    use super::*;

    const UID: Uid = Uid(10001);
    const TREE: &str = r#"[["0", "20", "root"], ["0", "10", "left"], ["10", "10", "right"]]"#;

    fn seg(offset: u32, size: u32) -> Segment {
        Segment { offset, size }
    }

    fn trees(module: u32) -> SegmentTrees {
        let tree = SegmentTree::parse(TREE).unwrap();
        SegmentTrees(Arc::new(BTreeMap::from([(module, tree)])))
    }

    fn info(module: u32, offset: u32, size: u32, crc: &str) -> SegmentCRCInfo {
        SegmentCRCInfo {
            crc: crc.into(),
            size,
            module,
            offset,
            ..SegmentCRCInfo::default()
        }
    }

    fn asked(module: u32, offset: u32, size: u32) -> SegmentInfo {
        SegmentInfo {
            offset,
            module,
            size,
            ..SegmentInfo::default()
        }
    }

    fn world_with(trees: SegmentTrees) -> (World, HandlerCtx) {
        let mut world = World::new();
        world.init_resource::<Outbox>();
        world.insert_resource(trees);
        let player = world.spawn_empty().id();
        let ctx = HandlerCtx {
            uid: UID,
            player,
            client_seq: ClientSeq(3),
            sent_ms: None,
        };

        (world, ctx)
    }

    fn sent(world: &mut World) -> Vec<CheckSegmentCRCNotify> {
        let packets = world.resource_mut::<Outbox>().take();
        packets
            .into_iter()
            .map(|outbound| {
                assert_eq!(outbound.to, Recipient::Player(UID));
                let Packet::CheckSegmentCRCNotify(notify) = outbound.packet else {
                    panic!("not a segment crc notify: {:?}", outbound.packet);
                };

                *notify
            })
            .collect()
    }

    #[test]
    fn a_tree_file_parses_breadth_first_into_halves() {
        let tree = SegmentTree::parse(TREE).unwrap();

        assert_eq!(tree.root, seg(0, 0x20));
        assert_eq!(
            tree.check(seg(0, 0x20), "other"),
            Verdict::Mismatch(Some([seg(0, 0x10), seg(0x10, 0x10)]))
        );
        assert_eq!(tree.check(seg(0x10, 0x10), "right"), Verdict::Match);
    }

    #[test]
    fn a_tree_that_is_not_full_is_refused() {
        let two = r#"[["0", "20", "a"], ["0", "10", "b"]]"#;

        assert!(matches!(
            SegmentTree::parse(two),
            Err(TreeError::NotFull(2))
        ));
        assert!(matches!(
            SegmentTree::parse("[]"),
            Err(TreeError::NotFull(0))
        ));
    }

    #[test]
    fn a_child_that_is_not_its_parents_half_is_refused() {
        let left = r#"[["0", "20", "a"], ["4", "10", "b"], ["10", "10", "c"]]"#;
        let right = r#"[["0", "21", "a"], ["0", "10", "b"], ["10", "10", "c"]]"#;

        assert!(matches!(
            SegmentTree::parse(left),
            Err(TreeError::NotAHalf(1))
        ));
        assert!(matches!(
            SegmentTree::parse(right),
            Err(TreeError::NotAHalf(2))
        ));
    }

    #[test]
    fn an_odd_parent_gives_its_right_child_the_larger_half() {
        let odd = r#"[["0", "21", "a"], ["0", "10", "b"], ["10", "11", "c"]]"#;

        assert!(SegmentTree::parse(odd).is_ok());
    }

    #[test]
    fn an_offset_or_size_that_is_not_hex_is_refused() {
        let tree = r#"[["0", "20", "a"], ["0", "1g", "b"], ["10", "10", "c"]]"#;

        assert!(matches!(SegmentTree::parse(tree), Err(TreeError::Hex(1))));
        assert!(matches!(
            SegmentTree::parse(r#"[["0", "20"]]"#),
            Err(TreeError::Json(_))
        ));
    }

    #[test]
    fn a_node_that_repeats_an_earlier_segment_is_refused() {
        let tree = r#"[
            ["0", "2", "a"], ["0", "1", "b"], ["1", "1", "c"],
            ["0", "0", "d"], ["0", "1", "e"], ["1", "0", "f"], ["1", "1", "g"]
        ]"#;

        assert!(matches!(
            SegmentTree::parse(tree),
            Err(TreeError::Repeated(4))
        ));
    }

    #[test]
    fn a_dir_without_trees_is_refused() {
        let dir =
            std::env::temp_dir().join(format!("open-shen-segment-crc-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("readme.txt"), "").unwrap();

        let loaded = load(&dir);

        fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(
            loaded,
            Err(TreeFileError {
                error: TreeError::NoTrees,
                ..
            })
        ));
    }

    #[test]
    fn a_tree_file_is_named_by_its_module_number() {
        assert_eq!(module_of(Path::new("trees/2.json")), Some(2));
        assert_eq!(module_of(Path::new("trees/user.json")), None);
    }

    #[test]
    fn a_matching_crc_asks_for_nothing() {
        let infos = [info(2, 0, 0x20, "root")];

        assert!(answer(&trees(2), UID, &infos).is_empty());
    }

    #[test]
    fn a_mismatch_asks_for_both_halves_of_its_node() {
        let infos = [info(2, 0, 0x20, "patched")];

        assert_eq!(
            answer(&trees(2), UID, &infos),
            [asked(2, 0, 0x10), asked(2, 0x10, 0x10)]
        );
    }

    #[test]
    fn a_mismatched_leaf_or_unknown_segment_asks_for_nothing() {
        let infos = [info(2, 0x10, 0x10, "patched"), info(2, 4, 4, "root")];

        assert!(answer(&trees(2), UID, &infos).is_empty());
    }

    #[test]
    fn entries_with_a_retcode_or_an_unknown_module_are_skipped() {
        let failed = SegmentCRCInfo {
            retcode: -1,
            ..info(2, 0, 0x20, "patched")
        };
        let infos = [failed, info(3, 0, 0x20, "patched")];

        assert!(answer(&trees(2), UID, &infos).is_empty());
    }

    #[test]
    fn the_walk_stops_once_the_list_passes_99_segments() {
        let infos = vec![info(2, 0, 0x20, "patched"); 60];

        assert_eq!(answer(&trees(2), UID, &infos).len(), 100);
    }

    #[test]
    fn login_sends_every_trees_root() {
        let both = SegmentTrees(Arc::new(BTreeMap::from([
            (1, SegmentTree::parse(TREE).unwrap()),
            (2, SegmentTree::parse(r#"[["40", "8", "x"]]"#).unwrap()),
        ])));
        let (mut world, ctx) = world_with(both);

        start(&mut world, ctx.player, UID);

        let roots = vec![asked(1, 0, 0x20), asked(2, 0x40, 8)];
        assert_eq!(
            sent(&mut world),
            [CheckSegmentCRCNotify {
                info_list: roots,
                ..CheckSegmentCRCNotify::default()
            }]
        );
    }

    #[test]
    fn without_trees_login_sends_nothing_and_requests_are_ignored() {
        let (mut world, ctx) = world_with(SegmentTrees::default());

        start(&mut world, ctx.player, UID);
        let req = CheckSegmentCRCReq {
            info_list: vec![info(2, 0, 0x20, "patched")],
            ..CheckSegmentCRCReq::default()
        };
        on_check_segment_crc(&mut world, &ctx, req);

        assert!(sent(&mut world).is_empty());
    }

    #[test]
    fn requests_past_the_twenty_first_since_login_are_dropped() {
        let (mut world, ctx) = world_with(trees(2));
        start(&mut world, ctx.player, UID);
        sent(&mut world);

        let req = CheckSegmentCRCReq {
            info_list: vec![info(2, 0, 0x20, "patched")],
            ..CheckSegmentCRCReq::default()
        };
        for _ in 0..21 {
            on_check_segment_crc(&mut world, &ctx, req.clone());
        }
        assert_eq!(sent(&mut world).len(), 21);

        on_check_segment_crc(&mut world, &ctx, req.clone());
        assert!(sent(&mut world).is_empty());

        start(&mut world, ctx.player, UID);
        on_check_segment_crc(&mut world, &ctx, req);
        assert_eq!(sent(&mut world).len(), 2);
    }
}
