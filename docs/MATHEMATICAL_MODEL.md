# Mathematical model (outline)

Filled in before each solver milestone; nothing here is implemented.

- Units: chips are integers internally; the contract speaks in big blinds with at most 3 decimals.
- Equity: win + tie share over all valid runouts and combos, respecting card removal. Monte Carlo
  reports sample size, seed and confidence interval. Equity is not a strategy.
- Solving target: Nash equilibrium of two-player zero-sum games. With rake the game is general-sum
  and with 3+ players CFR has no equilibrium guarantee; such results must carry a warning.
- Convergence: measured by exploitability (best-response value, as % of pot and bb), never by
  iteration count alone. A run is `converged` only if it meets the requested target.
- Algorithm choice (CFR, CFR+, DCFR, MCCFR): decided in M05 from benchmarks on toy games with
  known solutions (Kuhn, Leduc).

## Equity (implemented in M03)

Details, estimators and validation: `docs/RANGES_AND_EQUITY.md`.

- For players `1..n` with ranges `R_i` (weights `w_i(c)` per combo `c`) and a partial board `B`,
  the distribution of deals is proportional to `prod_i w_i(c_i)` over assignments with all hole
  cards and board cards distinct, times a uniform choice of the missing board cards.
- Player `i`'s equity is `E[ 1/m if i is among the m best hands, else 0 ]` under that distribution.
  Win and tie probabilities are reported separately.
- The Monte Carlo estimator averages that share over independent deals; its standard error is the
  sample standard error and the 95% interval is `mean +/- 1.96 se`.
- Equity is a showdown share against a fixed range. It ignores betting, position and folding, so
  it is not a GTO strategy and not an EV.
