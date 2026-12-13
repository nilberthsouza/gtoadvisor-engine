//! Preflop tree construction: small trees counted by hand, chip accounting at the leaves, and a
//! replay of every path through the rules engine.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{legal_actions, BettingConfig, RakeConfig, SizeSpec};
use engine_core::ErrorCode;
use game_tree::{build_preflop_tree, GameTree, Node, NodeId, PreflopConfig, TerminalKind};
use poker_core::{Action, BettingState, Phase};
use Action::{Call, Check, Fold, Raise};

fn jam_only(limp: bool) -> BettingConfig {
    BettingConfig {
        sizes: vec![vec![SizeSpec::AllIn]],
        max_aggressions: 4,
        always_all_in: false,
        all_in_stack_fraction: None,
        allow_open_limp: limp,
    }
}

fn config(stacks: Vec<u64>, betting: BettingConfig) -> PreflopConfig {
    PreflopConfig {
        stacks,
        small_blind: 500,
        big_blind: 1000,
        ante: 0,
        betting,
        rake: RakeConfig::none(),
        max_nodes: 100_000,
    }
}

fn leaf(tree: &GameTree, path: &[Action]) -> game_tree::TerminalNode {
    match tree.node(tree.find(path).unwrap()).unwrap() {
        Node::Terminal(t) => t.clone(),
        Node::Decision(_) => panic!("{path:?} is not a leaf"),
    }
}

#[test]
fn heads_up_jam_or_fold_has_five_nodes() {
    // Button: fold or jam. Big blind: fold or call. 2 decisions and 3 leaves.
    let tree = build_preflop_tree(&config(vec![2000, 2000], jam_only(false))).unwrap();
    assert_eq!(
        (tree.len(), tree.decision_count(), tree.terminal_count()),
        (5, 2, 3)
    );
    assert_eq!(leaf(&tree, &[Fold]).kind, TerminalKind::Fold { winner: 1 });
    assert_eq!(
        leaf(&tree, &[Raise(2000), Fold]).kind,
        TerminalKind::Fold { winner: 0 }
    );
    let showdown = leaf(&tree, &[Raise(2000), Call]);
    assert_eq!(showdown.kind, TerminalKind::AllInShowdown);
    assert_eq!(
        (showdown.pot, showdown.contributions.clone()),
        (4000, vec![2000, 2000])
    );
}

#[test]
fn heads_up_with_limping_has_ten_nodes() {
    let tree = build_preflop_tree(&config(vec![2000, 2000], jam_only(true))).unwrap();
    assert_eq!(
        (tree.len(), tree.decision_count(), tree.terminal_count()),
        (10, 4, 6)
    );
    // Limp and check: both still have chips, so play continues on the flop.
    let flop = leaf(&tree, &[Call, Check]);
    assert_eq!(flop.kind, TerminalKind::Flop);
    assert_eq!((flop.pot, flop.contributions), (2000, vec![1000, 1000]));
    assert_eq!(
        leaf(&tree, &[Call, Raise(2000), Fold]).kind,
        TerminalKind::Fold { winner: 1 }
    );
    assert_eq!(
        leaf(&tree, &[Call, Raise(2000), Call]).kind,
        TerminalKind::AllInShowdown
    );
    assert_eq!(
        leaf(&tree, &[Raise(2000), Fold]).kind,
        TerminalKind::Fold { winner: 0 }
    );
    // The tree is addressable by path, and impossible paths are not found.
    assert!(tree.find(&[Check]).is_none());
    assert!(tree.find(&[Fold, Fold]).is_none());
    assert_eq!(tree.find(&[]), Some(GameTree::ROOT));
}

