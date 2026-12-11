//! Benchmark harness smoke test. Real results are recorded in docs/BENCHMARKS.md.

#![allow(missing_docs)] // criterion_group! generates an undocumented function

use criterion::{criterion_group, criterion_main, Criterion};
use engine_core::EngineRng;
use std::hint::black_box;

fn rng_throughput(c: &mut Criterion) {
    c.bench_function("rng_next_u64", |b| {
        let mut rng = EngineRng::new(42);
        b.iter(|| black_box(rng.next_u64()));
    });
    c.bench_function("rng_shuffle_52", |b| {
        let mut rng = EngineRng::new(42);
        let mut deck: Vec<u8> = (0..52).collect();
        b.iter(|| {
            rng.shuffle(&mut deck);
            black_box(&deck);
        });
    });
}

criterion_group!(benches, rng_throughput);
criterion_main!(benches);
