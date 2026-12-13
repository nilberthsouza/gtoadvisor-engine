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
`accepted`, `progress`, `result` (status `completed` or `partial`), `status`, `error`,
`estimate` (postflop dry run).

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
  rake above zero, realisation other than `[1, 1]`.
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

## Postflop dry run (M06)
A `solve` request whose `configuration` has `dry_run` examines a heads-up postflop spot without
solving it and answers with one `estimate` message. Example:
`contract/examples/solve.postflop.dry_run.request.json`. No job is created.

- `game`: `variant` `NLHE`, `format` `cash`, `players` 2, `pot`, `effective_stack` or `spr` (both
  only if they agree to the chip), `rake` (`percent`, `cap` or `null`).
- `configuration`: `dry_run` `true`, `street`, `board`, `oop_position`, `ip_position`,
  `previous_aggressor` (`"oop"`, `"ip"` or `null`), `streets` (one per street to the river: `oop`,
  `ip`, `allow_donk`, `merge_tolerance`, `all_in_below_spr`), `ranges` (`oop`, `ip`: spec to
  weight), `max_nodes`, `memory_budget_mb`.
- Stricter than the rest of the contract: an unknown field in `game` or `configuration` is
  `INVALID_REQUEST`, and nullable fields must be written.
- `estimate`: `config_hash`, `canonical`, `effective_stack`, `spr`, `texture`, `nodes`,
  `decision_nodes`, `coverage` (`full`), `boards` and `boards_without_isomorphism` per street,
  `information_sets`, `memory_bytes`, `memory_bytes_without_isomorphism`.
- The hash is FNV-1a of the canonical form. It ignores key order, how ranges and stacks are
  written, flop card order, size order, `max_nodes` and `memory_budget_mb`.
- `3+` players is `UNSUPPORTED_CONFIGURATION`; a spot over budget is `INSUFFICIENT_MEMORY`.

Presets: `gtoadvisor-engine preset <small|standard|large|geometric> <srp|3bet|4bet> <depth bb>`
prints the explicit values of a flop spot; add `variant`, `board`, `ranges` and the limits.

## Postflop solve (M07, heads-up only)
The dry run's `game` and `configuration` without `dry_run`, plus the fields below. Example:
`contract/examples/solve.postflop.request.json`. Method and limits: `POSTFLOP_SOLVER.md`.

- `iterations` and `seed` are required. `batch_size` (default: a tenth of `iterations`),
  `target_exploitability_percent_pot` and `algorithm` (default `dcfr`) are optional. A dry run
  accepts and ignores them.
- `memory_budget_mb` is enforced before allocating (`INSUFFICIENT_MEMORY`).
- `precision` (`single`, default, or `compact`), `threads` (at least 1; never changes a result)
  and `card_buckets` (`flop`, `turn`, `river`: most buckets on that street) are optional. A dry run
  honours `precision` and `card_buckets` in `memory_bytes` and also reports
  `memory_bytes_compact`. Abstraction is declared in `warnings`; `coverage` adds `precision` and
  `card_buckets`.
- `nodes`: decision nodes to report, each `{"path": [...], "ev": true|false}`. Path steps are
  `"check"`, `"fold"`, `"call"`, `"bet:<bb>"`, `"raise:<bb>"` (total on the street) and
  `"deal:<card>"` for a turn or river card. Without `nodes`: every decision of the starting
  street, no `ev`. A path that does not end at a decision refuses the request before solving.
- Messages: `accepted`; one `progress` per batch with `exploitability_percent_pot` and
  `exploitability_bb`; `result`. As for preflop they are returned together (streaming is M09).
- `result.strategies`: `player` (position), `path`, `board`, `actions`, `frequencies` (combo to
  probabilities) and, when asked, `ev_bb` (combo to value of each action, never estimated).
- `result.metadata`: `values_bb` (OOP, IP), `convergence`, and `coverage` with `run_outs`
  (`full`), `boards` per street, `nodes_listed` and `decision_nodes`.
- A run stopped before its iterations and target has status `partial`. Only the library exposes
  that hook for now; cancel arrives with jobs (M09).

### Batches
`configuration.batch` takes exactly one of:

- `boards`: `{"list": [[cards], ...]}` or `{"count": n, "seed": s, "suits": ..., "paired": ...}`
  (distinct random boards of the street's length; the texture is that of the flop), with
  `configuration.board` empty.
- `sweep`: one of `effective_stack` (bb list), `rake_percent` (list) or `streets` (list of
  `streets` arrays).

Up to 200 items. Each has its own `accepted`, `progress` and `result` (own `solution_id` and
convergence), all tagged `item`: `index`, `total` and `board` or `parameter` and `value`. A failed
item yields an `error` with its `item` and the rest still run; if all fail, the request fails.

## Error codes
`INVALID_REQUEST`, `UNSUPPORTED_SCHEMA_VERSION`, `UNSUPPORTED_CONFIGURATION`, `JOB_NOT_FOUND`,
`CHECKPOINT_CORRUPT`, `INSUFFICIENT_MEMORY`, `INTERNAL`.
