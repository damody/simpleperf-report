mod compare;
mod ffi;
mod frame_graph;
mod html_writer;
mod i18n;
mod mips;
mod model;
mod perf_comm;
mod record_data;
mod source_profile;

use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand};
use log::info;

#[derive(Parser, Debug)]
#[command(
    name = "simpleperf_report",
    about = "Generate HTML flamegraph report from perf.data"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    #[command(flatten)]
    legacy: LegacyArgs,

    /// The reports' language: en-US, zh-TW or zh-CN (default zh-TW)
    #[arg(long, global = true)]
    lang: Option<String>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Generate source-line reports from an MProfiler source profile bundle.
    Source(source_profile::cli::SourceArgs),
    /// Compare recordings (a base and one or more others): the heaviest threads' and
    /// functions' MIPS / MCPS / IPC / CPI.
    Compare(CompareArgs),
}

#[derive(Parser, Debug)]
struct CompareArgs {
    /// The base recording: a perf.data, a folder holding one (an AProfiler recording), or
    /// the JSON `--mips-json` wrote for one
    #[arg(long)]
    base: PathBuf,
    /// A recording compared with the base (as --base); repeat for several
    #[arg(long, required = true)]
    target: Vec<PathBuf>,
    /// The name shown for the base (default: its path)
    #[arg(long = "base-title")]
    base_title: Option<String>,
    /// The names shown for the targets, in --target order; repeat
    #[arg(long = "target-title")]
    target_title: Vec<String>,
    /// Output HTML page
    #[arg(short = 'o', long = "report_path", default_value = "compare.html")]
    report_path: PathBuf,
    /// Also write the comparison as CSV
    #[arg(long)]
    csv: Option<PathBuf>,
    /// Also write the comparison as JSON (`-` for stdout)
    #[arg(long)]
    json: Option<PathBuf>,
    /// Threads compared
    #[arg(long = "top-threads", default_value_t = compare::TOP_THREADS)]
    top_threads: usize,
    /// Functions compared
    #[arg(long = "top-functions", default_value_t = compare::TOP_FUNCTIONS)]
    top_functions: usize,
    /// Symbol file system directory (for perf.data inputs)
    #[arg(long)]
    symfs: Option<String>,
    /// Don't open the page in a browser
    #[arg(long = "no_browser", alias = "no-browser")]
    no_browser: bool,
}

#[derive(Parser, Debug)]
struct LegacyArgs {
    /// Input perf.data file(s)
    #[arg(short = 'i', long = "record_file", default_value = "perf.data")]
    record_files: Vec<String>,

    /// Output HTML report path
    #[arg(short = 'o', long = "report_path", default_value = "report.html")]
    report_path: String,

    /// Min percentage of functions shown in the report
    #[arg(
        long = "min_func_percent",
        alias = "min-func-percent",
        default_value = "0.01"
    )]
    min_func_percent: f64,

    /// Min percentage of callchains shown in the report
    #[arg(
        long = "min_callchain_percent",
        alias = "min-callchain-percent",
        default_value = "0.01"
    )]
    min_callchain_percent: f64,

    /// Don't open report in browser
    #[arg(long = "no_browser", alias = "no-browser")]
    no_browser: bool,

    /// Aggregate samples by thread name instead of thread id
    #[arg(long = "aggregate-by-thread-name")]
    aggregate_by_thread_name: bool,

    /// Show ART interpreter frames
    #[arg(long = "show-art-frames")]
    show_art_frames: bool,

    /// Proguard mapping file(s)
    #[arg(long = "proguard-mapping-file")]
    proguard_mapping_files: Vec<String>,

    /// Trace off-cpu mode
    #[arg(long = "trace-offcpu")]
    trace_offcpu: Option<String>,

    /// Symbol file system directory
    #[arg(long)]
    symfs: Option<String>,

    /// Aggregate threads matching regex
    #[arg(long = "aggregate-threads")]
    aggregate_threads: Vec<String>,

    /// Frame marker: "thread_pattern=func_substring"
    /// Default: UE markers (GameThread, RHIThread, RenderThread)
    #[arg(long = "frame-marker", alias = "frame_marker")]
    frame_markers: Vec<String>,

    /// Disable frame graph analysis
    #[arg(long = "no-frame-graph", alias = "no_frame_graph")]
    no_frame_graph: bool,

    /// Also write every thread's and function's instruction / cycle counts as JSON, the
    /// input `compare` reads without loading the perf.data again
    #[arg(long = "mips-json", alias = "mips_json")]
    mips_json: Option<PathBuf>,
}

