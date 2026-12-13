//! An independent check of the vectorised solver. The same spot is written again as a `cfr::Game`
//! that deals hands and cards one by one, with no isomorphism and no sweep; the generic best
//! response must find the same value and exploitability for the strategy read out of the solver.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use cards::{Card, Combo};
use cfr::{best_response_value, expected_value, Game, NodeKind, Strategy, Variant};
use common::{config, solver, spot};
use game_tree::{
    build_postflop_tree, showdown_winner, PostflopConfig, PostflopKind, PostflopNode, PostflopTree,
    Side, SpotRanges, Step,
};
use postflop_solver::PostflopSolver;

#[derive(Clone)]
struct State {
    /// `None` before the hands are dealt.
    hands: Option<[Combo; 2]>,
    node: usize,
    board: Vec<Card>,
}

struct Spot {
    tree: PostflopTree,
    ranges: SpotRanges,
    pot: f64,
}

fn key(node: usize, board: &[Card], hand: Combo) -> String {
    let cards: Vec<String> = board.iter().map(Card::to_string).collect();
    format!("{node}|{}|{hand}", cards.concat())
}

impl Spot {
    fn unseen(&self, state: &State) -> Vec<Card> {
        let hands = state.hands.unwrap();
        Card::all()
            .filter(|&c| {
                !state.board.contains(&c)
                    && !hands[0].cards().contains(c)
                    && !hands[1].cards().contains(c)
            })
            .collect()
    }

    /// A showdown reached before the river still needs cards.
    fn needs_card(&self, state: &State) -> bool {
        match self.tree.node(state.node).unwrap() {
            PostflopNode::Chance { .. } => true,
            PostflopNode::Terminal(t) => t.kind == PostflopKind::Showdown && state.board.len() < 5,
            PostflopNode::Decision(_) => false,
        }
    }
}

impl Game for Spot {
    type State = State;

    fn root(&self) -> State {
        State {
            hands: None,
            node: PostflopTree::ROOT,
            board: self.tree.board().to_vec(),
        }
    }

    fn kind(&self, state: &State) -> NodeKind {
        if state.hands.is_none() || self.needs_card(state) {
            return NodeKind::Chance;
        }
        match self.tree.node(state.node).unwrap() {
            PostflopNode::Decision(d) => NodeKind::Player(d.player.index()),
            _ => NodeKind::Terminal,
        }
    }

    fn utility(&self, state: &State, player: usize) -> f64 {
        let PostflopNode::Terminal(t) = self.tree.node(state.node).unwrap() else {
            panic!("not a leaf")
        };
        let hands = state.hands.unwrap();
        let winner = if t.kind == PostflopKind::Showdown {
            showdown_winner(hands[0], hands[1], &state.board).unwrap()
        } else {
            None
        };
        // Half the starting pot is taken off so the game is zero-sum.
        t.payoffs(winner)[player] - self.pot / 2.0
    }

    fn chance_outcomes(&self, state: &State) -> Vec<(State, f64)> {
        if state.hands.is_none() {
            let mut deals = Vec::new();
            for (a, wa) in self.ranges.reach(Side::Oop) {
                for (b, wb) in self.ranges.reach(Side::Ip) {
                    if !a.cards().intersects(b.cards()) {
                        deals.push(([a, b], wa * wb));
                    }
                }
            }
            let total = self.ranges.compatible_weight();
            return deals
                .into_iter()
                .map(|(hands, w)| {
                    let mut next = state.clone();
                    next.hands = Some(hands);
                    (next, w / total)
                })
                .collect();
        }
        let cards = self.unseen(state);
        let p = 1.0 / cards.len() as f64;
        cards
            .into_iter()
            .map(|card| {
                let mut next = state.clone();
                next.board.push(card);
                if let PostflopNode::Chance { child, .. } = self.tree.node(state.node).unwrap() {
                    next.node = *child;
                }
                (next, p)
            })
            .collect()
    }

    fn num_actions(&self, state: &State) -> usize {
        match self.tree.node(state.node).unwrap() {
            PostflopNode::Decision(d) => d.edges.len(),
            _ => 0,
        }
    }

