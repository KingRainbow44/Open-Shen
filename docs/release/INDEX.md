# Index of `release/`

The first public playtest release's readiness pass: which features each component holds, the
static audit, the smoke paths and the player-facing known issues.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `COMPONENTS.md`: Every catalogue feature by release component, classed MAJOR or SMALL, with the
  sub-area map and the assumptions behind it.
- `KNOWN_ISSUES.md`: The playtester-facing list of what does not work and its workaround, with the
  auditors' seed of open `FAIL` and `blocked:` lines on MAJOR features.
- `READINESS.md`: The static readiness criteria, the snapshot counts of open lines per MAJOR
  component and the results table (Static, Smoke, Known issues) the auditors fill.
- `SMOKE.md`: One 10 to 20 minute smoke path per MAJOR component on a release candidate, from a
  fresh account through its setup commands, each step citing the catalogue check it reuses.