fn find_dll_dir() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    let exe_dir = exe.parent().unwrap_or(Path::new("."));
    let cwd = std::env::current_dir().unwrap_or_default();
    // Beside the exe (or its bin/<os>/x86_64/), else the working directory.
    ffi::lib_dir_in(exe_dir)
        .or_else(|| ffi::lib_dir_in(&cwd))
        .unwrap_or(cwd)
}

fn apply_options(lib: &ffi::ReportLib, args: &LegacyArgs) -> Result<()> {
    if args.show_art_frames {
        lib.show_art_frames(true);
    }
    for mapping_file in &args.proguard_mapping_files {
        lib.add_proguard_mapping_file(mapping_file)?;
    }
    if let Some(ref symfs) = args.symfs {
        lib.set_symfs(symfs)?;
    }
    Ok(())
}

fn apply_post_record_options(lib: &ffi::ReportLib, args: &LegacyArgs) -> Result<()> {
    if let Some(ref mode) = args.trace_offcpu {
        lib.set_trace_offcpu_mode(mode)?;
    }
    if !args.aggregate_threads.is_empty() {
        lib.aggregate_threads(&args.aggregate_threads)?;
    }
    Ok(())
}

fn validate_legacy_record_file(path: &Path) -> Result<()> {
    let mut file = std::fs::File::open(path)
        .with_context(|| format!("Failed to read record file '{}'", path.display()))?;
    let mut header = [0u8; 64];
    let bytes_read = std::io::Read::read(&mut file, &mut header)
        .with_context(|| format!("Failed to read record file '{}'", path.display()))?;
    if bytes_read == 0 {
        bail!("record file '{}' is empty", path.display());
    }
    if bytes_read == header.len() && header.iter().all(|&byte| byte == 0) {
        bail!(
            "record file '{}' is not a simpleperf perf.data record: the file header is zeroed. \
This usually means the file is incomplete or is raw Perfetto linux.perf data. \
Use a perf.data produced by 'simpleperf record', or open the corresponding .perfetto-trace in the Perfetto page.",
            path.display()
        );
    }
    Ok(())
}

fn run_legacy(args: LegacyArgs) -> Result<()> {
    let dll_dir = find_dll_dir();
    info!("DLL directory: {:?}", dll_dir);

    let mut record_data = record_data::RecordData::new();

    // Configure frame graph.
    record_data.frame_graph_enabled = !args.no_frame_graph;
    for marker_str in &args.frame_markers {
        if let Some((pattern, func)) = marker_str.split_once('=') {
            record_data
                .frame_markers
                .push((pattern.to_string(), func.to_string()));
        } else {
            eprintln!(
                "Warning: ignoring invalid --frame-marker '{}' (expected 'thread_pattern=func_substring')",
                marker_str
            );
        }
    }

    for record_file in &args.record_files {
        info!("Loading {}", record_file);
        validate_legacy_record_file(Path::new(record_file))?;
        let lib = ffi::ReportLib::new(&dll_dir)
            .with_context(|| format!("Failed to load {}", ffi::REPORT_LIB))?;
        apply_options(&lib, &args)?;
        lib.show_ip_for_unknown_symbol();
        lib.set_record_file(record_file)?;
        apply_post_record_options(&lib, &args)?;
        record_data.load_record_file(&lib)?;
        record_data.read_comm_process_names(Path::new(record_file));
    }

    if args.aggregate_by_thread_name {
        record_data.aggregate_by_thread_name();
    }

    let mips = record_data.mips_report();
    if let Some(path) = &args.mips_json {
        let source = args.record_files.join(", ");
        let counts = record_data.mips_counts(&source);
        std::fs::write(path, serde_json::to_vec_pretty(&counts)?)
            .with_context(|| format!("Failed to write {}", path.display()))?;
        info!("MIPS counts written to '{}'", path.display());
    }
    record_data.limit_percents(args.min_func_percent, args.min_callchain_percent);
    record_data.sort_call_graph_by_function_name();

    let record_info = record_data.gen_record_info();

    let output_path = PathBuf::from(&args.report_path);
    html_writer::write_html(&output_path, &record_info, Some(&mips))?;
    info!("Report generated at '{}'", args.report_path);

    if !args.no_browser {
        let _ = open::that(&output_path);
    }

    Ok(())
}

