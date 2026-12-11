# Feature Log

## [2026-12-08] Planning documents and draft contract
- Repository: gtoadvisor-engine
- Milestone: pre-M00
- Status: COMPLETED
- Description: architecture, mathematical model outline, roadmap, contract 1.0 draft, milestones.
- Files changed: docs/, milestones/, contract/, README.md, CLAUDE.md
- Tests created: none (no code)
- Tests executed: example payloads validated against the JSON Schemas
- Acceptance criteria: documents exist
- Known limitations: no Rust code; contract is unimplemented
- Next dependency: engine M00

## [2026-12-10] M00 - Rust foundation (files written, not yet built)
- Repository: gtoadvisor-engine
- Milestone: M00
- Status: IN PROGRESS (code written; owner must run fmt, clippy and tests)
- Description: virtual workspace; engine-core (contract error codes, stderr logging, seeded
  xoshiro256** RNG with named streams); api-contract (version negotiation, operations,
  capabilities and error messages); engine-cli (stdin request, NDJSON stdout, exit codes);
  integration-tests (schema validation of examples and CLI output); CI; Criterion harness.
- Files changed: Cargo.toml, rust-toolchain.toml, clippy.toml, crates/*, integration-tests/,
  .github/workflows/ci.yml, docs/BENCHMARKS.md
- Tests created: error code mapping, RNG determinism/streams/uniformity/shuffle, version parsing
  and rejection order, request validation, message round trips, CLI exit codes, schema validation
- Tests executed: none yet (machine has about 6 GB RAM; the owner runs cargo)
- Acceptance criteria: reproducible build; deterministic seeds
- Known limitations: `solve` and job operations answer UNSUPPORTED_CONFIGURATION; no golden RNG
  vector pinned for xoshiro yet (SplitMix64 is pinned to its published value); Cargo.lock to be
  committed after the first build. Schema checks are structural (serde_json) because the `jsonschema` crate pulled icu/litemap, which failed to compile on the owner's toolchain (2026-12-11).
- Next dependency: M01 poker core

## [2026-12-11] M01 - Poker core (files written, not yet built)
- Repository: gtoadvisor-engine
- Milestone: M01
- Status: IN PROGRESS (code written; owner must run fmt, clippy and tests)
- Description: `cards` crate (rank, suit, card ids 0..52, CardSet bitmask, Deck with seeded shuffle,
  Combo index 0..1326, HandClass index 0..169 with parsing and serde as strings); `poker-core`
  crate (chips with 0.001 bb resolution, positions for 2-9 players, streets, Action, BettingState
  with blinds, min-bet/min-raise validation, uncalled-bet refund, all-in run-outs, board dealing).
- Files changed: crates/cards/, crates/poker-core/, docs/ARCHITECTURE.md
- Tests created: card/combo/class counts and index round trips (all 1326 and 169), parsing
  rejection, deck uniqueness and determinism, chip conversion, position layouts, betting scenarios
  (limp option, min raise, fold, short all-in, uncalled refund, 3-handed order, dealing rules),
  random-play fuzz test for chip conservation, atomic rejection and termination
- Tests executed: none yet (owner runs cargo)
- Acceptance criteria: illegal states rejected
- Known limitations: no hole cards or showdown (M02, M06); short all-in does not reopen betting
  rules (everyone facing more may raise); no legal-action generator (M04); M00 not yet built
- Next dependency: M02 hand evaluation
