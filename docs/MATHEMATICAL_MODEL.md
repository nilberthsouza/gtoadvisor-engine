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

## Regret minimisation (M05, `cfr` crate)

Scope: two-player zero-sum games, perfect recall, full-tree traversal. Nothing here is poker yet;
the preflop solver (issue 19) plugs the M04 tree into the `Game` trait.

- Regret matching: probabilities proportional to positive regrets, uniform when none is positive.
- Updates alternate: one traversal updates player 0, the next player 1. At a node of the updated
  player, the instantaneous regret of action `a` is `pi_other * (v(a) - v(node))`, where `pi_other`
  is the product of the opponent's and chance's reach probabilities.
- Variants, all in one solver:
  - **CFR**: plain accumulation, average strategy weighted by own reach.
  - **CFR+**: regrets floored at zero, average weighted by the iteration number `t`.
  - **DCFR(a, b, g)**: after iteration `t`, positive regrets times `t^a/(t^a+1)`, negative times
    `t^b/(t^b+1)`; average weighted by `t^g`. Default (1.5, 0, 2).
- The strategy that converges is the **average**, not the current one.
- Exploitability = `(BR0(s) + BR1(s)) / 2`, with `BRp` the exact best-response payoff of `p`
  against the strategy `s`. It is zero exactly at equilibrium and is the only convergence measure.
  Units are the game's payoff units; conversion to bb and % of pot belongs to the poker adapter.
- Oracles: Kuhn (value -1/18, one-parameter equilibrium family, 12 information sets) and Leduc
  (reference first-player value about -0.0856, 288 information sets with ranks only). The Leduc
  reference value is the commonly cited figure and was not independently recomputed here.
- Algorithm choice for the preflop solver is still open: it is decided from the benchmarks in
  `docs/BENCHMARKS.md` (not recorded yet) and from exploitability per iteration on Leduc.