#[test]
fn three_handed_jam_or_fold_has_thirteen_nodes() {
    // Players are Btn, Sb, Bb with 2000 each. Counted by hand: 6 decisions and 7 leaves.
    let tree = build_preflop_tree(&config(vec![2000; 3], jam_only(false))).unwrap();
    assert_eq!(
        (tree.len(), tree.decision_count(), tree.terminal_count()),
        (13, 6, 7)
    );
    // Everyone folds to the big blind.
    let walk = leaf(&tree, &[Fold, Fold]);
    assert_eq!(walk.kind, TerminalKind::Fold { winner: 2 });
    assert_eq!(walk.contributions, vec![0, 500, 500]);
    assert_eq!(walk.live, vec![false, false, true]);
    // Button jams, small blind and big blind both call: three players all in.
    let all = leaf(&tree, &[Raise(2000), Call, Call]);
    assert_eq!((all.kind, all.pot), (TerminalKind::AllInShowdown, 6000));
}

#[test]
fn fold_payoffs_conserve_chips_except_rake() {
    let mut cfg = config(vec![2000; 3], jam_only(false));
    let tree = build_preflop_tree(&cfg).unwrap();
    let t = leaf(&tree, &[Fold, Fold]);
    assert_eq!(t.fold_payoffs().unwrap(), vec![0, -500, 500]);
    assert!(leaf(&tree, &[Raise(2000), Call, Call])
        .fold_payoffs()
        .is_none());

    // With rake taken even on preflop folds, the payoffs sum to minus the rake.
    cfg.rake = RakeConfig {
        percent: 5.0,
        cap: None,
        no_flop_no_drop: false,
    };
    let tree = build_preflop_tree(&cfg).unwrap();
    let t = leaf(&tree, &[Fold, Fold]);
    assert_eq!(t.rake, 50); // 5% of 1000: half the big blind was not called
    let payoffs = t.fold_payoffs().unwrap();
    assert_eq!(payoffs.iter().sum::<i64>(), -50);

    // No flop, no drop: preflop folds pay no rake, but an all-in showdown does.
    cfg.rake = RakeConfig {
        percent: 5.0,
        cap: Some(100),
        no_flop_no_drop: true,
    };
    let tree = build_preflop_tree(&cfg).unwrap();
    assert_eq!(leaf(&tree, &[Fold, Fold]).rake, 0);
    assert_eq!(leaf(&tree, &[Raise(2000), Call, Call]).rake, 100); // 5% of 6000 = 300, capped
}

fn realistic() -> PreflopConfig {
    PreflopConfig {
        stacks: vec![100_000, 100_000],
        small_blind: 500,
        big_blind: 1000,
        ante: 0,
        betting: BettingConfig {
            sizes: vec![
                vec![SizeSpec::Multiple(2.5)],
                vec![SizeSpec::Multiple(3.0)],
                vec![SizeSpec::Multiple(2.2)],
            ],
            max_aggressions: 4,
            always_all_in: true,
            all_in_stack_fraction: Some(0.7),
            allow_open_limp: true,
        },
        rake: RakeConfig {
            percent: 5.0,
            cap: Some(3000),
            no_flop_no_drop: true,
        },
        max_nodes: 100_000,
    }
}

#[test]
fn a_hundred_big_blind_tree_is_consistent() {
    let tree = build_preflop_tree(&realistic()).unwrap();
    tree.check().unwrap();
    assert!(
        tree.decision_count() > 10 && tree.len() < 2000,
        "{} nodes",
        tree.len()
    );
    let mut leaves = 0;
    for id in 0..tree.len() {
        if let Some(Node::Terminal(t)) = tree.node(id) {
            leaves += 1;
            assert_eq!(t.contributions.iter().sum::<u64>(), t.pot);
            if matches!(t.kind, TerminalKind::Fold { .. }) {
                assert_eq!(t.rake, 0, "no flop, no drop");
                assert_eq!(t.fold_payoffs().unwrap().iter().sum::<i64>(), 0);
            }
            // At most one player can still be in unless the hand goes on or to showdown.
            let live = t.live.iter().filter(|&&l| l).count();
            match t.kind {
                TerminalKind::Fold { winner } => assert!(live == 1 && t.live[winner]),
                _ => assert!(live >= 2),
            }
        }
    }
    assert_eq!(leaves, tree.terminal_count());
}

