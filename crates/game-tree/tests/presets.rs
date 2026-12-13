//! Presets expand to explicit values that build.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use betting_model::{RakeConfig, SizeSpec};
use cards::Card;
use game_tree::presets::{
    geometric_fraction, stack_for_spr, PotType, SizingProfile, STACK_DEPTHS_BB,
};
use game_tree::{build_postflop_tree, PostflopConfig, Seat};
use poker_core::{Position, Street};

#[test]
fn pot_and_stack_come_from_the_preflop_sizes() {
    assert_eq!(
        PotType::SingleRaised.pot_and_stack(100).unwrap(),
        (5500, 97_500)
    );
    assert_eq!(
        PotType::ThreeBet.pot_and_stack(100).unwrap(),
        (16_500, 92_000)
    );
    assert_eq!(
        PotType::FourBet.pot_and_stack(40).unwrap(),
        (44_500, 18_000)
    );
    assert!(PotType::FourBet.pot_and_stack(22).is_err());
}

#[test]
fn spr_and_geometric_sizing() {
    assert_eq!(stack_for_spr(5500, 4.0).unwrap(), 22_000);
    assert!(stack_for_spr(5500, 0.0).is_err());
    assert!(stack_for_spr(5500, f64::NAN).is_err());
    // Pot 10, stack 130: the pot grows 27 times over three streets, so each bet is pot sized.
    let f = geometric_fraction(10_000, 130_000, 3).unwrap();
    assert!((f - 1.0).abs() < 1e-9, "{f}");
    assert!(geometric_fraction(10_000, 130_000, 4).is_err());
}

#[test]
fn every_preset_combination_builds_a_tree() {
    let board: Vec<Card> = ["As", "7d", "2c"]
        .iter()
        .map(|c| c.parse().unwrap())
        .collect();
    for pot_type in PotType::ALL {
        for depth in STACK_DEPTHS_BB {
            let (pot, stack) = pot_type.pot_and_stack(depth).unwrap();
            for profile in SizingProfile::ALL {
                let config = PostflopConfig {
                    street: Street::Flop,
                    board: board.clone(),
                    pot,
                    big_blind: 1000,
                    oop: Seat {
                        position: Position::Bb,
                        stack,
                    },
                    ip: Seat {
                        position: Position::Btn,
                        stack,
                    },
                    previous_aggressor: None,
                    streets: profile.streets(pot, stack, 3).unwrap(),
                    rake: RakeConfig::none(),
                    max_nodes: 2_000_000,
                };
                let tree = build_postflop_tree(&config).unwrap();
                assert!(tree.decision_count() > 0, "{}", profile.name());
            }
        }
    }
}

#[test]
fn geometric_profile_states_its_fraction() {
    let streets = SizingProfile::Geometric
        .streets(10_000, 130_000, 3)
        .unwrap();
    assert!(matches!(
        streets[0].oop.sizes[0][0],
        SizeSpec::PotFraction(f) if (f - 1.0).abs() < 1e-9
    ));
}
