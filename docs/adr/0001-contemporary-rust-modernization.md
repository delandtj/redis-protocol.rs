# ADR-0001: Contemporary Rust Modernization (7.0.0 Roadmap)

- **Status:** Accepted
- **Date:** 2026-08-14
- **Updated:** 2026-08-14 (Amendment 1 - post-review; see below)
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

---

## Amendment 1 - 2026-08-14 (post-review)

Everything above is preserved as originally authored. This amendment records what a
review of the plan against the tree found, verified on 2026-08-14 with rustc 1.97.1.
The phase structure and the single-major-release call survive review unchanged; the
items below revise severity, ordering, and scope.

Independently re-verified as accurate before amending: #41 reproduces exactly as
described (`cargo check --no-default-features` -> `E0432` at `src/lib.rs:66`); the
`cookie-factory = "=0.3.2"` pin, the four commented-out `[[bench]]` blocks, edition
2021 with no `rust-version`, the eleven crate-level `clippy::allow`s, and the dual
`std`/`libm` copies of `digits_in_*` are all present as stated; and
`grep -rn non_exhaustive src/` returns nothing, confirming that #44 is semver-breaking.

### A-1. Phase 0 item 1 is a correctness fix, not hygiene

The ADR files the `checked_ilog10` rewrite under dedup and `no_std` cleanup. It is
also the fix for a live wire-format corruption bug reachable from the public codec API.

`(d as f64).log10()` rounds `d` to the nearest f64 *before* taking the logarithm, so
values just below a decade boundary round up across it. A sweep of `10^n +/- delta`
for n in 0..19 produces 16 mismatches against `checked_ilog10`, all at 15 or more
digits:

| input | `digits_in_usize` / `digits_in_i64` | correct |
|-------|------------------------------------|---------|
| 999_999_999_999_998 | 16 | 15 |
| 999_999_999_999_999 | 16 | 15 |
| 9_999_999_999_999_998 | 17 | 16 |
| 9_999_999_999_999_999 | 17 | 16 |
| 99_999_999_999_999_998 | 18 | 17 |
| 99_999_999_999_999_999 | 18 | 17 |
| 999_999_999_999_999_998 | 19 | 18 |
| 999_999_999_999_999_999 | 19 | 18 |

`i64::MAX` and `usize::MAX` happen to come out right, which is why spot checks miss it.

The over-count propagates `integer_encode_len` (`src/resp2/utils.rs:29`,
`src/resp3/utils.rs:84`) -> `Frame::encode_len` -> `extend_encode`
(`src/resp2/encode.rs:253`), which calls `utils::zero_extend(buf, amt)` with the
inflated length and then writes the correct, shorter bytes. The excess zero byte stays
in the buffer:

```rust
use redis_protocol::resp2::{encode::extend_encode, types::BytesFrame};
use bytes::BytesMut;

let mut buf = BytesMut::new();
let n = extend_encode(&mut buf, &BytesFrame::Integer(999_999_999_999_999), true).unwrap();
assert_eq!(n, buf.len()); // fails: 22 != 23
```

```
buf = "$15\r\n999999999999999\r\n\0"
                                 ^^ stray NUL, past the frame
```

The `tokio_util::codec::Encoder` impl at `src/codec.rs:211` calls `extend_encode` and
discards the returned length, handing `dst` to the transport as-is. The NUL therefore
goes out on the socket and desynchronizes the connection for every subsequent frame.
The `libm` variant computes the same expression and has the same defect, so `no_std`
users are equally affected.

Reachable with any integer of 15+ digits near a decade boundary: nanosecond timestamps,
`INCRBY` counters, snowflake-style IDs. `blobstring_encode_len` is affected in principle
but needs a ~1 PB payload, so the integer path is the one that matters.

**Revision:** this becomes its own numbered item with its own regression test and its
own release, ahead of the CI and dependency work. It is not a sub-bullet of a cleanup.

### A-2. The crate already contains an exact digit counter

`src/int2dec.rs::u64_to_digits` returns `(Digits64, padding)`, is exact for the full
`u64` range, and is well covered by unit tests. The encoder uses it - which is precisely
why the encoder wrote 15 correct digits while `encode_len` claimed 16.

So the root defect is not "floating point in a `no_std` crate". It is **two disagreeing
implementations of the same quantity**, only one of which is correct. The ADR proposes
adding a third. `checked_ilog10` is still the right choice for a pure count with no
buffer, but the ADR should say why it is preferred over reusing `int2dec`, and the fix
is incomplete without an invariant that stops the two from drifting again:

> for every frame variant and every `int_as_bulkstring` setting,
> `frame.encode_len(b) == encode(&mut buf, &frame, b).unwrap()`

### A-3. The risk ranking is inverted

The ADR calls the nom 8 port "the largest single work item". The tree disagrees: four
files import nom (`src/error.rs`, `src/types.rs`, `src/resp2/decode.rs`,
`src/resp3/decode.rs`), twelve references total, all behind the internal module
boundaries the ADR already identifies as the isolation seam.

