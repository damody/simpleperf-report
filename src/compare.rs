//! Recordings compared (`simpleperf_report compare`): the heaviest threads and functions
//! of a base recording and one or more targets, each recording's MIPS, MCPS, IPC and CPI
//! and every target's difference from the base.
//!
//! - Threads match by `thread · process` (pids and tids differ between runs; threads of
//!   one name in a process are added up), functions by `function [module]` (an unknown
//!   symbol is named by its module and address, as the report shows it). A thread a
//!   recording has without its process (an old `--mips-json`, a process not named) takes
//!   the one process that thread name has in the others.
//! - Load: cycles per second (MCPS) when every recording has a cycle event, else
//!   instructions per second (MIPS); per second because the recordings can be of
//!   different lengths, cycles because they are the CPU time a thread used whatever it
//!   executed. The rows are the heaviest by all recordings' load added up.
//! - MIPS / MCPS = the sampled count ÷ the recording's seconds ÷ 10^6 (as the report):
//!   what the thread or function used over the whole recording (佔用, Usage), not its
//!   rate while running. IPC = instructions ÷ cycles, CPI = cycles ÷ instructions, both
//!   from the totals (never an average of per-sample ratios).
//! - A row not every recording has says which have it (`僅基準`, `僅對照 2`, `缺 對照 1`).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::i18n::{t, tf};
use crate::mips::{CountsRow, ExtraColumn, MipsCounts};

/// Rows compared by default.
pub const TOP_THREADS: usize = 20;
pub const TOP_FUNCTIONS: usize = 100;

/// One recording's rates of a row; `None`: not computable (event not recorded) or the row
/// is not in that recording.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Rates {
    pub mips: Option<f64>,
    pub mcps: Option<f64>,
    pub ipc: Option<f64>,
    pub cpi: Option<f64>,
    /// One per [`Comparison::extra_columns`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<Option<f64>>,
}

/// Target minus base, and that as a % of the base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Delta {
    pub abs: Option<f64>,
    pub pct: Option<f64>,
}

