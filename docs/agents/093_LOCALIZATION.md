# Localization with Fluent

(The worktree setup step of the brief below is elided; it names local paths.)

The human's request:

> At the very least, command info, feedback, descriptions, etc. should be localized. The server log
> messages are probably best to keep in English.

The brief:

> Tracing/log messages (tracing::info!/warn!/error!/debug!) stay English and are NOT localized.
> Localize player- and operator-facing text: command names' descriptions, usage/help, argument
> descriptions, command feedback and errors shown to the caller, GM/admin API reply messages, CLI
> and console output meant for the operator, HTTP error bodies shown to users.
>
> Decisions already made by the human (do not revisit): Fluent .ftl files, English (en-US) is the
> source; the 15 game languages of `Lang` in crates/open-shen-resources/src/index/names.rs (Chs,
> Cht, De, En, Es, Fr, Id, It, Jp, Kr, Pt, Ru, Th, Tr, Vi) mapped to BCP 47 (zh-CN, zh-TW, de-DE,
> en-US, es-ES, fr-FR, id-ID, it-IT, ja-JP, ko-KR, pt-PT, ru-RU, th-TH, tr-TR, vi-VN); in game the
> player's client language picks the locale (the `ClientLanguage` component,
> src/open-shen-game/src/login/language.rs), console/CLI/admin use a `language` setting in the
> server config defaulting to en-US; files must be Crowdin-compatible (crowdin.yml at repo root
> mapping en-US sources to %locale% translations).
>
> You build the localization framework. Steps:
> 2. Design first (testing.md step 1): write docs/agents/093_LOCALIZATION.md per
>    docs/agents/README.md: the crate, the API, the file layout, how a call site picks the locale
>    (player vs operator), fallback (missing key or locale -> en-US), argument formatting, how
>    Crowdin syncs, and an "Extraction guide" section later agents follow (key naming, one .ftl
>    per area, what is and is not localized). Keep it short.
> 3. Add a new crate crates/open-shen-i18n (name per AGENTS.md conventions; add it to the root
>    Cargo.toml in sorted position). Use the Fluent crates (fluent-bundle / fluent-templates or
>    similar; pick the least code, justify in the plan). Locale files under a single repo folder
>    (e.g. locales/<bcp47>/<area>.ftl), embedded at build so the binary is self-contained.
>    Provide a Lang <-> locale mapping and a lookup with Fluent args. Tests: every locale file
>    parses; every key present in a translation exists in en-US with the same placeholders; en-US
>    lookups with args format correctly; unknown locale falls back to en-US.
> 4. Wire locale selection: the `language` config setting (default en-US) for operator text, and
>    the player's ClientLanguage for in-game replies. Add crowdin.yml at the repo root.
> 5. Pilot: migrate ONE small, representative command end to end (its description, usage and
>    feedback) to prove the pattern, with en-US strings.
> 6. Add an in-game check to docs/CATALOGUE.md (new feature in the right area, next free ID,
>    unticked `**In-game:**` item: set the client language to Japanese, run the pilot command,
>    the reply comes back in Japanese once translated). Add only your lines.
> 7. Gate: `bq run -- cargo fmt --all --check` and `bq run -- cargo test -p open-shen-i18n` plus
>    each crate you touched. Commit in logical commits.

---

# Agent - Design

## Crate: `crates/open-shen-i18n`

Built on `fluent-templates` (`static_loader!`, features `macros` and `walkdir` only). It embeds
every `.ftl` under `locales/` with `include_str!`, builds one bundle per locale, and walks the
fallback chain itself, so the crate is a few dozen lines. Plain `fluent-bundle` needs a build
script listing the files and a hand-written fallback loop for the same result. A `build.rs` only
reruns the crate when `locales/` changes, so a new `.ftl` file is picked up.

```rust
pub enum Locale { DeDe, EnUs, EsEs, FrFr, IdId, ItIt, JaJp, KoKr, PtPt, RuRu, ThTh, TrTr, ViVn, ZhCn, ZhTw }

impl Locale {
    pub const ALL: [Self; 15];
    pub const fn tag(self) -> &'static str;                  // "ja-JP"
    pub fn from_tag(tag: &str) -> Option<Self>;              // case-insensitive, `_` or `-`
    pub fn text(self, id: &str) -> String;                   // no arguments
    pub fn format(self, id: &str, args: &[(&str, FluentValue)]) -> String;
    pub fn lookup(self, id: &str, args: &[(&str, FluentValue)]) -> Option<String>;
}
impl Default for Locale { EnUs }
pub use fluent_templates::fluent_bundle::FluentValue;
```

- `lookup` is `None` only when no locale, en-US included, holds `id`. `format` and `text` give
  the id itself then, so a typo shows up in the reply instead of an empty line.
- Placeables are not wrapped in Unicode isolation marks (`set_use_isolating(false)`): the
  console and Unity's rich text would print them.
- `Lang <-> Locale`: `From` both ways in `open-shen-resources` (`names.rs`), next to `Lang`.

## Files

```
locales/
  en-US/<area>.ftl    the source, edited by hand in this repository
  de-DE/<area>.ftl    a translation: Crowdin's, or a machine draft awaiting review there
crowdin.yml           /locales/en-US/*.ftl -> /locales/%locale%/%original_file_name%
```

Crowdin's `%locale%` is the same BCP 47 tag as the folder names for all 15 languages. Crowdin
reads `en-US` from `main`, and translations come back as a pull request touching only
non-`en-US` folders. A locale folder may be missing or lag behind; its gaps fall back.

