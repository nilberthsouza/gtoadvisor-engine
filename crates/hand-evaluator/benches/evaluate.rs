//! Baseline speed of the exact evaluator. Record results in docs/BENCHMARKS.md.

#![allow(missing_docs)] // criterion_group! generates an undocumented function

use cards::{Card, Deck};
use criterion::{criterion_group, criterion_main, Criterion};
use engine_core::EngineRng;
use hand_evaluator::evaluate_valid;
use std::hint::black_box;

fn evaluate_benchmarks(c: &mut Criterion) {
    let mut rng = EngineRng::new(42);
    let mut deck = Deck::new();
    let hands: Vec<[Card; 7]> = (0..1024)
        .map(|_| {
            deck.shuffle(&mut rng);
            let mut h = [deck.remaining()[0]; 7];
            h.copy_from_slice(&deck.remaining()[..7]);
            h
        })
        .collect();

    c.bench_function("evaluate_7_cards_x1024", |b| {
        b.iter(|| {
            let mut acc = 0u32;
            for h in &hands {
                acc = acc.wrapping_add(evaluate_valid(black_box(h)).value());
            }
            black_box(acc)
        });
    });
}

criterion_group!(benches, evaluate_benchmarks);
criterion_main!(benches);
