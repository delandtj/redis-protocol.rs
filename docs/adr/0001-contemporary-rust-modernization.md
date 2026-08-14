# ADR-0001: Contemporary Rust Modernization (7.0.0 Roadmap)

- **Status:** Accepted
- **Date:** 2026-08-14
- **Deciders:** delandtj
- **Upstream issues:** [aembke/redis-protocol.rs#44](https://github.com/aembke/redis-protocol.rs/issues/44), [#41](https://github.com/aembke/redis-protocol.rs/issues/41), [#38](https://github.com/aembke/redis-protocol.rs/issues/38), [#27](https://github.com/aembke/redis-protocol.rs/issues/27)

## Context

`redis-protocol` (v6.0.0, ~16.5k LOC, RESP2/RESP3 codec with `no_std` support) has drifted
from contemporary Rust practice. Concrete findings, verified on 2026-08-14 with rustc 1.97.1:

**Open upstream issues (all reproduced / confirmed):**

| Issue | Finding | Evidence |
|-------|---------|----------|
| #41 — Fails to build with `default-features = false` | `lib.rs:66` unconditionally re-exports `digits_in_i64` / `digits_in_usize`, but both are `#[cfg]`-gated behind `std` **or** `libm`, neither of which is a default-off dependency. | Reproduced: `cargo check --no-default-features` → `E0432`. |
| #38 — Unpin cookie-factory | `Cargo.toml` pins `cookie-factory = "=0.3.2"`, causing version conflicts downstream. | Latest compatible is 0.3.3. |
| #27 — Port benches to stable | All four `[[bench]]` targets are commented out in `Cargo.toml`; the bench sources rely on nightly features. Maintainer is open to criterion or divan. | `Cargo.toml` bench sections commented out. |
| #44 — No `NullArray` frame in RESP2 | The RESP2 spec's Null Array (`*-1\r\n`) has no frame variant; the Redis test suite (e.g. `ZRANK/ZREVRANK basics`) explicitly asserts on it. | All frame enums (`FrameKind`, `BorrowedFrame`, `OwnedFrame`, `BytesFrame` in both `resp2` and `resp3`) are exhaustive (no `#[non_exhaustive]`), so adding a variant is **semver-breaking**. |

**Toolchain / dependency drift:**

- Edition 2021; no `rust-version` (MSRV) declared.
- CI is CircleCI on `cimg/rust:1.77`, docs require nightly — no GitHub Actions, no feature-matrix or MSRV testing (which is exactly how #41 slipped through).
- Outdated deps (current → latest): `nom` 7.1 → **8.0** (major), `cookie-factory` =0.3.2 → 0.3.3, `criterion` 0.4 → **0.8.2** (dev; old version also drags in a duplicate `itertools` 0.10.5), `rand` 0.8 → 0.10 (dev), `itertools` 0.12 → 0.15 (dev), `hashbrown` 0.14 → 0.17, `indexmap` 2.2 → 2.14. Semver-compatible bumps pending: `bytes` 1.12, `tokio-util` 0.7.19, `libm` 0.2.16.
- Legacy idioms: `#[macro_use] extern crate`, a dozen blanket crate-level `clippy::allow`s, and the `digits_in_number` shim deprecated since 5.1.0 still exported.
- `digits_in_usize` / `digits_in_i64` exist in two copies each (`std` via `f64::log10`, `libm` via `libm::log10`). Since Rust 1.67, `core` provides `checked_ilog10`, making both copies — and arguably the `libm` feature — unnecessary.

## Decision

Modernize in three phases, batching all breaking changes into a single **7.0.0** release.

### Phase 0 — Hygiene & issue fixes (non-breaking, 6.0.1)

1. **Fix #41:** Reimplement `digits_in_usize` / `digits_in_i64` on `core::num::checked_ilog10`,
   available in `core` (no_std) with no `std`/`libm` split. This fixes the
   `--no-default-features` build at the root instead of papering over it with more `#[cfg]`.
   Keep the `libm` feature as a no-op alias for one release to avoid breaking feature
   resolution for dependents that name it, with a deprecation note.
2. **Fix #38:** Unpin `cookie-factory`: `=0.3.2` → `0.3` (resolves to 0.3.3). Verify `no_std` build.
3. **Fix #27:** Port the four benches (resp2/resp3 × encode/decode) to stable **criterion 0.8**
   and re-enable the `[[bench]]` targets. Criterion is chosen over divan for continuity with
   the existing `html_reports` setup; divan remains an acceptable fallback if the port fights us.
4. **Declare an MSRV** via `rust-version` in `Cargo.toml` (initially the oldest stable that
   supports `checked_ilog10` in our config, verified with `cargo msrv`), and document an
   "MSRV bump is not a breaking change" policy.
5. **CI: CircleCI → GitHub Actions.** Jobs: `rustfmt --check`, `clippy -- -D warnings`,
   `cargo hack` feature-matrix `check`/`test` (including `--no-default-features` and
   `--features alloc` — the #41 regression guard), MSRV job, stable docs build, and the
   existing codec/integration runners (Redis 7.2.4 → current).
6. Bump semver-compatible deps and dev-deps (`criterion` 0.8, `rand` 0.10, `itertools` 0.15,
   `indexmap` 2.14, `hashbrown` 0.17) — this also drops the duplicate `itertools` 0.10.5.

### Phase 1 — Contemporary idioms (breaking → 7.0.0)

1. **Edition 2024** (and the MSRV that implies); remove `#[macro_use] extern crate` and
   `extern crate alloc/core` idioms in favor of 2024 paths.
2. Replace blanket crate-level `clippy::allow`s with targeted allows or real fixes.
3. Remove the deprecated `digits_in_number` export.
4. **Upgrade `nom` 7 → 8.** Isolate the parser layer behind the existing internal module
    boundaries so the public API is unaffected; the Phase-0 benches are the gate — merge only
    at performance parity or better.

### Phase 2 — Protocol correctness (breaking → 7.0.0)

1. **Fix #44:** Add `NullArray` to the RESP2 frame enums
    (`FrameKind`, `BorrowedFrame`, `OwnedFrame`, `BytesFrame`) with encode/decode for `*-1\r\n`
    and round-trip tests mirroring the Redis test-suite expectations (`ZRANK/ZREVRANK`).
2. Mark all frame enums `#[non_exhaustive]` in the same release so future frame additions
    (RESP3 is explicitly extensible) stop being breaking changes. This is itself breaking and
    therefore belongs in 7.0.0, not sooner.

## Consequences

**Positive**

- Crate builds across the full feature matrix — embedded/`no_std` users unblocked (#41).
- No more downstream dependency conflicts from the `cookie-factory` pin (#38).
- Benches run on stable in CI, giving the nom 8 port and future work a regression gate (#27).
- Redis-compatible server implementations can pass the upstream Redis test suite (#44).
- Smaller, modern dependency tree (one `itertools`, no `libm` duplication); `no_std` story
  simplifies because digit counting no longer needs floating point.
- MSRV + feature-matrix CI make this class of drift detectable instead of silent.

**Negative / costs**

- 7.0.0 is a major bump; downstream consumers (notably `fred`) must be coordinated with.
- The nom 8 port touches every parser (`Parser` trait changes) — the largest single work item.
- Edition 2024 raises the MSRV floor.
- `#[non_exhaustive]` enums force downstream `match` arms to add wildcards.

**Risks & mitigations**

- *Perf regression from nom 8* → Phase-0 criterion benches must pass at parity before merge.
- *Breaking-change fatigue* → exactly one major release; Phases 1–2 land together behind a
  `next` branch with a migration note in the README.
- *Upstream divergence* → phases are ordered so #41/#38 can be offered upstream independently
  of the 7.0.0 work.

## Alternatives Considered

- **Minimal fix:** land only the four issues. Rejected — leaves edition, CI, MSRV, and
  dependency drift untouched, guaranteeing repeat issues like #41.
- **Big-bang rewrite:** rejected — no payoff over a staged migration, high regression risk.
- **divan instead of criterion:** deferred — criterion keeps existing report infrastructure;
  revisit if the port hits the friction the maintainer described in #27.
- **Fix #41 by `#[cfg]`-gating the re-export only:** rejected — it compiles but keeps the
  std/libm duplication and leaves `no_std` users without the functions; `checked_ilog10`
  fixes the cause.

## References

- RESP protocol spec (null arrays): <https://redis.io/docs/latest/develop/reference/protocol-spec/#null-arrays>
- `core::num::checked_ilog10` (stable since 1.67): <https://doc.rust-lang.org/core/primitive.u64.html#method.checked_ilog10>
- nom 8.0 migration: <https://github.com/rust-bakery/nom/blob/main/CHANGELOG.md>
- Rust 2024 edition guide: <https://doc.rust-lang.org/edition-guide/rust-2024/>