Nine folders (de-DE, es-ES, fr-FR, id-ID, it-IT, pt-PT, ru-RU, tr-TR, vi-VN) hold machine drafts
written by agents, each file opening with `### Machine draft. Review it in Crowdin before
trusting it.` They ship as they are. Before the first `crowdin download`, a maintainer seeds them
with `crowdin upload translations` (the same `crowdin.yml`), so the download returns them
reviewed instead of empty. ja-JP, ko-KR, th-TH, zh-CN and zh-TW have no draft and answer in
English until Crowdin delivers them.

## Fallback

`locale` bundle, then `en-US`, then the id. No sibling fallback: every tag carries a region, so
`zh-TW` never reads `zh-CN`. A translation whose message fails to format (a missing variable)
falls back the same way.

## Picking the locale

- **Command lines.** `Context.locale` (commands crate), filled by the dispatcher from the new
  `Hooks::locale(language)`; the game maps the line's language code through `Lang`. `Args`
  carries it too (`args.locale()`), so every handler kind (op builder, local, world exec) has it
  without a new parameter. Help renders summaries in it.
- **A player.** Chat and GM talk put the player's `ClientLanguage` on the line as its `Lang`
  code, whether or not the pack has names in it; `GameHooks::lookup` falls back to the console's
  language for names alone. Text sent to a player outside a command reads `ClientLanguage` ->
  `text_map` -> `Locale::from` (`gm_talk::locale`).
- **The operator.** `[game.console] language`, now a BCP 47 tag or a text map code, default
  `en-US`. It also picks the text map names are read in, as before.
- **The admin server.** `[admin] language`, default `en-US`, for its own refusals and summaries.
  It sends the tag with every `RunOp` and `RunCommand`, so the game answers in it too; a line's
  language may be a `Lang` code or a BCP 47 tag.
- **The CLI.** `--language`, else `OPEN_SHEN_ADMIN_LANGUAGE`, else `en-US`, for its own help
  and text only. Replies come in the admin server's language.
- **Errors.** `AdminError::message(locale)` writes the caller's reply; its `Display` is the en-US
  text for logs.

## Arguments

`&[("rows", rows.into())]`: numbers as numbers so plural selectors work
(`{ $rows -> [one] ... *[other] ... }`), names as strings. A plain number prints ungrouped, which
suits ids. A count or a bound goes through `open_shen_i18n::count(n)`: still a number for the
selector, and grouped as the locale groups it (`1,200`, `1.200`, `1 200`). A localized reply is
one plain span: styles are lost, which is accepted. Game admin replies (`admin::styled`) keep
their styles, so their variables arrive as text and select no plural.

## Command summaries

A summary is either a message id (no spaces) or English text. Every reader resolves it through
`CommandTree::summary_in(locale)` / `NamedParam::summary_in(locale)`, which return the text as is
when en-US has no such id, so unmigrated commands keep working. The wire form (`FlatTree`) carries
the id; the receiving process resolves it from its own embedded files. GM talk's tree is resolved
before it is sent. A process built before an id existed shows the id itself, which only lasts
through a rolling upgrade. A game test fails on any summary id missing from en-US.

## Tests and in-game checks

- i18n: every `.ftl` parses and its folder is a known tag; no id twice in a locale; every message
  of a translation exists in en-US with the same variables; en-US formats with arguments and
  plurals; a locale without the message falls back to en-US; tags round-trip.
- resources: `Lang` and `Locale` map one to one.
- game: the console setting reads tags and codes; `gacha reload` replies through the bundle.
- In-game (ACC-390): a Japanese client runs the pilot command and gets the reply in Japanese once
  translated.

# Extraction guide

For the agents moving strings into `.ftl` files after this.

- **One file per area, one area per owner.** `locales/en-US/<area>.ftl`, where the area names the
  module that owns the text. Two agents never share a file.
  - `commands`: the commands crate (help, parse errors).
  - `command-<module>`: a game command module (`command-gacha` for `commands/gacha.rs`).
  - `admin`: the game's admin ops (`admin/exec.rs`, `admin/serve.rs`).
  - `admin-server`: `open-shen-admin`.
  - `operator`: `open-shen-cli`, with `operator-cli-` ids.
  - `transport`: `AdminError`, with `transport-admin-` ids.
  - `gm-talk`, `sdk`: not started.
- **Ids** are kebab-case and start with the area: `command-gacha-reloaded`. A command's summary is
  `<area>-summary`, a subcommand's `<area>-<literal...>-summary`, a named parameter's
  `<area>-param-<name>`. Ids are global per locale, so the prefix keeps them unique.
- **Variables** are kebab-case nouns (`$rows`, `$player-name`). A translation must use the same
  set as en-US; the test refuses anything else.
- **Localize** what a person reads: summaries, help, usage prose, replies and `Failure` texts,
  GM and admin API messages, CLI and console output, HTTP error bodies.
- **Never localize** `tracing` lines, command and argument names, literals and permission nodes
  (they are typed), protocol strings, config keys, and anything parsed back by a program.
- Write new text in `en-US` only. When an id goes, or its variables or `[key]`s change, delete
  that id from every other locale in the same change: the test refuses a stale one, and the
  locale falls back to English until Crowdin translates it again.
- Each migrated command gets a test that its reply comes from the bundle (an id in the reply means
  a typo).

# Progress

- [12-11-2026] (17:55:00) Design written.
- [12-11-2026] (18:30:00) Framework built: the i18n crate, `Lang` mapping, `Context` and `Args`
  locale, summaries resolved in help, GM talk and the admin list, the console setting, Crowdin
  config, `gacha reload` moved (ACC-390, its check waiting on a ja-JP translation). The admin
  server and the CLI still answer in en-US; their `language` settings come with their strings.
- [12-11-2026] (19:23:00) Review fixes: replies follow the client language even without pack names,
  `AdminError` and world-command refusals localized, admin language forwarded to the game,
  `count` for grouped plural-ready numbers, `admin-server.ftl` split out, drafts documented.
