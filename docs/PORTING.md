# Porting Notes — `github-readme-stats` (Node.js / JS) to Rust

Parity contract: [PARITY-CONTRACT.md](./PARITY-CONTRACT.md) (End State **A — Replacement**: standalone Rust library crate `github-readme-stats` + HTTP server binary `github-readme-stats-server`; no JS runtime or bindings remain).
Repo Rust posture: [docs/agents/rust.md](./docs/agents/rust.md) (Edition `2024`, MSRV `1.85`, Tokio runtime, `#![forbid(unsafe_code)]`, `unwrap_used`/`expect_used` denied outside tests).

---

## 1. Item Correspondence

Consolidated from **40 JS source files (5,646 non-comment, non-test code lines)** into **31 Rust source files (7,642 non-comment, non-test code lines; ratio `1.35x`)** inside a flat Cargo workspace (`crates/`).

| Source JS Module | Rust Module / Public API |
|---|---|
| `express.js`, `vercel.json` (`/`) | `crates/github-readme-stats-server/src/main.rs` + `build_router` (`crates/github-readme-stats/src/http/mod.rs`) |
| `api/index.js` | `http/handlers.rs` (`stats_handler`, `GET /api`, `GET /api/`) |
| `api/pin.js` | `http/handlers.rs` (`pin_handler`, `GET /api/pin`) |
| `api/top-langs.js` | `http/handlers.rs` (`top_langs_handler`, `GET /api/top-langs`) |
| `api/wakatime.js` | `http/handlers.rs` (`wakatime_handler`, `GET /api/wakatime`) |
| `api/gist.js` | `http/handlers.rs` (`gist_handler`, `GET /api/gist`) |
| `api/status/up.js` | `http/handlers.rs` (`status_up_handler`) + `fetchers/status.rs` (`check_uptime`, `shields_uptime_badge`) |
| `api/status/pat-info.js` | `http/handlers.rs` (`status_pat_info_handler`) + `fetchers/status.rs` (`collect_pat_info`, `PatInfoReport`) |
| `src/calculateRank.js` | `crates/github-readme-stats/src/rank.rs` (`calculate_rank`, `Rank`, `RankInput`) |
| `themes/index.js` (75 themes) | `crates/github-readme-stats/src/assets/themes.rs` (`find_theme`, `default_theme`, `theme_names`, `Theme`) |
| `src/translations.js` (46 locales), `src/common/I18n.js` | `crates/github-readme-stats/src/assets/i18n.rs` (`Translator`, `TranslationKey`, `is_locale_available`) |
| `src/common/icons.js` | `crates/github-readme-stats/src/assets/icons.rs` (`paths`, `render_rank_icon`) |
| `src/common/languageColors.json` (649 langs) | `crates/github-readme-stats/src/assets/languages.rs` + `data/language_colors.json` |
| `emoji-name-map@2.0.3` (1,829 entries) | `crates/github-readme-stats/src/assets/emoji.rs` + `data/emoji_datasource.json` |
| `src/common/access.js`, `blacklist.js`, `envs.js`, `cache.js` | `crates/github-readme-stats/src/config.rs` (`AppConfig`, `ApiToken`, `guard_access`, `resolve_cache_seconds`, `card_cache_headers`, `error_cache_headers`, `status_cache_headers`, `cache_ttl`, `durations`) |
| `src/common/error.js` | `crates/github-readme-stats/src/error.rs` (`CardError`, `ErrorKind`, `AppError`) |
| `src/common/color.js`, `fmt.js`, `html.js`, `ops.js`, `word-wrap@1.2.5` | `crates/github-readme-stats/src/fmt.rs` (`resolve_card_colors`, `is_valid_hex_color`, `is_valid_gradient`, `encode_html`, `parse_emojis`, `k_formatter`, `format_bytes`, `wrap_text_multiline`, `measure_text`, `clamp_value`, `parse_js_int`, `parse_boolean`, `parse_array`, `lowercase_trim`, `chunk_array`, `date_diff_minutes`, `js_to_fixed`, `format_js_number`) |
| `src/common/Card.js`, `render.js` | `crates/github-readme-stats/src/svg.rs` (`Card`, `flex_layout`, `create_language_node`, `create_progress_node`, `icon_with_label`, `render_error`, `render_card_error`) |
| `src/common/http.js`, `retryer.js`, `log.js` | `crates/github-readme-stats/src/fetchers/http.rs` (`HttpClient`, `ReqwestHttpClient`), `fetchers/retryer.rs` (`retry_with_pats`), `tracing` |
| `src/fetchers/{stats,top-languages,repo,gist,wakatime}.js` | `crates/github-readme-stats/src/fetchers/{stats,top_languages,repo,gist,wakatime}.rs` (`fetch_stats`, `is_valid_github_username`, `fetch_top_languages`, `fetch_repo`, `fetch_gist`, `fetch_wakatime_stats`) |
| `src/cards/{stats,top-languages,repo,gist,wakatime}.js` | `crates/github-readme-stats/src/cards/{stats,top_languages,repo,gist,wakatime}.rs` (`render_stats_card`, `trim_top_languages`, `render_top_languages`, `render_repo_card`, `render_gist_card`, `render_wakatime_card`) |
| `scripts/*` (GitHub Actions PR bots) | Deliberately not ported (`PARITY-CONTRACT.md` §5) |