/// A recording's counts: a `--mips-json` JSON as written, a perf.data loaded.
fn load_counts(path: &Path, symfs: Option<&str>) -> Result<mips::MipsCounts> {
    // A recording folder: its perf.data.
    let folder_data;
    let path = if path.is_dir() {
        folder_data = path.join("perf.data");
        if !folder_data.is_file() {
            anyhow::bail!("{} has no perf.data", path.display());
        }
        folder_data.as_path()
    } else {
        path
    };
    if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("json")) {
        let text = std::fs::read(path)
            .with_context(|| format!("Failed to read {}", path.display()))?;
        return serde_json::from_slice(&text)
            .with_context(|| format!("{} is not a --mips-json file", path.display()));
    }
    validate_legacy_record_file(path)?;
    let lib = ffi::ReportLib::new(&find_dll_dir())
        .with_context(|| format!("Failed to load {}", ffi::REPORT_LIB))?;
    if let Some(symfs) = symfs {
        lib.set_symfs(symfs)?;
    }
    lib.show_ip_for_unknown_symbol();
    let file = path.to_string_lossy();
    lib.set_record_file(&file)?;
    let mut record_data = record_data::RecordData::new();
    record_data.frame_graph_enabled = false;
    record_data.load_record_file(&lib)?;
    record_data.read_comm_process_names(path);
    Ok(record_data.mips_counts(&file))
}

fn run_compare(args: CompareArgs) -> Result<()> {
    let base = load_counts(&args.base, args.symfs.as_deref())?;
    let targets = args
        .target
        .iter()
        .map(|path| load_counts(path, args.symfs.as_deref()))
        .collect::<Result<Vec<_>>>()?;
    let base_input = compare::Input {
        title: args.base_title.clone().unwrap_or_default(),
        counts: &base,
    };
    let target_inputs: Vec<compare::Input> = targets
        .iter()
        .enumerate()
        .map(|(index, counts)| compare::Input {
            title: args.target_title.get(index).cloned().unwrap_or_default(),
            counts,
        })
        .collect();
    let comparison = compare::compare(
        &base_input,
        &target_inputs,
        args.top_threads,
        args.top_functions,
    );
    std::fs::write(&args.report_path, compare::html(&comparison))
        .with_context(|| format!("Failed to write {}", args.report_path.display()))?;
    info!("Comparison written to '{}'", args.report_path.display());
    if let Some(path) = &args.csv {
        std::fs::write(path, compare::csv(&comparison))
            .with_context(|| format!("Failed to write {}", path.display()))?;
    }
    if let Some(path) = &args.json {
        let json = serde_json::to_string_pretty(&comparison)?;
        if path.as_os_str() == "-" {
            println!("{json}");
        } else {
            std::fs::write(path, json)
                .with_context(|| format!("Failed to write {}", path.display()))?;
        }
    }
    if !args.no_browser {
        let _ = open::that(&args.report_path);
    }
    Ok(())
}

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let cli = Cli::parse();
    if let Some(tag) = cli.lang.as_deref() {
        match i18n::Lang::from_tag(tag) {
            Some(lang) => i18n::set_lang(lang),
            None => log::warn!("unknown --lang {tag}: zh-TW"),
        }
    }

    let result = match cli.command {
        Some(Command::Source(args)) => source_profile::cli::run_source_command(args),
        Some(Command::Compare(args)) => run_compare(args),
        None => run_legacy(cli.legacy),
    };

    if let Err(e) = result {
        eprintln!("Error: {:#}", e);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_record_file_with_zeroed_header_before_loading_dll() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/simpleperf_report_tests/zeroed-header-perf.data");
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let mut bytes = vec![0u8; 128];
        bytes.extend_from_slice(&[0x71, 0x23, 0, 0, 0, 0, 0, 0]);
        std::fs::write(&path, bytes).unwrap();

        let err = validate_legacy_record_file(&path).unwrap_err();
        assert!(
            err.to_string().contains("not a simpleperf perf.data"),
            "unexpected error: {err:#}"
        );
    }
}