    fn apply(&self, state: &State, action: usize) -> State {
        let PostflopNode::Decision(d) = self.tree.node(state.node).unwrap() else {
            panic!("not a decision")
        };
        let mut next = state.clone();
        next.node = d.edges[action].1;
        next
    }

    fn info_set(&self, state: &State) -> String {
        let PostflopNode::Decision(d) = self.tree.node(state.node).unwrap() else {
            panic!("not a decision")
        };
        key(
            state.node,
            &state.board,
            state.hands.unwrap()[d.player.index()],
        )
    }
}

/// Read the whole average strategy, every run-out with its real cards.
fn read(
    solver: &PostflopSolver,
    node: usize,
    board: &mut Vec<Card>,
    path: &mut Vec<Step>,
    out: &mut Strategy,
) {
    match solver.tree().node(node).unwrap() {
        PostflopNode::Decision(d) => {
            let here = solver.strategy_at(path, false).unwrap();
            for (combo, probabilities) in here.frequencies {
                out.insert(key(node, board, combo), probabilities);
            }
            for &(action, child) in &d.edges {
                path.push(Step::Action(action));
                read(solver, child, board, path, out);
                path.pop();
            }
        }
        PostflopNode::Chance { child, .. } => {
            for card in Card::all() {
                if !board.contains(&card) {
                    board.push(card);
                    path.push(Step::Deal(card));
                    read(solver, *child, board, path, out);
                    path.pop();
                    board.pop();
                }
            }
        }
        PostflopNode::Terminal(_) => {}
    }
}

fn verify(config: &PostflopConfig, oop: &str, ip: &str, variant: Variant, iterations: u64) {
    let mut s = solver(config, oop, ip, variant);
    s.run(iterations);
    let mut strategy = Strategy::new();
    let mut board = config.board.clone();
    read(
        &s,
        PostflopTree::ROOT,
        &mut board,
        &mut Vec::new(),
        &mut strategy,
    );
    let game = Spot {
        tree: build_postflop_tree(config).unwrap(),
        ranges: spot(config, oop, ip),
        pot: config.pot as f64,
    };
    let ours = s.evaluation();
    // Chips; the pot is 10,000.
    for p in 0..2 {
        let value = expected_value(&game, &strategy, p) + game.pot / 2.0;
        let best = best_response_value(&game, &strategy, p) + game.pot / 2.0;
        assert!((value - ours.value[p]).abs() < 0.5, "{value} {ours:?}");
        assert!(
            (best - ours.best_response[p]).abs() < 0.5,
            "{best} {ours:?}"
        );
    }
}

#[test]
fn river_with_rake() {
    let mut c = config("As 7d 2c 9h 3s", 0.5, 100_000);
    c.rake.percent = 5.0;
    verify(&c, "AK,QQ,T9s:0.5", "AQ,KK,54s", Variant::dcfr(), 30);
}

#[test]
fn river_with_blockers() {
    let c = config("As 7d 2c 9h 3s", 1.0, 100_000);
    verify(&c, "AK,QQ,T9s:0.5", "AQ,KK,54s", Variant::CfrPlus, 30);
}

#[test]
fn turn_with_suit_isomorphism() {
    // Four spades: clubs, diamonds and hearts are interchangeable, so both the storage and the
    // way the strategy is read back depend on renaming suits.
    let c = config("As 7s 2s 9s", 0.5, 100_000);
    verify(&c, "KK,54s", "QQ,87s", Variant::CfrPlus, 20);
}

#[test]
fn turn_with_ranges_that_break_the_symmetry() {
    let c = config("As 7d 2c 9d", 0.75, 100_000);
    verify(&c, "KhQh,JJ", "AJs,88", Variant::dcfr(), 20);
}

#[test]
fn flop_all_in_runs_out_two_cards() {
    // A stack equal to the pot: a called bet is all-in on the flop.
    let c = config("As 7s 2s", 1.0, 10_000);
    verify(&c, "KK", "QsJs,99", Variant::CfrPlus, 3);
}
