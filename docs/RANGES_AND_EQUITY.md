# Ranges and equity (M03)

Implemented in the `ranges` and `equity` crates. Equity is a player's expected share of the pot at
showdown. It is **not** a strategy and says nothing about optimal play.

## Range text syntax

A range holds a weight in `[0, 1]` for each of the 1326 combos. Text form: comma-separated tokens,
each `spec` or `spec:weight` (weight defaults to 1).

| spec | meaning | combos |
|---|---|---|
| `AsKd` | one combo | 1 |
| `QQ` | a pair | 6 |
| `AKs` / `AKo` / `AK` | suited / offsuit / both (higher rank first) | 4 / 12 / 16 |
| `QQ+` | pairs from QQ up to AA | 18 |
| `ATs+` | `ATs`, `AJs`, `AQs`, `AKs` (lower rank rises to just below the higher) | 16 |
| `22-77` | pair range, either order | 36 |
| `A2s-A5s` | same higher rank, lower-rank range | 16 |
| `T9s-54s` | same gap, both ranks shift | 24 |

Rules:
- A later token overwrites the weights an earlier one set for the same combos ("last wins"):
  `AA,AA:0.5` is AA at 0.5; `AA,AsAh:0` is AA without AsAh.
- The higher rank comes first (`KA` is rejected); `AAs` is rejected; `AK+` and `AKo` are fine.
- Weights must be finite and in `[0, 1]`. Empty tokens (`AA,,KK`, trailing commas) are rejected.
- An empty string is the empty range.
- `Range::to_text()` is canonical: one class token when all of a class's combos share a weight,
  single combos otherwise. Parsing it gives back the same range.
- `Range::from_weights` reads the contract's `ranges` objects (`{"AKs": 1, "QQ": 0.5}`); keys use
  the same syntax, including `+` and `-`.
- `Range::without(dead_cards)` drops combos that use a dead card (board, other players' cards).

## Equity

```rust
equity_exact(&ranges, &board, max_evaluations) -> Result<EquityResult>
equity_monte_carlo(&ranges, &board, samples, seed) -> Result<EquityResult>
```

- 2 to 9 ranges; the board has 0, 3, 4 or 5 cards. Board cards are removed from every range.
- Players hold distinct cards. Each combo assignment is weighted by the product of the players'
  combo weights; the missing board cards are uniform over the remaining deck. Both methods
  estimate this same quantity.
- Per player: `equity` (a win counts 1, a tie among `m` players counts `1/m`), `win` (outright)
  and `tie` (shared pot).

### Exact
Enumerates every assignment and every run-out. Work is bounded by
`product of range sizes x C(free cards, missing board cards)`; above `max_evaluations` the call
fails with `UNSUPPORTED_CONFIGURATION` and the caller should use Monte Carlo. Reference sizes:
two single combos preflop = 1,712,304 run-outs (a few seconds in a debug build).

### Monte Carlo
Draws one combo per player by weight and redraws on a card conflict (which conditions on distinct
cards), then draws the missing board cards uniformly. Randomness comes from
`EngineRng::stream(seed, "equity")`, so a result is reproducible from `(seed, samples)` and the
algorithm version. Each result carries:

- `std_error`: sample standard error of the per-deal share (Welford);
- `ci95`: `equity +/- 1.96 x std_error`, clamped to `[0, 1]`.

The interval is a normal approximation and is trustworthy only with many samples. Consecutive
rejected deals above 1,000,000 abort with an error (the ranges cannot be dealt together).

## Validation evidence

| Check | Result |
|---|---|
| Turn, board 2c 3d 4h 9s, AhAd vs 5c7d: 6 outs (2 aces, 4 sixes) of 44 river cards | exact equity 6/44 and 38/44, derived by hand |
| Board that plays for both players | pure tie, equity 0.5 each |
| Four aces held, no flush possible | always chops |
| Monte Carlo vs exact (turn; AsAh vs KsKh preflop, 1,712,304 run-outs) | within 5 standard errors |
| AA vs KK, AKs vs QQ, AA vs random (200,000 samples each) | inside 0.80-0.84, 0.44-0.48, 0.84-0.865 (published values about 82%, 46%, 85%) |
| Same seed twice / different seed | identical / different |

Owner run on 2026-12-11: `cargo test -p ranges -p equity` passed (10 range tests, 14 equity
tests, 4.25 s in a debug build) and `cargo clippy --workspace --all-targets -- -D warnings` was
clean.

## Known limits

- Exact equity is brute force: no suit isomorphism and no caching, so it is meant for narrow
  ranges or late streets.
- Monte Carlo uses plain sampling, with no variance reduction.
- No benchmark has been recorded for equity yet (see `BENCHMARKS.md`).
