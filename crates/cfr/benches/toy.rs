//! Cost of one iteration on the toy games. Results go to docs/BENCHMARKS.md.

#![allow(missing_docs)] // criterion_group! generates an undocumented function

use cfr::games::{Kuhn, Leduc};
use cfr::{exploitability, Solver, Variant};
use criterion::{criterion_group, criterion_main, Criterion};
use std::hint::black_box;

fn iterations(c: &mut Criterion) {
    for (name, variant) in [
        ("cfr", Variant::Cfr),
        ("cfr_plus", Variant::CfrPlus),
        ("dcfr", Variant::dcfr()),
    ] {
        c.bench_function(&format!("kuhn_iteration_{name}"), |b| {
            let mut solver = Solver::new(Kuhn, variant);
            b.iter(|| solver.iterate());
        });
        c.bench_function(&format!("leduc_iteration_{name}"), |b| {
            let mut solver = Solver::new(Leduc, variant);
            b.iter(|| solver.iterate());
        });
    }
}

fn best_response(c: &mut Criterion) {
    let mut solver = Solver::new(Leduc, Variant::CfrPlus);
    solver.run(100);
    let average = solver.average_strategy();
    c.bench_function("leduc_exploitability", |b| {
        b.iter(|| black_box(exploitability(&Leduc, &average)));
    });
}

criterion_group!(benches, iterations, best_response);
criterion_main!(benches);
