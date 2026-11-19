# Index of `.github/`

GitHub configuration: issue and pull request templates and the Actions workflows.

## Notes

<!-- Human-written. Agents read this section and never edit it. -->

---

- `ISSUE_TEMPLATE/`: Bug and feature issue forms, and the contact links shown in place of a blank
  issue.
- `pull_request_template.md`: The PR body every pull request fills in (`commits.md`).
- `workflows/ci.yml`: `cargo fmt`, `clippy` and `test` on every push and pull request, `clippy`
  and `test` again with the `runtime-schema` and compiler `runtime` features, plus
  `docker compose config -q` on every compose file in `src/` and `resources/` and on the
  registration override, with dummy values for the variables they require.
- `workflows/image.yml`: Builds `resources/Dockerfile` and pushes it to ghcr.io on `v*.*.*` tags.
  - [ ] **In-game:** push a `v0.0.1-test`-style tag on a fork, then run `deploy-compose.yml` and
    `region-compose.yml` with `OPEN_SHEN_IMAGE` set to the published tag; login works with no
    local build.