The largest item is Phase 2. `NullArray` plus `#[non_exhaustive]` touches four enums
across two modules, every match arm over them, and the RESP2 <-> RESP3 conversions at
`src/resp2/types.rs:335` and `:687` - and then every downstream `match`, `fred`
included. Effort estimates and review attention should be re-pointed accordingly.

### A-4. Phase 0 items 4 and 6 pull against each other

Item 4 wants an MSRV low enough that 6.0.1 stays independently offerable upstream;
`checked_ilog10` puts that floor at 1.67. Item 6 bumps `hashbrown` 0.14 -> 0.17 and
`indexmap` 2.2 -> 2.14, which raise the floor by an amount the ADR does not state.
Both cannot be optimized at once. Decide which wins: if the low floor matters for
upstream, the dependency bumps move to Phase 1 and 6.0.1 ships with the current lockfile.

### A-5. The fuzz targets are unaddressed

`fuzz/fuzz_targets/` contains four targets (`resp2_bytes`, `resp2_owned`,
`resp3_bytes`, `resp3_owned`) and is `exclude`d from the published package. The ADR
never mentions them, yet both remaining phases invalidate them: the nom 8 port rewrites
the code under test, and `NullArray` adds a variant the generators do not produce.

The A-2 invariant belongs here as a fifth target. An `encode_len == encoded length`
property test would have caught A-1 at any point in the last several releases.

### A-6. Smaller corrections

- **`libm` no-op alias needs mechanical detail.** `libm` is currently an *implicit*
  feature created by `optional = true`. Making it a no-op means dropping the dependency
  *and* adding `libm = []` under `[features]`; otherwise the feature name disappears
  and dependents that name it break - the exact breakage the item exists to prevent.
- **#38 has no recorded pin rationale.** The `=0.3.2` pin arrives wholesale in the
  5.0.0 commit (`a539798`), so blame yields nothing. Unpinning blind risks
  reintroducing whatever motivated it. Note also that `src/lib.rs:22` carries
  `#[macro_use] extern crate cookie_factory`, which Phase 1 item 1 removes - #38 and
  the edition work touch the same code and should be sequenced deliberately, not
  in parallel.
- **Phase 0 item 5 cannot run `rustfmt --check` on stable as written.** `rustfmt.toml`
  sets a large set of nightly-only options (`struct_field_align_threshold = 50`,
  `spaces_around_ranges = true`, `imports_granularity`, `wrap_comments`,
  `normalize_comments`, `format_code_in_doc_comments`, and others). Stable rustfmt
  1.9.0 does not error on these - it emits `Warning: can't set ...` and formats
  without them. Running `cargo fmt` on stable against the current tree rewrites 16
  files (roughly 900 lines) purely by dropping field alignment and range spacing.
  A stable `rustfmt --check` CI job would therefore fail on a clean checkout, and a
  stable `cargo fmt` would silently normalize the codebase away from its intended
  style. Demonstrated accidentally while preparing this amendment. Resolve it before
  the CI migration: either pin the fmt job to nightly (which the ADR already notes
  the docs build requires), or reduce `rustfmt.toml` to the stable subset and reformat
  the tree once as a deliberate, isolated commit.
- **Phase 0 is not purely non-breaking.** Re-adding `digits_in_*` under
  `--no-default-features`, where they currently do not exist at all, is a public
  surface addition. Benign, but it should be a decision in the record rather than a
  side effect.

### Revised phase order

Phases 1 and 2 are unchanged in content; Phase 0 splits.

| Phase | Release | Contents |
|-------|---------|----------|
| **0a** | 6.0.1 | A-1 digit-count correctness fix + regression test + A-2 invariant test. Nothing else. Ships immediately; offerable upstream on its own. |
| **0b** | 6.0.2 | Original Phase 0 items 2-6: #38 unpin, #27 benches, MSRV declaration, GitHub Actions matrix, dependency bumps. Resolves A-4 before landing. |
| **1** | 7.0.0 | Unchanged. Re-scoped as medium effort, not the largest item (A-3). |
| **2** | 7.0.0 | Unchanged in content. Re-scoped as the largest item (A-3). Includes fuzz target updates (A-5). |

Splitting 0a out means the corruption fix is not gated behind a CI migration, and
`fred` can take it without waiting on the 7.0.0 coordination the ADR already
anticipates.

### What this amendment does not change

The three-phase structure, batching all breaking changes into exactly one major
release, the choice of criterion over divan, the `#[non_exhaustive]` decision, and
every entry in Alternatives Considered all stand as written. In particular, the
rejected alternative "fix #41 by `#[cfg]`-gating the re-export only" is now more
clearly correct than the original ADR could argue: gating the export would have left
the arithmetic bug in A-1 in place on every platform.
