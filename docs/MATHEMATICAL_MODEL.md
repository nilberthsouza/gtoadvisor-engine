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