/// One target's values of a row and its differences from the base.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct TargetCell {
    pub present: bool,
    pub rates: Rates,
    pub mips: Delta,
    pub mcps: Delta,
    pub ipc: Delta,
    pub cpi: Delta,
    /// One per [`Comparison::extra_columns`].
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra: Vec<Delta>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CompareRow {
    pub name: String,
    pub in_base: bool,
    /// Empty when every recording has the row, else which have it (`僅基準`, `僅對照 2`)
    /// or lack it (`缺 對照 1`).
    pub presence: String,
    pub base: Rates,
    /// One per target, in order.
    pub targets: Vec<TargetCell>,
    /// All recordings' load added up (per second; see the module docs).
    pub load: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Side {
    /// `基準`, `對照 1`, …
    pub label: String,
    /// The name given for it (else the source).
    pub title: String,
    pub source: String,
    pub duration_s: f64,
    pub instruction_event: Option<String>,
    pub cycle_event: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Comparison {
    pub base: Side,
    pub targets: Vec<Side>,
    /// `MCPS` or `MIPS`: what the rows are ranked by.
    pub load_by: String,
    /// Why a column is empty, and other caveats.
    pub notes: Vec<String>,
    /// Columns for the other events any recording has (cache-misses, stalled-cycles-*).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub extra_columns: Vec<ExtraColumn>,
    pub threads: Vec<CompareRow>,
    pub functions: Vec<CompareRow>,
}

/// A recording to compare and the name to show for it.
pub struct Input<'a> {
    pub title: String,
    pub counts: &'a MipsCounts,
}

/// One recording's rows, seconds and recorded events.
type Recording<'a> = (&'a [CountsRow], f64, &'a [String]);

fn rates(row: Option<&CountsRow>, duration_s: f64, events: &[String], columns: &[ExtraColumn]) -> Rates {
    let Some(row) = row else {
        return Rates {
            extra: vec![None; columns.len()],
            ..Rates::default()
        };
    };
    let extra = columns
        .iter()
        .map(|column| {
            // A recorded event the row has no sample of is 0; an event not recorded, none.
            let count = row.other.get(&column.event).copied().or_else(|| {
                events.contains(&column.event).then_some(0)
            });
            column.value(count, row.instructions, row.cycles, duration_s)
        })
        .collect();
    let per_s = |count: Option<u64>| count.map(|c| c as f64 / duration_s / 1e6);
    let (ipc, cpi) = match (row.instructions, row.cycles) {
        (Some(i), Some(c)) => (
            (c > 0).then(|| i as f64 / c as f64),
            (i > 0).then(|| c as f64 / i as f64),
        ),
        _ => (None, None),
    };
    Rates {
        mips: per_s(row.instructions),
        mcps: per_s(row.cycles),
        ipc,
        cpi,
        extra,
    }
}

fn delta(base: Option<f64>, target: Option<f64>) -> Delta {
    match (base, target) {
        (Some(b), Some(t)) => Delta {
            abs: Some(t - b),
            pct: (b != 0.0).then(|| (t - b) * 100.0 / b),
        },
        _ => Delta::default(),
    }
}

fn side(label: String, input: &Input) -> Side {
    let counts = input.counts;
    Side {
        title: if input.title.trim().is_empty() {
            counts.source.clone()
        } else {
            input.title.trim().to_owned()
        },
        label,
        source: counts.source.clone(),
        duration_s: counts.duration_s,
        instruction_event: counts.instruction_event.clone(),
        cycle_event: counts.cycle_event.clone(),
    }
}

fn target_label(index: usize) -> String {
    tf("cmp.target", &[&(index + 1)])
}

fn presence(in_base: bool, in_targets: &[bool]) -> String {
    let present = usize::from(in_base) + in_targets.iter().filter(|p| **p).count();
    let total = 1 + in_targets.len();
    if present == total {
        return String::new();
    }
    let have: Vec<String> = std::iter::once((t("cmp.base").to_owned(), in_base))
        .chain(in_targets.iter().enumerate().map(|(i, p)| (target_label(i), *p)))
        .filter(|(_, p)| *p)
        .map(|(label, _)| label)
        .collect();
    let lack: Vec<String> = std::iter::once((t("cmp.base").to_owned(), in_base))
        .chain(in_targets.iter().enumerate().map(|(i, p)| (target_label(i), *p)))
        .filter(|(_, p)| !*p)
        .map(|(label, _)| label)
        .collect();
    let sep = t("cmp.list_sep");
    if have.len() <= lack.len() {
        tf("cmp.only", &[&have.join(sep)])
    } else {
        tf("cmp.lack", &[&lack.join(sep)])
    }
}

/// The separator of a thread row's `thread · process` name.
const PROCESS_SEPARATOR: &str = " · ";

/// Every recording's thread rows, a row with no process (`GameThread`: a recording that
/// could not name the process) named after the one process its thread name has in the
/// recordings that could (`GameThread · com.example`), so the two are one row instead of
/// `僅基準` and `僅對照`. A thread name in several processes, or in none, stays as it is;
/// rows that become one name are added up.
fn fill_missing_processes(recordings: &[&[CountsRow]]) -> Vec<Vec<CountsRow>> {
    let mut processes: BTreeMap<&str, std::collections::BTreeSet<&str>> = BTreeMap::new();
    for row in recordings.iter().flat_map(|rows| rows.iter()) {
        if let Some((thread, process)) = row.name.rsplit_once(PROCESS_SEPARATOR) {
            processes.entry(thread).or_default().insert(process);
        }
    }
    recordings
        .iter()
        .map(|rows| {
            let mut by_name: BTreeMap<String, CountsRow> = BTreeMap::new();
            for row in rows.iter() {
                let mut row = row.clone();
                let only = processes
                    .get(row.name.as_str())
                    .filter(|p| p.len() == 1 && !row.name.contains(PROCESS_SEPARATOR))
                    .and_then(|p| p.first());
                if let Some(process) = only {
                    row.name = format!("{}{PROCESS_SEPARATOR}{process}", row.name);
                }
                match by_name.get_mut(&row.name) {
                    None => {
                        by_name.insert(row.name.clone(), row);
                    }
                    Some(sum) => {
                        for (total, add) in [(&mut sum.instructions, row.instructions), (&mut sum.cycles, row.cycles)] {
                            if let Some(add) = add {
                                *total.get_or_insert(0) += add;
                            }
                        }
                        for (event, add) in &row.other {
                            *sum.other.entry(event.clone()).or_insert(0) += add;
                        }
                    }
                }
            }
            by_name.into_values().collect()
        })
        .collect()
}

fn compare_rows(
    base: Recording,
    targets: &[Recording],
    columns: &[ExtraColumn],
    by_cycles: bool,
    top: usize,
) -> Vec<CompareRow> {
    let mut names: BTreeMap<&str, (Option<&CountsRow>, Vec<Option<&CountsRow>>)> =
        BTreeMap::new();
    let empty = || (None, vec![None; targets.len()]);
    for row in base.0 {
        names.entry(&row.name).or_insert_with(empty).0 = Some(row);
    }
    for (index, (rows, _, _)) in targets.iter().enumerate() {
        for row in *rows {
            names.entry(&row.name).or_insert_with(empty).1[index] = Some(row);
        }
    }
    let load_of = |r: &Rates| if by_cycles { r.mcps } else { r.mips }.unwrap_or(0.0);
    let mut rows: Vec<CompareRow> = names
        .into_iter()
        .map(|(name, (b, ts))| {
            let base_rates = rates(b, base.1, base.2, columns);
            let mut load = load_of(&base_rates);
            let cells: Vec<TargetCell> = ts
                .iter()
                .zip(targets)
                .map(|(t, (_, seconds, events))| {
                    let r = rates(*t, *seconds, events, columns);
                    load += load_of(&r);
                    TargetCell {
                        present: t.is_some(),
                        mips: delta(base_rates.mips, r.mips),
                        mcps: delta(base_rates.mcps, r.mcps),
                        ipc: delta(base_rates.ipc, r.ipc),
                        cpi: delta(base_rates.cpi, r.cpi),
                        extra: base_rates
                            .extra
                            .iter()
                            .zip(&r.extra)
                            .map(|(b, t)| delta(*b, *t))
                            .collect(),
                        rates: r,
                    }
                })
                .collect();
            let in_targets: Vec<bool> = cells.iter().map(|c| c.present).collect();
            CompareRow {
                name: name.to_owned(),
                in_base: b.is_some(),
                presence: presence(b.is_some(), &in_targets),
                base: base_rates,
                targets: cells,
                load,
            }
        })
        .filter(|row| row.load > 0.0)
        .collect();
    rows.sort_by(|a, b| b.load.total_cmp(&a.load).then_with(|| a.name.cmp(&b.name)));
    rows.truncate(top);
    rows
}

/// `base` and each of `targets` compared: the `top_threads` and `top_functions` heaviest
/// rows of all of them.
pub fn compare(
    base: &Input,
    targets: &[Input],
    top_threads: usize,
    top_functions: usize,
) -> Comparison {
    let all = || std::iter::once(base).chain(targets.iter());
    let by_cycles = all().all(|input| input.counts.cycle_event.is_some());
    let mut notes = Vec::new();
    let labels: Vec<String> = std::iter::once(t("cmp.base").to_owned())
        .chain((0..targets.len()).map(target_label))
        .collect();
    for (label, input) in labels.iter().zip(all()) {
        let counts = input.counts;
        let events = counts.events.join(", ");
        if counts.instruction_event.is_none() {
            notes.push(tf("cmp.no_instructions", &[label, &events]));
        }
        if counts.cycle_event.is_none() {
            notes.push(tf("cmp.no_cycles", &[label, &events]));
        }
    }
    if !by_cycles {
        notes.push(t("cmp.by_mips").into());
    }
    let seconds: Vec<f64> = all().map(|input| input.counts.duration_s).collect();
    let (shortest, longest) = seconds
        .iter()
        .fold((f64::MAX, 0.0f64), |(lo, hi), s| (lo.min(*s), hi.max(*s)));
    if longest - shortest > 0.5 {
        notes.push(tf(
            "cmp.lengths",
            &[&format!("{shortest:.1}"), &format!("{longest:.1}")],
        ));
    }
    let threads = fill_missing_processes(
        &all().map(|input| input.counts.threads.as_slice()).collect::<Vec<_>>(),
    );
    let target_threads: Vec<Recording> = threads[1..]
        .iter()
        .zip(targets)
        .map(|(rows, t)| (rows.as_slice(), t.counts.duration_s, t.counts.events.as_slice()))
        .collect();
    let target_functions: Vec<Recording> = targets
        .iter()
        .map(|t| (t.counts.functions.as_slice(), t.counts.duration_s, t.counts.events.as_slice()))
        .collect();
    let extra_columns =
        crate::mips::extra_columns(all().flat_map(|input| input.counts.events.iter().map(String::as_str)));
    Comparison {
        base: side(t("cmp.base").into(), base),
        targets: targets
            .iter()
            .enumerate()
            .map(|(i, t)| side(target_label(i), t))
            .collect(),
        load_by: if by_cycles { "MCPS" } else { "MIPS" }.into(),
        notes,
        threads: compare_rows(
            (&threads[0], base.counts.duration_s, &base.counts.events),
            &target_threads,
            &extra_columns,
            by_cycles,
            top_threads,
        ),
        functions: compare_rows(
            (&base.counts.functions, base.counts.duration_s, &base.counts.events),
            &target_functions,
            &extra_columns,
            by_cycles,
            top_functions,
        ),
        extra_columns,
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn num(value: Option<f64>, places: usize) -> String {
    value.map_or_else(|| "-".into(), |v| format!("{v:.places$}"))
}

fn signed(value: Option<f64>, places: usize, suffix: &str) -> String {
    value.map_or_else(|| "-".into(), |v| format!("{v:+.places$}{suffix}"))
}

/// The fixed metrics: name and decimals; the [`Comparison::extra_columns`] follow.
const METRICS: [(&str, usize); 4] = [("MIPS", 1), ("MCPS", 1), ("IPC", 3), ("CPI", 3)];

/// Every metric of `c`: its name, unit (empty for the fixed ones) and decimals.
fn metrics(c: &Comparison) -> Vec<(String, &'static str, usize)> {
    METRICS
        .iter()
        .map(|(name, places)| ((*name).to_owned(), "", *places))
        .chain(c.extra_columns.iter().map(|col| (col.event.clone(), col.unit(), col.places())))
        .collect()
}

fn metric(rates: &Rates, index: usize) -> Option<f64> {
    match index {
        0..4 => [rates.mips, rates.mcps, rates.ipc, rates.cpi][index],
        _ => rates.extra.get(index - 4).copied().flatten(),
    }
}

fn metric_delta(cell: &TargetCell, index: usize) -> Delta {
    match index {
        0..4 => [cell.mips, cell.mcps, cell.ipc, cell.cpi][index],
        _ => cell.extra.get(index - 4).copied().unwrap_or_default(),
    }
}

/// Column headers of the flat (CSV / App) table: name, presence, then per metric the base
/// and each target's value, difference and %.
pub fn headers(c: &Comparison) -> Vec<String> {
    let mut headers = vec![t("cmp.name").to_owned(), t("cmp.status").to_owned()];
    for (name, unit, _) in metrics(c) {
        let name = if unit.is_empty() { name } else { format!("{name} {unit}") };
        headers.push(format!("{} {name}", c.base.label));
        for target in &c.targets {
            let column = format!("{} {name}", target.label);
            headers.push(column.clone());
            headers.push(tf("cmp.diff", &[&column]));
            headers.push(tf("cmp.diff_pct", &[&column]));
        }
    }
    headers.push(t("cmp.load").into());
    headers
}

/// A row's cells, matching [`headers`].
pub fn cells(c: &Comparison, row: &CompareRow) -> Vec<String> {
    let mut cells = vec![row.name.clone(), row.presence.clone()];
    for (index, (_, _, places)) in metrics(c).iter().enumerate() {
        cells.push(num(metric(&row.base, index), *places));
        for cell in &row.targets {
            let d = metric_delta(cell, index);
            cells.push(num(metric(&cell.rates, index), *places));
            cells.push(signed(d.abs, *places, ""));
            cells.push(signed(d.pct, 1, "%"));
        }
    }
    cells.push(format!("{:.1}", row.load));
    cells
}

/// The comparison as a standalone HTML page: one column group per metric, the base and
/// each target in it (value, then difference and % under it).
pub fn html(c: &Comparison) -> String {
    let mut out = String::from(
        r#"<!DOCTYPE html><html lang="{lang}"><head><meta charset="utf-8"><title>{title}</title><style>
body{font-family:"Segoe UI","Microsoft JhengHei",sans-serif;margin:16px;color:#222}
table{border-collapse:collapse;margin:8px 0 20px}th,td{border:1px solid #ccc;padding:3px 6px;font-size:13px}
th{background:#f0f0f0;position:sticky;top:0}td.n{text-align:right;font-variant-numeric:tabular-nums;white-space:nowrap}
td.n small{display:block;color:#666}small.up{color:#b00020!important}small.down{color:#1b7f3b!important}
tr.only td{background:#fff8e1}pre{margin:0;white-space:pre-wrap}th.g{border-left:2px solid #999}td.g{border-left:2px solid #999}
.scroll{overflow-x:auto;max-width:100%}.scroll table{margin-bottom:4px}.scroll td:first-child{position:sticky;left:0;background:#fff;z-index:1}.scroll tr.only td:first-child{background:#fff8e1}.scroll thead tr:first-child th:first-child{left:0;z-index:2}
.notes li{color:#8a5a00}code{background:#f4f4f4;padding:0 3px}
</style></head><body><h2>{title}</h2><table><thead><tr><th></th><th>{name}</th><th>{file}</th><th>{seconds}</th><th>instructions</th><th>cycles</th></tr></thead><tbody>"#,
    )
    .replace("{lang}", crate::i18n::lang().tag())
    .replace("{title}", t("cmp.title"))
    .replace("{name}", t("cmp.name"))
    .replace("{file}", t("cmp.file"))
    .replace("{seconds}", t("cmp.seconds"));
    for s in std::iter::once(&c.base).chain(c.targets.iter()) {
        out.push_str(&format!(
            "<tr><td>{}</td><td>{}</td><td><code>{}</code></td><td class=\"n\">{:.3}</td><td>{}</td><td>{}</td></tr>",
            escape(&s.label),
            escape(&s.title),
            escape(&s.source),
            s.duration_s,
            escape(s.instruction_event.as_deref().unwrap_or(t("cmp.none"))),
            escape(s.cycle_event.as_deref().unwrap_or(t("cmp.none"))),
        ));
    }
    out.push_str("</tbody></table>");
    out.push_str(&format!("<p>{}</p>", tf("cmp.definition", &[&escape(&c.load_by)])));
    if !c.extra_columns.is_empty() {
        out.push_str(&format!("<p>{}</p>", crate::mips::extra_columns_note()));
    }
    let metrics = metrics(c);
    if !c.notes.is_empty() {
        out.push_str(r#"<ul class="notes">"#);
        for note in &c.notes {
            out.push_str(&format!("<li>{}</li>", escape(note)));
        }
        out.push_str("</ul>");
    }
    let table = |title: String, rows: &[CompareRow]| {
        let mut t = format!(
            "<h3>{}</h3><div class=\"scroll\"><table><thead><tr><th rowspan=\"2\">{}</th><th rowspan=\"2\">{}</th>",
            escape(&title),
            crate::i18n::t("cmp.name"),
            crate::i18n::t("cmp.status")
        );
        for (name, unit, _) in &metrics {
            let unit = if unit.is_empty() { String::new() } else { format!("<br><small>{unit}</small>") };
            t.push_str(&format!(
                "<th class=\"g\" colspan=\"{}\">{}{unit}</th>",
                1 + c.targets.len(),
                escape(name)
            ));
        }
        t.push_str(&format!("<th rowspan=\"2\">{}</th></tr><tr>", crate::i18n::t("cmp.load")));
        for _ in &metrics {
            t.push_str(&format!("<th class=\"g\">{}</th>", escape(&c.base.label)));
            for target in &c.targets {
                t.push_str(&format!("<th title=\"{}\">{}</th>", escape(&target.title), escape(&target.label)));
            }
        }
        t.push_str("</tr></thead><tbody>");
        for row in rows {
            let class = if row.presence.is_empty() { "" } else { " class=\"only\"" };
            t.push_str(&format!(
                "<tr{class}><td><pre>{}</pre></td><td>{}</td>",
                escape(&row.name),
                escape(&row.presence)
            ));
            for (index, (_, _, places)) in metrics.iter().enumerate() {
                t.push_str(&format!("<td class=\"n g\">{}</td>", num(metric(&row.base, index), *places)));
                for cell in &row.targets {
                    let d = metric_delta(cell, index);
                    let trend = match d.abs {
                        Some(v) if v > 0.0 => "up",
                        Some(v) if v < 0.0 => "down",
                        _ => "",
                    };
                    let diff = if d.abs.is_some() {
                        format!(
                            "<small class=\"{trend}\">{} ({})</small>",
                            signed(d.abs, *places, ""),
                            signed(d.pct, 1, "%")
                        )
                    } else {
                        String::new()
                    };
                    t.push_str(&format!(
                        "<td class=\"n\">{}{diff}</td>",
                        num(metric(&cell.rates, index), *places)
                    ));
                }
            }
            t.push_str(&format!("<td class=\"n\">{:.1}</td></tr>", row.load));
        }
        t.push_str("</tbody></table></div>");
        t
    };
    out.push_str(&table(tf("cmp.threads", &[&c.threads.len()]), &c.threads));
    out.push_str(&table(tf("cmp.functions", &[&c.functions.len()]), &c.functions));
    out.push_str("</body></html>");
    out
}

fn csv_field(text: &str) -> String {
    if text.contains([',', '"', '\n']) {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_owned()
    }
}

/// The comparison as CSV (UTF-8 with BOM, for Excel): the recordings first, then a
/// `區塊` column saying thread or function.
pub fn csv(c: &Comparison) -> String {
    let mut out = String::from("\u{feff}");
    for s in std::iter::once(&c.base).chain(c.targets.iter()) {
        out.push_str(&format!(
            "# {},{},{},{}\n",
            csv_field(&s.label),
            csv_field(&s.title),
            csv_field(&s.source),
            tf("cmp.csv_seconds", &[&format!("{:.3}", s.duration_s)])
        ));
    }
    out.push_str(t("cmp.section"));
    out.push(',');
    out.push_str(&headers(c).iter().map(|h| csv_field(h)).collect::<Vec<_>>().join(","));
    out.push('\n');
    for (section, rows) in [(t("cmp.thread"), &c.threads), (t("cmp.function"), &c.functions)] {
        for row in rows {
            let fields: Vec<String> = cells(c, row).iter().map(|f| csv_field(f)).collect();
            out.push_str(section);
            out.push(',');
            out.push_str(&fields.join(","));
            out.push('\n');
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(name: &str, instructions: Option<u64>, cycles: Option<u64>) -> CountsRow {
        CountsRow {
            name: name.into(),
            instructions,
            cycles,
            other: Default::default(),
        }
    }

    fn counts(duration_s: f64, threads: Vec<CountsRow>, functions: Vec<CountsRow>) -> MipsCounts {
        MipsCounts {
            source: "perf.data".into(),
            duration_s,
            events: vec!["cpu-cycles".into(), "instructions".into()],
            instruction_event: Some("instructions".into()),
            cycle_event: Some("cpu-cycles".into()),
            threads,
            functions,
            ..MipsCounts::default()
        }
    }

    fn input(counts: &MipsCounts) -> Input<'_> {
        Input {
            title: String::new(),
            counts,
        }
    }

    /// A recording that could not name the process (`GameThread`) matches the one that
    /// could (`GameThread · game`); a thread name in two processes stays apart.
    #[test]
    fn threads_without_a_process_match_the_named_process() {
        let base = counts(
            10.0,
            vec![
                row("GameThread · game", Some(10_000_000_000), Some(10_000_000_000)),
                row("Worker · game", Some(1_000_000_000), Some(1_000_000_000)),
                row("Worker · other", Some(1_000_000_000), Some(1_000_000_000)),
                row("writer", Some(1_000_000_000), Some(1_000_000_000)),
            ],
            vec![],
        );
        let target = counts(
            10.0,
            vec![
                row("GameThread", Some(30_000_000_000), Some(20_000_000_000)),
                row("Worker", Some(1_000_000_000), Some(1_000_000_000)),
                row("writer", Some(2_000_000_000), Some(2_000_000_000)),
            ],
            vec![],
        );
        let c = compare(&input(&base), &[input(&target)], 20, 100);
        let g = c.threads.iter().find(|r| r.name == "GameThread · game").unwrap();
        assert_eq!(g.presence, "");
        assert_eq!(g.base.mips, Some(1_000.0));
        assert_eq!(g.targets[0].rates.mips, Some(3_000.0));
        assert_eq!(g.targets[0].mips.pct, Some(200.0));
        assert!(c.threads.iter().all(|r| r.name != "GameThread"));
        assert_eq!(c.threads.iter().find(|r| r.name == "Worker").unwrap().presence, "僅對照 1");
        assert_eq!(c.threads.iter().find(|r| r.name == "writer").unwrap().presence, "");
    }

    /// Rates per second (recordings of different lengths compare), each target's
    /// differences from the base, rows ranked by all recordings' MCPS, rows not every
    /// recording has marked.
    #[test]
    fn threads_and_functions_compare_by_name_and_rate() {
        let base = counts(
            10.0,
            vec![
                row("GameThread · game", Some(20_000_000_000), Some(10_000_000_000)),
                row("RHIThread · game", Some(5_000_000_000), Some(5_000_000_000)),
                row("old · game", Some(1_000_000_000), Some(1_000_000_000)),
            ],
            vec![row("Tick [libUE4.so]", Some(8_000_000_000), Some(4_000_000_000))],
        );
        let target = counts(
            5.0,
            vec![
                row("GameThread · game", Some(15_000_000_000), Some(10_000_000_000)),
                row("RHIThread · game", Some(2_500_000_000), Some(2_500_000_000)),
                row("new · game", Some(100_000_000), Some(100_000_000)),
            ],
            vec![row("Tick [libUE4.so]", Some(4_000_000_000), Some(4_000_000_000))],
        );
        let c = compare(&input(&base), &[input(&target)], 2, 100);
        assert_eq!(c.load_by, "MCPS");
        assert!(c.notes.iter().any(|n| n.contains("長度不同")), "{:?}", c.notes);
        // Top 2 by MCPS added up: GameThread (1000 + 2000), RHIThread (500 + 500).
        assert_eq!(c.threads.len(), 2);
        let g = &c.threads[0];
        assert_eq!(g.name, "GameThread · game");
        assert_eq!(g.presence, "");
        assert_eq!(g.base.mips, Some(2000.0));
        let t = &g.targets[0];
        assert_eq!(t.rates.mips, Some(3000.0));
        assert_eq!(t.mips.abs, Some(1000.0));
        assert_eq!(t.mips.pct, Some(50.0));
        assert_eq!(t.mcps.pct, Some(100.0));
        assert_eq!(g.base.ipc, Some(2.0));
        assert_eq!(g.base.cpi, Some(0.5));
        assert_eq!(t.rates.ipc, Some(1.5));
        assert_eq!(t.ipc.pct, Some(-25.0));
        // CPI from the totals: 10e9 / 15e9.
        assert!((t.rates.cpi.unwrap() - 2.0 / 3.0).abs() < 1e-12);
        assert!((t.cpi.pct.unwrap() - 100.0 / 3.0).abs() < 1e-9);
        assert_eq!(c.threads[1].targets[0].mips.pct, Some(0.0));
        // Rows only one side has.
        let all = compare(&input(&base), &[input(&target)], 20, 100);
        let find = |name: &str| all.threads.iter().find(|r| r.name == name).unwrap();
        assert_eq!(find("old · game").presence, "僅基準");
        assert_eq!(find("new · game").presence, "僅對照 1");
        assert!(!find("old · game").targets[0].present);
        assert_eq!(find("old · game").targets[0].mips, Delta::default());
        assert_eq!(c.functions[0].targets[0].ipc.abs, Some(-1.0));
        let html = html(&all);
        assert!(html.contains("僅基準") && html.contains("僅對照 1") && html.contains("+50.0%") && html.contains("CPI"), "{html}");
        let csv = csv(&all);
        let header = csv.lines().find(|l| l.starts_with("區塊,")).unwrap();
        assert_eq!(
            header,
            "區塊,名稱,狀態,基準 MIPS,對照 1 MIPS,對照 1 MIPS 差,對照 1 MIPS 差 %,基準 MCPS,對照 1 MCPS,對照 1 MCPS 差,對照 1 MCPS 差 %,基準 IPC,對照 1 IPC,對照 1 IPC 差,對照 1 IPC 差 %,基準 CPI,對照 1 CPI,對照 1 CPI 差,對照 1 CPI 差 %,負載"
        );
        assert!(csv.contains("\n執行緒,GameThread · game,,2000.0,3000.0,+1000.0,+50.0%"), "{csv}");
        assert!(csv.contains("函式,Tick [libUE4.so]"));
    }

    /// Several targets: each has its own difference from the base; a row some recordings
    /// lack is marked with the fewer of who has it or who lacks it.
    #[test]
    fn several_targets_each_differ_from_the_base() {
        let base = counts(10.0, vec![row("a · p", Some(10_000_000_000), Some(10_000_000_000)), row("b · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        let t1 = counts(10.0, vec![row("a · p", Some(20_000_000_000), Some(10_000_000_000))], vec![]);
        let t2 = counts(10.0, vec![row("a · p", Some(5_000_000_000), Some(10_000_000_000)), row("b · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        let t3 = counts(10.0, vec![row("c · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        let c = compare(&input(&base), &[input(&t1), input(&t2), input(&t3)], 20, 100);
        assert_eq!(c.targets.len(), 3);
        assert_eq!(c.targets[1].label, "對照 2");
        let a = c.threads.iter().find(|r| r.name == "a · p").unwrap();
        assert_eq!(a.targets[0].mips.pct, Some(100.0));
        assert_eq!(a.targets[1].mips.pct, Some(-50.0));
        assert!(!a.targets[2].present);
        assert_eq!(a.presence, "缺 對照 3");
        let b = c.threads.iter().find(|r| r.name == "b · p").unwrap();
        assert_eq!(b.presence, "僅基準、對照 2");
        let c3 = c.threads.iter().find(|r| r.name == "c · p").unwrap();
        assert_eq!(c3.presence, "僅對照 3");
        assert_eq!(headers(&c).len(), 2 + 4 * (1 + 3 * 3) + 1);
        assert_eq!(cells(&c, a).len(), headers(&c).len());
    }

    /// Other events: their columns from any recording; a recording without the event
    /// shows none, a recorded event a row has no sample of is 0.
    #[test]
    fn other_events_compare_as_extra_columns() {
        let mut base = counts(10.0, vec![row("a · p", Some(10_000_000_000), Some(20_000_000_000)), row("b · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        base.events.push("stalled-cycles-backend".into());
        base.threads[0].other.insert("stalled-cycles-backend".into(), 5_000_000_000);
        let mut target = counts(10.0, vec![row("a · p", Some(10_000_000_000), Some(20_000_000_000))], vec![]);
        target.events.push("cache-misses".into());
        target.threads[0].other.insert("cache-misses".into(), 10_000_000);
        let c = compare(&input(&base), &[input(&target)], 20, 100);
        let names: Vec<(&str, &str)> = c.extra_columns.iter().map(|col| (col.event.as_str(), col.unit())).collect();
        assert_eq!(names, vec![("cache-misses", "百萬／秒"), ("cache-misses", "MPKI（每千指令）"), ("stalled-cycles-backend", "百萬／秒"), ("stalled-cycles-backend", "% cycles")]);
        let a = c.threads.iter().find(|r| r.name == "a · p").unwrap();
        // Base: no cache-misses recorded; 5e9 of 2e10 cycles stalled over 10 s.
        assert_eq!(a.base.extra, vec![None, None, Some(500.0), Some(25.0)]);
        // Target: 1e7 misses over 10 s, per 1e10 instructions; no stall event.
        assert_eq!(a.targets[0].rates.extra, vec![Some(1.0), Some(1.0), None, None]);
        let b = c.threads.iter().find(|r| r.name == "b · p").unwrap();
        assert_eq!(b.base.extra[2], Some(0.0));
        assert_eq!(headers(&c).len(), 2 + 8 * (1 + 3) + 1);
        assert_eq!(cells(&c, a).len(), headers(&c).len());
        let page = html(&c);
        assert!(page.contains("% cycles") && page.contains("class=\"scroll\""), "{page}");
    }

    /// Without cycles in a recording: no MCPS / IPC / CPI there, the rows ranked by MIPS,
    /// and a note that says why.
    #[test]
    fn without_cycles_mcps_is_empty_and_the_reason_given() {
        let base = counts(10.0, vec![row("a · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        let mut target = counts(10.0, vec![row("a · p", Some(2_000_000_000), None)], vec![]);
        target.cycle_event = None;
        target.events = vec!["instructions".into()];
        let c = compare(&input(&base), &[input(&target)], 20, 100);
        assert_eq!(c.load_by, "MIPS");
        assert!(c.notes.iter().any(|n| n.starts_with("對照 1 沒有 cpu-cycles")), "{:?}", c.notes);
        let a = &c.threads[0].targets[0];
        assert_eq!(a.rates.mcps, None);
        assert_eq!(a.rates.cpi, None);
        assert_eq!(a.mcps, Delta::default());
        assert_eq!(a.mips.pct, Some(100.0));
    }
}
