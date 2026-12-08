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

## Error codes
`INVALID_REQUEST`, `UNSUPPORTED_SCHEMA_VERSION`, `UNSUPPORTED_CONFIGURATION`, `JOB_NOT_FOUND`,
`CHECKPOINT_CORRUPT`, `INSUFFICIENT_MEMORY`, `INTERNAL`.
