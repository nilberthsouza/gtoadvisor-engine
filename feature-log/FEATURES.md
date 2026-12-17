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

## [2026-12-10] M00 - Rust foundation
- Repository: gtoadvisor-engine
- Milestone: M00
- Status: COMPLETED
- Description: virtual workspace; engine-core (contract error codes, stderr logging, seeded
  xoshiro256** RNG with named streams); api-contract (version negotiation, operations,
  capabilities and error messages); engine-cli (stdin request, NDJSON stdout, exit codes);
  integration-tests (schema validation of examples and CLI output); CI; Criterion harness.
- Files changed: Cargo.toml, rust-toolchain.toml, clippy.toml, crates/*, integration-tests/,
  .github/workflows/ci.yml, docs/BENCHMARKS.md
- Tests created: error code mapping, RNG determinism/streams/uniformity/shuffle, version parsing
  and rejection order, request validation, message round trips, CLI exit codes, schema validation
- Tests executed: cargo test --workspace passed (owner run, 2026-12-11), including 6 contract tests; clippy -D warnings clean
- Acceptance criteria: reproducible build; deterministic seeds
- Known limitations: `solve` and job operations answer UNSUPPORTED_CONFIGURATION; no golden RNG
  vector pinned for xoshiro yet (SplitMix64 is pinned to its published value); Cargo.lock to be
  committed (done). Schema checks are structural (serde_json) because the `jsonschema` crate pulled icu/litemap, which failed to compile on the owner's toolchain (2026-12-11).
- Next dependency: M01 poker core

## [2026-12-11] M01 - Poker core
- Repository: gtoadvisor-engine
- Milestone: M01
- Status: COMPLETED
- Description: `cards` crate (rank, suit, card ids 0..52, CardSet bitmask, Deck with seeded shuffle,
  Combo index 0..1326, HandClass index 0..169 with parsing and serde as strings); `poker-core`
  crate (chips with 0.001 bb resolution, positions for 2-9 players, streets, Action, BettingState
  with blinds, min-bet/min-raise validation, uncalled-bet refund, all-in run-outs, board dealing).
- Files changed: crates/cards/, crates/poker-core/, docs/ARCHITECTURE.md
- Tests created: card/combo/class counts and index round trips (all 1326 and 169), parsing
  rejection, deck uniqueness and determinism, chip conversion, position layouts, betting scenarios
  (limp option, min raise, fold, short all-in, uncalled refund, 3-handed order, dealing rules),
  random-play fuzz test for chip conservation, atomic rejection and termination
- Tests executed: 20 poker-core unit tests and the 3000-hand fuzz test passed (owner run, 2026-12-11); clippy clean
- Acceptance criteria: illegal states rejected
- Known limitations: no hole cards or showdown (M02, M06); short all-in does not reopen betting
  rules (everyone facing more may raise); no legal-action generator (M04); M00 not yet built
- Next dependency: M02 hand evaluation

## [2026-12-11] M02 - Hand evaluation
- Repository: gtoadvisor-engine
- Milestone: M02
- Status: COMPLETED
- Description: `hand-evaluator` crate. `evaluate` (validating) and `evaluate_valid` rank 5 to 7
  cards into a `HandRank` (u32; higher wins, equal ties) with `HandCategory`; `evaluate_with_board`
  for a combo plus 3 to 5 board cards. Table-free bit-mask algorithm; correctness first.
- Files changed: crates/hand-evaluator/, docs/BENCHMARKS.md
- Tests created: textbook hands, wheel and steel wheel, category ladder, kickers, suit
  independence, 7-card edge cases (two trips, three pairs, quads plus trips, hidden straight
  flush), board plays, input rejection; all 2,598,960 five-card hands by category (known counts) and
  7,462 distinct strengths; 133,784,560 seven-card hands by category (ignored, run in release);
  30,000 random hands against an independent naive evaluator; card-order independence
- Tests executed: all unit, five-card count and reference tests pass; seven-card enumeration (133,784,560 hands, all categories exact) passes in 4.43 s release; clippy clean (owner runs, 2026-12-11)
- Acceptance criteria: known counts reproduced; ties and kickers correct
- Known limitations: no lookup-table speed-up yet (M08); one benchmark baseline still to record
- Next dependency: M03 equity

## [2026-12-11] M03 - Equity
- Repository: gtoadvisor-engine
- Milestone: M03
- Status: COMPLETED
- Description: `ranges` crate (1326 weights; text syntax with classes, `+`, dash ranges, single
  combos and `:weight`; last token wins; canonical `to_text` that round-trips; `from_weights` for
  the contract's `ranges` objects; card removal with `without`). `equity` crate: `equity_exact`
  (full enumeration of combo assignments and run-outs, with a work limit, 2 to 9 players) and
  `equity_monte_carlo` (weighted sampling, seeded RNG stream, standard error and 95% interval).
  Equity is a share of the pot, not a strategy.
- Files changed: crates/ranges/, crates/equity/, crates/hand-evaluator/src/lib.rs (Default for
  HandRank), docs/BENCHMARKS.md, feature-log
- Tests created: range parsing (counts, plus, dash, weights, rejects, round trip, dead cards);
  equity: river decided, board plays chop, turn with 6 outs = 6/44 (hand-derived), all-aces chop,
  three-way, weights, board removal, error cases, work limit, Monte Carlo reproducibility and
  interval consistency, Monte Carlo vs exact (turn and AsAh vs KsKh preflop, 1,712,304 run-outs),
  known matchups with tolerances (AA/KK ~82%, AKs/QQ ~46%, AA/random ~85%)
- Tests executed: 10 ranges tests and 14 equity tests passed (4.25 s debug); clippy -D warnings clean (owner run, 2026-12-11). Details: docs/RANGES_AND_EQUITY.md
- Acceptance criteria: exact and MC agree within the reported interval; known matchups reproduced
- Known limitations: exact equity is brute force (no isomorphism or caching) and refuses large
  jobs; Monte Carlo uses plain sampling with no variance reduction; no benchmark recorded yet
- Next dependency: M04 preflop model

## [2026-12-11] M04 - Preflop model
- Repository: gtoadvisor-engine
- Milestone: M04
- Status: COMPLETED
- Description: `betting-model` (BettingConfig with SizeSpec by aggression depth, max aggressions,
  all-in rules, open-limp flag; `legal_actions`; `RakeConfig`) and `game-tree` (GameTree arena,
  `build_preflop_tree`, leaves Fold / AllInShowdown / Flop with pot, rake and contributions,
  `find(path)`, `check()`). `poker-core` gained `aggressions()`, `last_raise()` and
  `new_preflop_with_ante`. Details: docs/BETTING_MODEL.md.
- Files changed: crates/betting-model/, crates/game-tree/, crates/poker-core/src/state.rs, docs/
- Tests created: size computation and clamping by hand; sizes by depth; limp rule; caps; short
  stacks; postflop pot fractions; rake; config validation; fuzz that every offered action is
  accepted by `apply`; trees counted by hand (5, 10 and 13 nodes); fold payoffs and rake; replay
  of every path through the rules engine; antes; determinism; node limit and bad configs
- Tests executed: owner ran fmt, clippy -D warnings (clean) and cargo test --workspace (all pass: betting-model 7 unit + 11 legality incl. fuzz, game-tree 10, poker-core 22 + fuzz)
- Acceptance criteria: only legal trees; chips conserved
- Known limitations: short all-in does not reopen betting; rake flag `no_flop_no_drop` is not in
  the contract yet; preflop tree ends at the flop; multiway trees grow fast
- Next dependency: M05 preflop solver (cfr, exploitability), M06 postflop model reuses betting-model

## [2026-12-12] M05 - cfr crate, toy games, best response (slice 1)
- Repository: gtoadvisor-engine
- Milestone: M05
- Status: COMPLETED (slice 1; preflop adapter and CLI solve still open)
- Description: `cfr` crate with the `Game` trait, `Solver` (CFR, CFR+, DCFR), `Strategy`,
  regret matching, exact `expected_value`, `best_response_value` and `exploitability`, plus the
  Kuhn and Leduc games. Branch feat/m05-cfr. Covers issues 16, 17 and 18. Preflop adapter (issue
  19) and `solve` in the CLI (issue 20) are not started.
- Files changed: crates/cfr/, docs/MATHEMATICAL_MODEL.md
- Tests created: regret matching; strategy fallbacks; Kuhn payoffs, kinds, deal, info sets;
  Leduc legality, bet sizes, showdown, info sets; acceptance: Kuhn value -1/18 and exploitability
  for all three variants, Kuhn equilibrium family, normalisation within 1e-6, information set
  counts (12 and 288), determinism, best response bounds, Leduc convergence and monotone fall
- Tests executed: owner ran fmt, clippy -p cfr -D warnings (clean) and cargo test -p cfr on 2026-12-12: 16 unit and 10 acceptance tests pass (acceptance 22 s in debug)
- Acceptance criteria: toy games reach known solutions; exploitability reported
- Known limitations: full traversal only (no sampling); the Leduc reference value (-0.0856) is from
  the literature, not recomputed, and the tests only check it within 0.05; Leduc thresholds are
  loose; no benchmark recorded
- Next dependency: preflop adapter on the M04 tree (issue 19)

## [2026-12-12] M05 - preflop-solver slice a: class matchups and equity matrix
- Repository: gtoadvisor-engine
- Milestone: M05
- Status: IN PROGRESS (written, not yet compiled or run; owner runs fmt, clippy, tests)
- Description: `preflop-solver` crate. `Matchups` (ordered deal counts per class pair, exact card
  removal), `pair_equity` (seeded Monte Carlo, per-pair RNG stream, standard error) and
  `EquityMatrix` (169 x 169, complementary, deterministic). Design, decisions D1-D7 and their
  tracking issues 53-59: docs/PREFLOP_SOLVER.md. Branch feat/m05-preflop-solver, issue 19 slice a.
- Files changed: crates/preflop-solver/, docs/PREFLOP_SOLVER.md
- Tests created: deal counts add up to 1326 x 1225 and are symmetric; hand-counted AA/KK/AKs
  matchups; AA vs KK about 0.82; AKs vs QQ about 0.46; samples and standard error reported;
  seed determinism; zero samples refused; matrix complementary and deterministic
- Tests executed: none yet
- Acceptance criteria: matchup counts exact; equity within Monte Carlo error of known values
- Known limitations: equity thresholds are guesses until first run; no benchmark; the full
  matrix at a useful sample count has not been timed (issue 57)
- Next dependency: slice b, vectorised CFR on Fold and AllInShowdown leaves

## [2026-12-12] M05 - preflop-solver slice b: vectorised CFR on the heads-up tree
- Repository: gtoadvisor-engine
- Milestone: M05
- Status: COMPLETED (slices b and c of issue 19)
- Description: `PreflopSolver` (CFR, CFR+, DCFR over 169 classes per node), `PreflopStrategy`,
  `Evaluation` (values, best responses, exploitability in chips and % of pot). Fold leaves are
  exact; showdown and Flop leaves pay `pot * equity - contribution` (equity realisation, R = 1,
  decisions D1-D2). Rake and 3+ players are rejected. `cfr::Variant` gained `floors_regrets`,
  `average_weight` and `regret_discount`, shared by both solvers. Covers slices b and c of issue 19.
- Files changed: crates/preflop-solver/, crates/cfr/src/solver.rs, docs/
- Tests created: forced fold and jam-fold EV by hand, showdown EV from the matrix, exploitability
  falls and stays small, strong hands jam and call more, all variants converge, strategy
  normalised, determinism, rake / 3 players / bad ranges rejected
- Tests executed: owner ran fmt, clippy --workspace -D warnings and cargo test -p cfr -p preflop-solver on 2026-12-12: all pass
- Known limitations (tracked in issues 61-65): no cross-check against `cfr::Solver` on a hand-built two-class game yet;
  thresholds are guesses until first run; no limp or raise trees tested; no benchmark
- Next dependency: `solve` in the CLI and the contract (issue 20, issue 48)

## [2026-12-12] M04 - reopened betting after a short all-in (issue 49)
- Repository: gtoadvisor-engine
- Milestone: M04 (closes its last open issue)
- Status: COMPLETED
- Description: `BettingState::can_raise(i)`: a player who already acted on the street may raise
  again only if the bet has grown by a full raise since their last action (short all-ins count
  together); others always may. `apply` rejects a raise otherwise and `legal_actions` offers none.
  A check counts as having acted. Documented in docs/BETTING_MODEL.md.
- Files changed: crates/poker-core/src/state.rs, crates/betting-model/src/legal.rs, tests, docs
- Tests created: lone short all-in closes it (preflop and postflop bet), unacted players may
  still raise, cumulative short all-ins reopen, a call after a short all-in stays closed, a full
  raise reopens, new street resets; legal_actions offers no raise when closed and again when reopened
- Tests executed: owner ran fmt, clippy --workspace -D warnings and cargo test --workspace on 2026-12-12: all pass, including the existing fuzz and tree-count tests
- Known limitations: rule sets differ on whether a checker may raise a short all-in bet

## [2026-12-12] M05 - contract and CLI solve for heads-up preflop (issues 20, 48)
- Repository: gtoadvisor-engine
- Milestone: M05
- Status: COMPLETED (closes issues 18, 19, 20 and 48; M05 gaps remain in issues 61-65 and 68-70)
- Description: `api-contract` types `solve` (`parse_solve`, `GameSpec`, `SolveConfiguration`,
  `BettingSpec`, `SizeSpec`, `RakeSpec` with `no_flop_no_drop`, `LeafModelSpec`) and the result
  (`Message` with job id, status, progress, solution id, metadata, strategies, warnings).
  `engine-cli` runs it: accepted, progress per batch, result with per-node strategies. Schemas and
  a preflop example updated (still draft 1.0). `PreflopSolver::run_with` adds the iteration hook
  (cancellation and checkpoint point, issue 19). Capabilities now list solve, 2 players,
  preflop and the algorithms. Mapping to engine types lives in engine-cli, not api-contract, so
  dependencies keep pointing down.
- Files changed: crates/api-contract, crates/engine-cli, crates/preflop-solver, contract/, integration-tests/, docs/
- Tests created: contract typing (tags, no defaults, unknown fields); end to end solve (message
  order, schema fields, strategies shape and normalisation, determinism, batch size neutral,
  convergence status, 6 unsupported and 15 invalid cases, capabilities, the published example);
  the hook runs every iteration and can stop
- Tests executed: owner ran fmt, clippy --workspace -D warnings and cargo test --workspace on 2026-12-12: all pass (api-contract 14, engine-cli 4, integration solve 10, preflop-solver solve 11, cfr 17 + 10)
- Known limitations: messages are returned together (issues 68, 69, 70); ranges
  apply in alphabetical order; no rake, one realisation factor, 2 players

## [2026-12-13] M06 - postflop betting tree (issues 21, 2, parts of 22, 23, 26)
- Repository: gtoadvisor-engine
- Milestone: M06
- Status: PARTIAL (first M06 slice done and tested; rest of the milestone open)
- Description: `game_tree::build_postflop_tree`: heads-up tree from flop, turn or river, built only
  from `PostflopConfig` (sizes and raise caps per street and player, donk rule, rake). One chance
  node per street; the dealt card is a path step (`Step::Deal`). Uncalled bets are returned before
  rake; `payoffs` covers fold, showdown and tie.
- Files changed: crates/game-tree (src/postflop.rs, src/lib.rs, Cargo.toml), Cargo.lock,
  docs/BETTING_MODEL.md
- Tests created: crates/game-tree/tests/postflop.rs (hand-counted trees, run-out addressing, all-in,
  uncalled chips, raise cap, per player and street sizes, donk rule, payoffs, chip conservation
  over 200 random configurations, determinism, invalid configurations)
- Tests executed: owner ran fmt, clippy --workspace -D warnings and cargo test --workspace on
  2026-12-13: all pass (game-tree postflop 14, preflop 10)
- Known limitations: no suit isomorphism or run-out sampling (24), ranges (25), SPR input and pot
  presets (23), size merge tolerance and all-in SPR rule (22), canonical hash (27), presets (28),
  memory estimate (29); not exposed in the contract or CLI

## [2026-12-13] M06 - postflop model completed (issues 2, 22-30, 72)
- Repository: gtoadvisor-engine
- Milestone: M06
- Status: COMPLETED
- Description: suit isomorphism and run-out coverage, spot ranges with card removal, board
  texture, all-in by SPR and size merging, pot/stack/SPR and presets, strict dry-run request with
  canonical form and hash, size and memory estimate, `preset` CLI command. Fixed the preflop fold
  leaf raking uncalled chips.
- Files changed: crates/cards, ranges, game-tree, api-contract, engine-cli; contract/;
  integration-tests/; docs/
- Tests created: game-tree spot, presets, properties and more postflop cases; integration postflop
- Tests executed: cargo fmt --check, clippy --workspace -D warnings and cargo test --workspace on
  2026-12-13: all pass
- Known limitations: nothing is solved postflop (M07); the memory estimate is an upper bound and
  has not been compared with a real solve; presets are fixed to button against big blind

## [2026-12-13] M07 - postflop solver (issues 1, 31-38)
- Repository: gtoadvisor-engine
- Milestone: M07
- Status: COMPLETED
- Description: vectorised CFR (cfr, cfr_plus, dcfr) over flop, turn and river spots with suit
  isomorphism and f32 storage, exact best response, batches with a target and a stopping hook,
  strategy and per-action value by node path, board sets and one-parameter sweeps, postflop
  `solve` in the CLI and contract
- Files changed: crates/postflop-solver (new), engine-cli, api-contract, game-tree; contract/;
  integration-tests/; docs/
- Tests created: postflop-solver analytic, independent and invariants; integration
  postflop_solve
- Tests executed: cargo fmt --check, clippy --workspace -D warnings and cargo test --workspace on
  2026-12-13: all pass
- Known limitations: single-threaded, full run-outs only, heads-up only, no checkpoints or cancel
  (M09), memory not compressed (M08); the app side of issue 1 is not done

## [2026-12-13] M08 - optimisation (issues 39-42, 50)
- Repository: gtoadvisor-engine
- Milestone: M08
- Status: COMPLETED
- Description: deterministic multithreading over first cards, 16-bit storage, storage only for hands
  that fit a board, optional card buckets, declared abstractions, benchmarks and preflop tree sizes
- Files changed: postflop-solver, game-tree (estimate), api-contract, engine-cli, contract/, docs/
- Tests created: postflop-solver optimisation and storage; integration cases for the new options
- Tests executed: cargo fmt --check, clippy --workspace -D warnings and cargo test --workspace on
  2026-12-13: all pass (292 passed, 1 ignored)
- Known limitations: a standard flop preset fits 6 GB only with card buckets; bucketing is by
  strength only; disk paging (issue 76) waits for the M09 checkpoint format; algorithm version 2
  (discounting moved into the pass, results differ from version 1 in the sixth digit)

## [2026-12-17] Release workflow
- Repository: gtoadvisor-engine
- Status: COMPLETED (no release tagged or published)
- Description: a `v*` tag builds gtoadvisor-engine for Windows and Linux x86_64 and attaches the
  archives to a draft release
- Files changed: .github/workflows/release.yml, README.md
