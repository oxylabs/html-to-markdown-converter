//! Wall-clock time of `convert` per input and mode, with criterion.
//!
//! `cargo bench -p html-to-markdown-converter --bench convert` (add `--features bench` to time
//! the parse stage on its own). Set `HTM_BENCH_PAGES` to a directory of HTML files to add
//! real pages.

use std::hint::black_box;

use criterion::{BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use fixture_runner::inputs;
use html_to_markdown_converter::{Mode, Options, convert};

fn convert_benches(c: &mut Criterion) {
    let mut group = c.benchmark_group("convert");
    for input in inputs::standard().into_iter().chain(inputs::local_pages()) {
        group.throughput(Throughput::Bytes(input.html.len() as u64));
        for mode in [Mode::Llm, Mode::Full] {
            let options = Options::new().with_mode(mode);
            group.bench_with_input(
                BenchmarkId::new(mode.as_str(), &input.name),
                &input.html,
                |b, html| {
                    b.iter(|| convert(black_box(html), &options));
                },
            );
        }
    }
    group.finish();
}

/// The parse stage alone (with `--features bench`), next to the whole conversion above.
#[cfg(feature = "bench")]
fn stage_benches(c: &mut Criterion) {
    let mut group = c.benchmark_group("parse");
    for input in inputs::standard().into_iter().chain(inputs::local_pages()) {
        group.throughput(Throughput::Bytes(input.html.len() as u64));
        group.bench_with_input(
            BenchmarkId::from_parameter(&input.name),
            &input.html,
            |b, html| {
                b.iter(|| html_to_markdown_converter::bench::parse(black_box(html), 512));
            },
        );
    }
    group.finish();
}

#[cfg(not(feature = "bench"))]
fn stage_benches(_: &mut Criterion) {}

criterion_group!(benches, convert_benches, stage_benches);
criterion_main!(benches);