---

## 2. Test Correspondence

All **27 legacy Jest suites (242 tests, 9 snapshots)** were characterized before cut-over and mapped to Rust unit, integration, and recorded differential suites:

| Legacy Jest Suite | Rust Test Coverage |
|---|---|
| `tests/calculateRank.test.js` | `rank::tests` (8) + `differential::rank.json` (18) |
| `tests/color.test.js`, `html.test.js`, `fmt.test.js`, `ops.test.js` | `fmt::tests` (12) + `assets::emoji::tests` (1) + `differential::utils.json` (131) |
| `tests/card.test.js`, `render.test.js`, `flexLayout.test.js` | `svg::tests` (4) + `differential::cards.json` |
| `tests/i18n.test.js` | `assets::i18n::tests` (6) + `differential::locales.json` (138: all 46 locales × 3) |
| `themes/index.js` | `assets::themes::tests` (3) + `differential::themes.json` (all 75 themes) |
| `tests/retryer.test.js` | `fetchers::retryer::tests` (8) + `fetchers::http::tests` (2) |
| `tests/fetchStats.test.js` | `fetchers::stats::tests` (13) |
| `tests/fetchTopLanguages.test.js` | `fetchers::top_languages::tests` (9) |
| `tests/fetchRepo.test.js` | `fetchers::repo::tests` (8) |
| `tests/fetchGist.test.js` | `fetchers::gist::tests` (5) |
| `tests/fetchWakatime.test.js` | `fetchers::wakatime::tests` (5) |
| `tests/renderStatsCard.test.js` | `cards::stats::tests` (7) + `differential::cards.json` |
| `tests/renderTopLanguagesCard.test.js` | `cards::top_languages::tests` (3) + `differential::cards.json` |
| `tests/renderRepoCard.test.js` | `cards::repo::tests` (11) + `differential::cards.json` |
| `tests/renderGistCard.test.js` | `cards::gist::tests` (9) + `differential::cards.json` |
| `tests/renderWakatimeCard.test.js` (+ `.snap`) | `cards::wakatime::tests` (5, incl. verbatim Jest snapshot) + `differential::cards.json` |
| `tests/api.test.js`, `pin.test.js`, `top-langs.test.js`, `wakatime.test.js`, `gist.test.js` | `config::tests` (7) + `http::query::tests` (5) + `http::handlers::tests` (7) + `tests/http_integration.rs` (6) + `differential::http.json` (25) |
| `tests/status.up.test.js`, `pat-info.test.js` | `fetchers::status::tests` (8) + `http::handlers::tests` + `tests/http_integration.rs` + `differential::http.json` |

---

## 3. Intended Divergences

Documented safety/boundary improvements permitted by `PARITY-CONTRACT.md` §2 without altering valid outputs:

1. **Invalid theme / non-background gradient color on error SVG (`svg.rs`, `http/handlers.rs`):** In JS, passing an unknown `theme` or a gradient on a non-background parameter (e.g. `?title_color=90,fff,000`) causes `getCardColors` inside `renderError` to throw an unhandled `TypeError`. Rust returns a typed `CardError::InvalidColorOrTheme`, and HTTP handlers fall back to `ColorOverrides::default()` so a valid error SVG is returned rather than crashing the request.
2. **`measure_text("")` (`fmt.rs`):** JS threw `TypeError: Reduce of empty array with no initial value`; Rust returns `0.0`.
3. **`format_bytes(x)` for `0.0 < x < 1.0` (`fmt.rs`):** JS produced `"512.0 undefined"` due to a negative `Math.floor(Math.log(x) / Math.log(1024))` index; Rust returns `CardError` (`ErrorKind::InvalidByteSize`).
4. **`chunk_array` OOM guard (`fmt.rs`):** Tiny positive `per_chunk < 0.5` returns `Vec::new()` and `+Infinity` returns `vec![items.to_vec()]` instead of allocating indefinitely.
5. **`js_to_fixed` precision cap (`fmt.rs`):** Precision is clamped at `100` digits (matching ECMA-262's `RangeError` upper bound of 100 digits) rather than panicking or overflowing on huge `usize` values.
6. **`fetch_gist` empty `files` array (`fetchers/gist.rs`):** Returns `ErrorKind::NotFound` (`"Gist has no files"`) instead of crashing on `files[0]` dereference.
7. **Secret redaction (`config.rs`, `http/mod.rs`):** `ApiToken` and `AppState` implement custom `Debug` redacting PAT values so tokens cannot leak into logs or error reports.
8. **Explicit `AnimationPolicy` (`config.rs`):** Replaces scattered `process.env.NODE_ENV === "test"` reads inside card renderers with an explicit enum (`IncludeKeyframes` vs `OmitKeyframesForTest`).

---

## 4. Quirks Kept Intact

Preserved deliberately for byte-for-byte parity — do **not** clean up without an explicit contract change:

1. **`Card::render_gradient` comma join (`svg.rs`):** `<stop .../>` tags are joined with `","`, mirroring JS template interpolation of `gradients.map(...)` without `.join("")`.
2. **`wakatime` `"null"` on `hide_progress` (`cards/wakatime.rs`):** Emits literal `"null"` in `create_text_node` when `hide_progress` is truthy.
3. **`/api/wakatime` raw query coercion (`http/handlers.rs`):** `hide_progress` uses raw non-empty truthiness (`?hide_progress=false` is truthy) and non-numeric `langs_count` yields `0` items, matching `api/wakatime.js`.
4. **`encode_html` `(?!#)` & BMP ceiling (`fmt.rs`):** Does not encode `<`, `>`, `&` immediately followed by `#`; leaves code points `> U+9999` (emojis) unencoded; strips `\u{0008}`.
5. **`parse_emojis` ASCII `\w+` (`fmt.rs`):** Only `:[A-Za-z0-9_]+:` is replaced; hyphenated/symbol names (`:flag-us:`, `:+1:`) stay untouched while unknown `:foo:` becomes `""`.
6. **`fetch_top_languages` edge reversal & `repoCount` reset (`fetchers/top_languages.rs`):** Reverses repo order during edge flattening (`curr.languages.edges.concat(acc)`) and resets `repoCount = 1` whenever a different language intervenes.
7. **`/api/top-langs` vs other routes locale error (`http/handlers.rs`):** `/api/top-langs` emits `"Locale not found"` whereas `/api`, `/api/pin`, `/api/wakatime`, and `/api/gist` emit `"Language not found"`.
8. **`translations` missing `ml` keys & `bn` NFD (`assets/i18n.rs`):** Malayalam (`ml`) omits `statcard.prs-merged` and `statcard.prs-merged-percentage`; Bengali (`bn`) keeps the NFD sequence in `wakatimecard.notpublic`.
9. **Stats `<desc>` double space (`cards/stats.rs`):** Emits `"Total Commits  (last year) : 200"` (double space before `(` and space before `:`).
10. **`k_formatter(-1, 0)` -> `"-0k"` (`fmt.rs`):** Preserves signed-zero formatting from JS `Math.sign` + `toFixed(0)`.
11. **`shields_uptime_badge` `isError: true` (`fetchers/status.rs`):** Emits `"isError": true` even when the instance is up, matching `api/status/up.js`.
12. **`retryer` `0..=retry_limit` attempts (`fetchers/retryer.rs`):** Matches JS `if (retries > RETRIES)` loop bound.

---

## 5. Follow-Ups (Post-Cutover Improvements)

Deferred so the port remains strictly behavior-preserving and attributable:

1. Fix `Card::render_gradient` comma separator between `<stop>` elements.
2. Replace literal `"null"` in `cards/wakatime.rs` when `hide_progress` is true with `""`, and parse `hide_progress` / `langs_count` consistently in `/api/wakatime`.
3. Fix the consecutive-language `repoCount` reset bug in `fetchers/top_languages.rs`.
4. Add missing Malayalam (`ml`) translations for `statcard.prs-merged` and `statcard.prs-merged-percentage`.
5. Set `isError: !up` on `shields_uptime_badge` if upstream aligns.
6. Set up Rust GitHub Actions CI (`cargo fmt --check`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`, `cargo audit`) and update `readme.md` with Rust build/deploy instructions.
7. Consider marking public option/data structs `#[non_exhaustive]` before a `1.0` library release.

---

## 6. Verification

### Pre-Cutover Source Baseline (Node.js v22.23.5)
- `npm test -- --no-coverage`: **27/27 test suites passed, 242/242 tests passed, 9/9 snapshots passed**.

### Pre-Cutover Live GitHub API Side-by-Side E2E (Node.js `express.js` vs `github-readme-stats-server`)
Executed against live `api.github.com` with a real PAT passed solely via ephemeral `PAT_1` env var:
- **14/14 routes matched byte-for-byte (`diffs = 0`)**:
  - `/api?username=octocat` (5,296 bytes)
  - `/api?username=octocat&show_icons=true&theme=tokyonight&rank_icon=percentile` (7,989 bytes)
  - `/api?username=octocat&include_all_commits=true&show=reviews,prs_merged,prs_merged_percentage,discussions_started,discussions_answered&locale=ja&theme=ambient_gradient` (7,749 bytes)
  - `/api/pin?username=octocat&repo=Hello-World&theme=dark` (4,396 bytes)
  - `/api/top-langs` across `compact`, `donut`, `pie`, and `donut-vertical&stats_format=bytes&locale=ja`
  - `/api/gist?id=bbfce31e0217a3689c8d961a356cb10d` (5,096 bytes)
  - Error routes: nonexistent user, nonexistent repo, nonexistent gist, invalid locale on `/api` (`Language not found`) and `/api/top-langs` (`Locale not found`)
- Live status endpoints verified on Rust server: `/api/status/up` (`boolean`, `json`, `shields`) and `/api/status/pat-info` (`validPATs: ["PAT_1"]`).

### Post-Cutover Rust Verification (`rustc 1.100.0`, Edition `2024`)
- `cargo build --workspace --all-targets`: passed (exit 0)
- `cargo test --workspace -- --nocapture`: **153 passed, 0 failed**
  - Unit tests (`github-readme-stats`): **145 passed**
  - HTTP integration tests (`tests/http_integration.rs`): **6 passed**
  - Recorded differential corpus (`tests/differential.rs`): **`compared_count=426`, `diff_count=0`, `float_ulp_normalizations=0`** (covers all 75 themes, all 46 locales × 3, all 5 cards/layouts, utilities/JS traps, and 25 mocked HTTP route fixtures)
  - Live side-by-side Node test: `compared_count=10, diff_count=0` before cut-over; cleanly reports JS removal after cut-over
- `cargo clippy --workspace --all-targets -- -D warnings`: passed (0 warnings)
- `cargo doc --workspace --no-deps`: passed (0 warnings)
- `cargo fmt --check`: passed (0 diffs)
