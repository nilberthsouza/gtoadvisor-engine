# CLAUDE.md

## Project
GTOAdvisor Engine

## Purpose
Local poker simulation and solving engine (equity, preflop and postflop solvers).

## Architecture
Cargo workspace of small crates; JSON contract over a CLI; resumable checkpointed jobs.
No dependency on the frontend repository.

## Stack
Rust stable, serde, cargo test, property tests, benchmarks.

## Rules
- Read the relevant documentation before implementation.
- Write acceptance tests before implementing features; run them before and after.
- Never skip regression tests.
- Solver features need mathematical invariants, deterministic tests and benchmarks.
- Update feature-log/FEATURES.md.
- Preserve architectural boundaries; never put the solver in one module.
- Equity is not GTO; a finished run is not a converged solution.
- No unauthorized proprietary data or assets.

## Documentation
docs/ (ARCHITECTURE, MATHEMATICAL_MODEL, SIMULATION_ROADMAP, API_CONTRACT, BENCHMARKS,
LEGAL_AND_IP), milestones/

## Current Milestone
M00 — Rust foundation (not started)

## Last Activity
2026-12-08: planning documents and draft contract 1.0.

## Next Activity
Engine M00: workspace, errors, serialization, seeded RNG, CI (after the app phase, or on request).

## Next Task Complexity
PEQUENA VITORIA
