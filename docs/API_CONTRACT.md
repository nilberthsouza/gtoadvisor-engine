# API contract 1.0 (draft)

Schemas: `contract/v1/request.schema.json`, `contract/v1/message.schema.json`. Examples:
`contract/examples/`. Draft until implemented and tested; changes before that need no new version.

## Transport
CLI: one request object on stdin; newline-delimited JSON messages on stdout; logs on stderr.
A later local service may replace the CLI without changing the payloads.

## Operations
`capabilities`, `solve`, `status`, `pause`, `resume`, `cancel`. `solve` creates a job and returns
its `job_id`; the others address a job by id, so a client can reconnect after restarting.

## Messages
`accepted`, `progress`, `result` (status `completed` or `partial`), `status`, `error`.

## Units and rules
- Money values are big blinds. `effective_stack` and `pot` are at the start of `street`.
- A `solve` request carries ranges and bet sizes; there are no hidden defaults.
- Unknown major version is rejected with `UNSUPPORTED_SCHEMA_VERSION`. Minor versions only add
  optional fields.
- `convergence.status` is `converged`, `not_converged` or `unknown`, independent of job status.
- A strategy's frequencies sum to 1 within 1e-6.

## Preflop solve (implemented, heads-up only)
Typed in `api-contract` (`parse_solve`); example: `contract/examples/solve.preflop.request.json`.
No field has a default; a missing one is `INVALID_REQUEST`.

- `game`: `variant` `NLHE`, `format` `cash`, `players` 2, `effective_stack`, `small_blind` and
  `ante` in bb (the big blind is 1 bb). `rake` is accepted only with zero effect for now and
  must state `no_flop_no_drop`.
- `configuration`: `street` `preflop`, `board` empty, `iterations`, `seed`, `algorithm`
  (`cfr`, `cfr_plus`, `dcfr`), `equity_samples` (Monte Carlo deals per pair of the 169 hand
  classes), `ranges` per position (`BTN`, `BB`), `betting` and `leaf_model`.
- `betting`: `sizes` by aggression depth (`{"pot_fraction": f}`, `{"multiple": m}`,
  `{"absolute": bb}` or `"all_in"`), `max_aggressions`, `always_all_in`, `all_in_stack_fraction`
  (or `null`), `allow_open_limp`. Maps one to one onto `betting_model::BettingConfig`.
- `leaf_model`: `equity_realisation` with `realisation` `[1, 1]`: hands that reach the flop are
  paid their raw equity share of the pot. Every result repeats it and carries a warning; it is
  not a GTO solution.
- Ranges are weights per hand class. Specs follow `ranges` syntax; because JSON objects are
  unordered they are applied in alphabetical order, so avoid overlapping specs. A class whose
  combos have different weights is refused (`UNSUPPORTED_CONFIGURATION`).
- Refused with `UNSUPPORTED_CONFIGURATION`: other variants and formats, more than 2 players,
  streets after preflop, rake above zero, realisation other than `[1, 1]`.
- Messages, in order: `accepted`, one `progress` per `batch_size` iterations (reporting only),
  `result`. They are returned together once the run ends; streaming comes with jobs (M09).
  `job_id` and `solution_id` are derived from the request text, so the same request has the same ids.
- `result.metadata` adds `leaf_model`, `equity` (samples, seed, largest standard error),
  `values_bb` and `convergence.exploitability_bb`. `convergence.status` compares the percent of
  pot with `target_exploitability_percent_pot`, or is `unknown` without a target.
- `result.strategies`: one entry per decision node, depth first: `node`, `player`, `path` (actions
  from the root: `fold`, `check`, `call`, `bet:<bb>`, `raise:<bb>`), `actions` and `frequencies`
  (hand class to probabilities, in the order of `actions`, only for classes in the player's range).
- `status`, `pause`, `resume`, `cancel` are not implemented yet (`UNSUPPORTED_CONFIGURATION`).

## Error codes
`INVALID_REQUEST`, `UNSUPPORTED_SCHEMA_VERSION`, `UNSUPPORTED_CONFIGURATION`, `JOB_NOT_FOUND`,
`CHECKPOINT_CORRUPT`, `INSUFFICIENT_MEMORY`, `INTERNAL`.
