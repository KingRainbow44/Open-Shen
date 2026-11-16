# Contributing to Open Shen

Thanks for wanting to help. Contributions of every kind are welcome, from humans and from agents,
on one condition: you understand the code you are submitting and have verified it does what you
say it does.

## Before you start

- Search the [issues](https://github.com/KingRainbow44/Open-Shen/issues) first. For anything
  larger than a small fix, open an issue or ask on [Discord](https://discord.gg/sJ7VatCYvZ)
  before writing code.
- Set up your environment with [the development guide](docs/wiki/DEV_SETUP.md). The Rust
  toolchain is pinned in `rust-toolchain.toml`; `rustup` installs it for you.

## Standards

The project's standards are written down once, and they apply to everyone:

| Topic                              | File                           |
|------------------------------------|--------------------------------|
| Rust code                          | `.claude/rules/rust.md`        |
| TypeScript and JavaScript scripts  | `.claude/rules/typescript.md`  |
| Code comments                      | `.claude/rules/comments.md`    |
| Tests and in-game checks           | `.claude/rules/testing.md`     |
| Commits, branches, pull requests   | `.claude/rules/commits.md`     |

If you work with a coding agent, point it at [AGENTS.md](AGENTS.md).

## Submitting a change

1. Branch from `main`.
2. Make one logical change. Unrelated cleanups go in their own pull request.
3. Run the gate from the repository root. All three must pass:

   ```sh
   cargo fmt --all --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo test --workspace
   ```

4. Open a pull request and fill in the template. Say how you tested it. Anything that only shows
   up against a real client has to be checked in-game, and the pull request has to say whether
   it was.

## License

By contributing, you agree that your contribution is licensed under the
[GNU Affero General Public License, version 3](LICENSE).
