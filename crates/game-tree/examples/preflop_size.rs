//! Size and build time of preflop trees for 2, 3 and 6 players (issue 50).
//!
//! `cargo run --release -p game-tree --example preflop_size`

use betting_model::{BettingConfig, RakeConfig, SizeSpec};
use game_tree::{build_preflop_tree, GameTree, Node, PreflopConfig};
use std::mem::size_of;
use std::time::Instant;

const LIMIT: usize = 3_000_000;

/// Bytes the finished tree holds: the nodes and what they point to.
fn bytes(tree: &GameTree) -> usize {
    (0..tree.len())
        .map(|id| {
            size_of::<Node>()
                + match tree.node(id) {
                    Some(Node::Decision(d)) => {
                        d.edges.capacity() * size_of::<(poker_core::Action, usize)>()
                    }
                    Some(Node::Terminal(t)) => {
                        t.contributions.capacity() * size_of::<u64>() + t.live.capacity()
                    }
                    None => 0,
                }
        })
        .sum()
}

fn main() {
    let sizes = [
        (
            "one size, 4 raises",
            vec![vec![SizeSpec::Multiple(2.5)], vec![SizeSpec::Multiple(3.0)]],
            4,
            false,
        ),
        (
            "two sizes + all-in, limps",
            vec![
                vec![
                    SizeSpec::Multiple(2.5),
                    SizeSpec::Multiple(3.5),
                    SizeSpec::AllIn,
                ],
                vec![SizeSpec::Multiple(3.0), SizeSpec::AllIn],
            ],
            4,
            true,
        ),
    ];
    for (name, levels, max_aggressions, limp) in sizes {
        for players in [2, 3, 6] {
            let config = PreflopConfig {
                stacks: vec![100_000; players],
                small_blind: 500,
                big_blind: 1000,
                ante: 0,
                betting: BettingConfig {
                    sizes: levels.clone(),
                    max_aggressions,
                    always_all_in: false,
                    all_in_stack_fraction: Some(0.67),
                    allow_open_limp: limp,
                },
                rake: RakeConfig::none(),
                max_nodes: LIMIT,
            };
            let start = Instant::now();
            match build_preflop_tree(&config) {
                Ok(tree) => println!(
                    "{name}, {players} players: {} nodes, {:.2} s, {} MB ({} bytes per node)",
                    tree.len(),
                    start.elapsed().as_secs_f64(),
                    bytes(&tree) >> 20,
                    bytes(&tree) / tree.len()
                ),
                Err(e) => println!(
                    "{name}, {players} players: {} ({:.2} s)",
                    e.message,
                    start.elapsed().as_secs_f64()
                ),
            }
        }
    }
}
