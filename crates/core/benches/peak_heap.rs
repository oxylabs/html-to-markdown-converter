//! Peak heap of `convert` per input and mode, measured with a counting global allocator.
//!
//! `cargo bench -p html-to-markdown-converter --bench peak_heap` (add `--features bench` to measure
//! the parse stage on its own). Set `HTM_BENCH_PAGES` to a
//! directory of HTML files to add real pages.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use fixture_runner::inputs;
use html_to_markdown_converter::{Mode, Options, convert};

struct Counting;

static CURRENT: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

// SAFETY: every call is forwarded unchanged to the system allocator; only byte counts are kept.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract, which `System` shares.
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            let now = CURRENT.fetch_add(layout.size(), Relaxed) + layout.size();
            PEAK.fetch_max(now, Relaxed);
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller upholds `GlobalAlloc::dealloc`'s contract, which `System` shares.
        unsafe { System.dealloc(ptr, layout) };
        CURRENT.fetch_sub(layout.size(), Relaxed);
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract, which `System` shares.
        let new = unsafe { System.realloc(ptr, layout, new_size) };
        if !new.is_null() {
            if new_size >= layout.size() {
                let grown = new_size - layout.size();
                let now = CURRENT.fetch_add(grown, Relaxed) + grown;
                PEAK.fetch_max(now, Relaxed);
            } else {
                CURRENT.fetch_sub(layout.size() - new_size, Relaxed);
            }
        }
        new
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() {
    println!(
        "{:<24} {:>5} {:>12} {:>14} {:>9} {:>9}",
        "input", "mode", "input bytes", "peak heap", "× input", "parse ×"
    );
    for input in inputs::standard().into_iter().chain(inputs::local_pages()) {
        let parse_ratio = parse_peak(&input.html).map_or("-".to_owned(), |parse| {
            format!("{:.2}", parse as f64 / input.html.len().max(1) as f64)
        });
        for mode in [Mode::Llm, Mode::Full] {
            let options = Options::new().with_mode(mode);
            let peak = peak(|| convert(&input.html, &options));
            let ratio = peak as f64 / input.html.len().max(1) as f64;
            println!(
                "{:<24} {:>5} {:>12} {:>14} {:>9.2} {:>9}",
                input.name,
                mode.as_str(),
                input.html.len(),
                peak,
                ratio,
                parse_ratio
            );
        }
    }
}

/// The most heap `run` held at once, its result included.
fn peak<T>(run: impl FnOnce() -> T) -> usize {
    let base = CURRENT.load(Relaxed);
    PEAK.store(base, Relaxed);
    let result = run();
    let peak = PEAK.load(Relaxed).saturating_sub(base);
    drop(result);
    peak
}

/// The peak heap of the parse stage alone (with `--features bench`).
#[cfg(feature = "bench")]
fn parse_peak(html: &str) -> Option<usize> {
    Some(peak(|| html_to_markdown_converter::bench::parse(html, 512)))
}

#[cfg(not(feature = "bench"))]
fn parse_peak(_: &str) -> Option<usize> {
    None
}
