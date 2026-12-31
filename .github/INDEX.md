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
  `docker compose config -q` on every compose file in `src/` and `resources/`, on the
  registration override and on infra and region with their leaf overrides, with dummy values for
  the variables they require.
- `workflows/image.yml`: Builds every target of `resources/docker-bake.hcl` and pushes the ten images to ghcr.io on `v*.*.*` tags, or by hand for a given version.
- `workflows/release.yml`: On `v*.*.*` tags, builds the all-in-one for Linux and Windows x86-64
  and `openshen.dll`, archives each with its example config (the server's with
  `resources/keys/`) and attaches them to the tag's GitHub release, creating it if missing.
