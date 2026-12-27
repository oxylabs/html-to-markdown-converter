//! Instruction counts of `convert` under Valgrind, with gungraun, for the CI regression gate.
//!
//! Linux only, with Valgrind and the matching `gungraun-runner` installed:
//! `cargo bench -p html-to-markdown-converter --bench instructions`.

#[cfg(target_os = "linux")]
mod linux {
    use std::hint::black_box;

    use fixture_runner::inputs;
    use gungraun::{library_benchmark, library_benchmark_group};
    use html_to_markdown_converter::{Conversion, Error, Mode, Options, convert};

    fn input(name: &str) -> String {
        inputs::small_by_name(name)
    }

    fn run(html: &str, mode: Mode) -> Result<Conversion, Error> {
        black_box(convert(black_box(html), &Options::new().with_mode(mode)))
    }

    #[library_benchmark(setup = input)]
    #[bench::article_10k("article-10k")]
    #[bench::article_100k("article-100k")]
    #[bench::nested_div_1k("nested-div-1k")]
    #[bench::unclosed_b_10k("unclosed-b-10k")]
    #[bench::nested_list_1k("nested-list-1k")]
    #[bench::table_1k_rows("table-1k-rows")]
    #[bench::text_100k("text-100k")]
    fn full(html: String) -> Result<Conversion, Error> {
        run(&html, Mode::Full)
    }

    #[library_benchmark(setup = input)]
    #[bench::article_10k("article-10k")]
    #[bench::article_100k("article-100k")]
    #[bench::nested_div_1k("nested-div-1k")]
    #[bench::unclosed_b_10k("unclosed-b-10k")]
    #[bench::nested_list_1k("nested-list-1k")]
    #[bench::table_1k_rows("table-1k-rows")]
    #[bench::text_100k("text-100k")]
    fn llm(html: String) -> Result<Conversion, Error> {
        run(&html, Mode::Llm)
    }

    library_benchmark_group!(name = convert_group, benchmarks = [full, llm]);
}

#[cfg(target_os = "linux")]
use linux::convert_group;

#[cfg(target_os = "linux")]
gungraun::main!(library_benchmark_groups = convert_group);

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("instruction counts are measured on Linux only");
}