fn replay(
    tree: &GameTree,
    id: NodeId,
    state: &BettingState,
    cfg: &PreflopConfig,
    leaves: &mut usize,
) {
    match tree.node(id).unwrap() {
        Node::Decision(d) => {
            assert_eq!(state.phase(), Phase::Betting);
            assert_eq!(d.player, state.to_act());
            assert_eq!((d.pot, d.to_call), (state.pot(), state.to_call()));
            let expected = legal_actions(state, &cfg.betting).unwrap();
            let offered: Vec<Action> = d.edges.iter().map(|e| e.0).collect();
            assert_eq!(offered, expected);
            for &(action, child) in &d.edges {
                let mut next = state.clone();
                next.apply(action).unwrap();
                replay(tree, child, &next, cfg, leaves);
            }
        }
        Node::Terminal(t) => {
            *leaves += 1;
            assert_ne!(state.phase(), Phase::Betting);
            let mut spent: Vec<u64> = cfg
                .stacks
                .iter()
                .zip(state.players())
                .map(|(&s, p)| s - p.stack)
                .collect();
            if let Phase::Complete(winner) = state.phase() {
                let mut others = spent.clone();
                others.remove(winner);
                spent[winner] = spent[winner].min(others.into_iter().max().unwrap_or(0));
            }
            assert_eq!(t.pot, spent.iter().sum::<u64>());
            assert_eq!(t.contributions, spent);
            state.check_invariants().unwrap();
        }
    }
}

#[test]
fn every_path_replays_through_the_rules_engine() {
    for cfg in [realistic(), config(vec![2000; 3], jam_only(true)), {
        let mut c = realistic();
        c.ante = 100;
        c.stacks = vec![50_000, 20_000];
        c
    }] {
        let tree = build_preflop_tree(&cfg).unwrap();
        let root = BettingState::new_preflop_with_ante(
            &cfg.stacks,
            cfg.small_blind,
            cfg.big_blind,
            cfg.ante,
        )
        .unwrap();
        let mut leaves = 0;
        replay(&tree, GameTree::ROOT, &root, &cfg, &mut leaves);
        assert_eq!(leaves, tree.terminal_count());
    }
}

#[test]
fn antes_are_in_the_pot_and_the_contributions() {
    let mut cfg = realistic();
    cfg.ante = 100;
    let tree = build_preflop_tree(&cfg).unwrap();
    let Node::Decision(root) = tree.node(GameTree::ROOT).unwrap() else {
        panic!("root is a decision")
    };
    assert_eq!(root.pot, 200 + 1500);
    let folded = leaf(&tree, &[Fold]);
    assert_eq!(
        (folded.pot, folded.contributions.clone()),
        (1200, vec![600, 600])
    );
    assert_eq!(folded.fold_payoffs().unwrap(), vec![-600, 600]);
}

#[test]
fn building_is_deterministic() {
    assert_eq!(
        build_preflop_tree(&realistic()).unwrap(),
        build_preflop_tree(&realistic()).unwrap()
    );
}

#[test]
fn oversized_trees_and_bad_configs_are_refused() {
    let mut cfg = realistic();
    cfg.max_nodes = 5;
    assert_eq!(
        build_preflop_tree(&cfg).unwrap_err().code,
        ErrorCode::UnsupportedConfiguration
    );

    let mut cfg = realistic();
    cfg.betting.sizes.clear();
    assert_eq!(
        build_preflop_tree(&cfg).unwrap_err().code,
        ErrorCode::InvalidRequest
    );

    let mut cfg = realistic();
    cfg.stacks = vec![100_000];
    assert_eq!(
        build_preflop_tree(&cfg).unwrap_err().code,
        ErrorCode::InvalidRequest
    );

    let mut cfg = realistic();
    cfg.rake.percent = 150.0;
    assert_eq!(
        build_preflop_tree(&cfg).unwrap_err().code,
        ErrorCode::InvalidRequest
    );
}

#[test]
fn a_short_stack_does_not_break_the_tree() {
    // The small blind cannot cover the big blind: only a handful of nodes, still consistent.
    let tree = build_preflop_tree(&config(vec![300, 100_000], jam_only(true))).unwrap();
    tree.check().unwrap();
}
