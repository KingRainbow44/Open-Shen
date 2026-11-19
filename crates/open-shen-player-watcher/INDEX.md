# Index of `open-shen-player-watcher/`

The player watcher crate: the progress engine behind every "do X, N times" goal, global watchers,
push tips and the watcher save part.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `build.rs`: `InternalBuild` over `proto/` into package `open_shen.player_watcher`.
- `proto/save.proto`: Save messages `WatcherCompBin`, `WatcherProgressBin`; pinned by
  `proto/schema.lock`.
- `src/`: The crate source, indexed in `src/INDEX.md`.
