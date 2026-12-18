//! MIPS (million instructions per second) from the instruction counts in a perf.data.
//!
//! simpleperf samples an event: every sample carries the event count since the previous
//! sample of that thread (`period`), so the periods of the `instructions` event add up to
//! the instructions the recorded threads retired. MIPS = instructions / recording seconds /
//! 10^6, AProfiler's definition everywhere else (GAR, RTB): the whole recording, each
//! process, each thread and each function (its own samples, the instruction the sample
//! hit). With `cpu-cycles` recorded too, MCPS (million cycles per second) and CPI follow.
//! Without an instruction event the report has no MIPS tab.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::i18n::{t, tf};

/// Event counts of one event, by process, thread and function (self).
#[derive(Default)]
pub struct EventCounts {
    pub total: u64,
    pub first_ns: Option<u64>,
    pub last_ns: u64,
    pub by_pid: HashMap<u32, u64>,
    pub by_tid: HashMap<(u32, u32), u64>,
    pub by_func: HashMap<i64, u64>,
}

/// Every event's counts, filled sample by sample.
#[derive(Default)]
pub struct CounterTotals {
    pub events: HashMap<String, EventCounts>,
}

impl CounterTotals {
    pub fn add(
        &mut self,
        event: &str,
        pid: u32,
        tid: u32,
        func_id: i64,
        time_ns: u64,
        period: u64,
    ) {
        let counts = self.events.entry(event.to_owned()).or_default();
        counts.total += period;
        counts.first_ns = Some(counts.first_ns.map_or(time_ns, |first| first.min(time_ns)));
        counts.last_ns = counts.last_ns.max(time_ns);
        *counts.by_pid.entry(pid).or_insert(0) += period;
        *counts.by_tid.entry((pid, tid)).or_insert(0) += period;
        *counts.by_func.entry(func_id).or_insert(0) += period;
    }
}

/// An instruction-count event (`instructions`, `instructions:u`, the raw ARM event).
pub fn is_instruction_event(name: &str) -> bool {
    matches!(
        name.split(':').next().unwrap_or(""),
        "instructions" | "raw-inst-retired" | "inst-retired" | "inst_retired"
    )
}

/// A cycle-count event.
pub fn is_cycle_event(name: &str) -> bool {
    matches!(
        name.split(':').next().unwrap_or(""),
        "cpu-cycles" | "cycles" | "raw-cpu-cycles" | "cpu_cycles"
    )
}

/// A stall-cycle event (`stalled-cycles-frontend`, `stalled-cycles-backend`).
pub fn is_stall_event(name: &str) -> bool {
    name.split(':').next().unwrap_or("").starts_with("stalled-cycles")
}

/// A miss event (`cache-misses`, `branch-misses`, `L1-dcache-load-misses`).
pub fn is_miss_event(name: &str) -> bool {
    name.split(':').next().unwrap_or("").contains("miss")
}

/// A tracepoint (`sched:sched_switch`): its samples count occurrences, not a counter.
/// `instructions:u` is an event with a modifier, not a tracepoint.
pub fn is_tracepoint(name: &str) -> bool {
    name.split_once(':')
        .is_some_and(|(_, m)| !(m.len() <= 3 && m.chars().all(|c| "ukhGHp".contains(c))))
}

/// How an [`ExtraColumn`] shows its event.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColumnKind {
    /// Million events per second, as MIPS / MCPS.
    Rate,
    /// The event's share of the cycles (stall cycles), %.
    StallPct,
    /// Events per 1000 instructions (misses).
    Mpki,
    /// How many times (tracepoints).
    Count,
}

/// A column for a recorded event other than the instruction and cycle events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtraColumn {
    pub event: String,
    pub kind: ColumnKind,
}

impl ExtraColumn {
    /// The unit under the event's name in a header.
    pub fn unit(&self) -> &'static str {
        match self.kind {
            ColumnKind::Rate => t("mips.unit_rate"),
            ColumnKind::StallPct => t("mips.unit_stall"),
            ColumnKind::Mpki => t("mips.unit_mpki"),
            ColumnKind::Count => t("mips.unit_count"),
        }
    }

    /// The value from the event's `count` and the row's instructions and cycles (`None`:
    /// not computable, e.g. a stall share without a cycle event).
    pub fn value(
        &self,
        count: Option<u64>,
        instructions: Option<u64>,
        cycles: Option<u64>,
        duration_s: f64,
    ) -> Option<f64> {
        let count = count? as f64;
        match self.kind {
            ColumnKind::Rate => Some(count / duration_s / 1e6),
            ColumnKind::StallPct => cycles.filter(|c| *c > 0).map(|c| count / c as f64 * 100.0),
            ColumnKind::Mpki => {
                instructions.filter(|i| *i > 0).map(|i| count / i as f64 * 1000.0)
            }
            ColumnKind::Count => Some(count),
        }
    }

    /// Decimals shown.
    pub fn places(&self) -> usize {
        match self.kind {
            ColumnKind::Rate | ColumnKind::Mpki => 2,
            ColumnKind::StallPct => 1,
            ColumnKind::Count => 0,
        }
    }

    pub fn format(&self, value: Option<f64>) -> String {
        let places = self.places();
        value.map_or_else(
            || "-".into(),
            |v| match self.kind {
                ColumnKind::StallPct => format!("{v:.places$}%"),
                _ => format!("{v:.places$}"),
            },
        )
    }
}

/// The columns of the events other than instructions and cycles, by event name: a
/// counter's rate, plus a stall event's share of the cycles or a miss event's MPKI; a
/// tracepoint's count.
pub fn extra_columns<'a>(events: impl IntoIterator<Item = &'a str>) -> Vec<ExtraColumn> {
    let mut events: Vec<&str> = events
        .into_iter()
        .filter(|e| !is_instruction_event(e) && !is_cycle_event(e))
        .collect();
    events.sort();
    events.dedup();
    let mut columns = Vec::new();
    for event in events {
        let column = |kind| ExtraColumn { event: event.to_owned(), kind };
        if is_tracepoint(event) {
            columns.push(column(ColumnKind::Count));
            continue;
        }
        columns.push(column(ColumnKind::Rate));
        if is_stall_event(event) {
            columns.push(column(ColumnKind::StallPct));
        } else if is_miss_event(event) {
            columns.push(column(ColumnKind::Mpki));
        }
    }
    columns
}

/// The explanation of [`extra_columns`] for a report.
pub fn extra_columns_note() -> &'static str {
    t("mips.extra_note")
}

/// One row of a MIPS table.
#[derive(Clone, Debug, PartialEq)]
pub struct MipsRow {
    pub name: String,
    pub mips: f64,
    /// Million cycles per second, with a cycle event recorded.
    pub mcps: Option<f64>,
    pub cpi: Option<f64>,
    /// One value per [`MipsSummary::extra_columns`].
    pub extra: Vec<Option<f64>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MipsSummary {
    pub instruction_event: String,
    pub cycle_event: Option<String>,
    /// Columns for the other events recorded (cache-misses, stalled-cycles-*, ...).
    pub extra_columns: Vec<ExtraColumn>,
    pub duration_s: f64,
    /// Where the duration came from: the record command's `--duration`, or the samples.
    pub duration_source: &'static str,
    pub total: MipsRow,
    pub processes: Vec<MipsRow>,
    pub threads: Vec<MipsRow>,
    pub functions: Vec<MipsRow>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum MipsReport {
    Summary(MipsSummary),
    /// No instruction event: the events that were recorded.
    Missing {
        events: Vec<String>,
    },
}

/// Rows shown per table.
pub const TOP_ROWS: usize = 30;

/// The record command's `--duration` in seconds.
fn command_duration(cmdline: &str) -> Option<f64> {
    let mut words = cmdline.split_whitespace();
    while let Some(word) = words.next() {
        if word == "--duration" {
            return words.next()?.parse::<f64>().ok().filter(|s| *s > 0.0);
        }
        if let Some(value) = word.strip_prefix("--duration=") {
            return value.parse::<f64>().ok().filter(|s| *s > 0.0);
        }
    }
    None
}

/// The recording's length in seconds and where it came from: the record command's
/// `--duration`, else the first to the last sample of any event.
fn duration(totals: &CounterTotals, cmdline: &str) -> (f64, &'static str) {
    let span_s = {
        let first = totals
            .events
            .values()
            .filter_map(|c| c.first_ns)
            .min()
            .unwrap_or(0);
        let last = totals.events.values().map(|c| c.last_ns).max().unwrap_or(0);
        last.saturating_sub(first) as f64 / 1e9
    };
    match command_duration(cmdline) {
        Some(seconds) => (seconds, t("mips.duration_cmdline")),
        None => (span_s.max(1e-9), t("mips.duration_samples")),
    }
}

/// One thread or function's counts in [`MipsCounts`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CountsRow {
    pub name: String,
    /// The instruction event's count; `None` without an instruction event.
    pub instructions: Option<u64>,
    /// The cycle event's count; `None` without a cycle event.
    pub cycles: Option<u64>,
    /// The other events' counts (see [`extra_columns`]); an event the row has no sample
    /// of is left out.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub other: BTreeMap<String, u64>,
}

/// A recording's raw counts for comparing two recordings (`compare`): every thread, keyed
/// by `thread · process` (pids and tids differ between runs; threads of one name are
/// added up), and every function, keyed by `function [module]`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MipsCounts {
    /// The perf.data this came from.
    pub source: String,
    pub cmdline: String,
    pub duration_s: f64,
    pub duration_source: String,
    /// Every recorded event.
    pub events: Vec<String>,
    pub instruction_event: Option<String>,
    pub cycle_event: Option<String>,
    pub threads: Vec<CountsRow>,
    pub functions: Vec<CountsRow>,
}

/// [`MipsCounts`] of `totals`; names as in [`summarize`].
pub fn counts(
    totals: &CounterTotals,
    source: &str,
    cmdline: &str,
    process_name: impl Fn(u32) -> String,
    thread_name: impl Fn(u32) -> String,
    function_name: impl Fn(i64) -> String,
) -> MipsCounts {
    let pick = |is: fn(&str) -> bool| {
        totals
            .events
            .iter()
            .filter(|(name, _)| is(name))
            .max_by_key(|(_, counts)| counts.total)
    };
    let instructions = pick(is_instruction_event);
    let cycles = pick(is_cycle_event);
    let (duration_s, duration_source) = duration(totals, cmdline);
    fn rows<K: Copy + std::hash::Hash + Eq>(
        instructions: Option<&HashMap<K, u64>>,
        cycles: Option<&HashMap<K, u64>>,
        others: &[(&str, &HashMap<K, u64>)],
        name: impl Fn(K) -> String,
    ) -> Vec<CountsRow> {
        let mut by_name: BTreeMap<String, CountsRow> = BTreeMap::new();
        for (event, map) in others {
            for (key, count) in *map {
                let name = name(*key);
                let row = by_name.entry(name.clone()).or_insert_with(|| CountsRow {
                    name,
                    instructions: instructions.map(|_| 0),
                    cycles: cycles.map(|_| 0),
                    other: BTreeMap::new(),
                });
                *row.other.entry((*event).to_owned()).or_insert(0) += count;
            }
        }
        for (map, is_cycles) in [(instructions, false), (cycles, true)] {
            let Some(map) = map else { continue };
            for (key, count) in map {
                let name = name(*key);
                let row = by_name.entry(name.clone()).or_insert_with(|| CountsRow {
                    name,
                    instructions: instructions.map(|_| 0),
                    cycles: cycles.map(|_| 0),
                    other: BTreeMap::new(),
                });
                let slot = if is_cycles { &mut row.cycles } else { &mut row.instructions };
                *slot.get_or_insert(0) += count;
            }
        }
        by_name.into_values().collect()
    }
    let mut events: Vec<String> = totals.events.keys().cloned().collect();
    events.sort();
    let mut other_events = extra_columns(events.iter().map(String::as_str))
        .into_iter()
        .map(|c| c.event)
        .collect::<Vec<_>>();
    other_events.dedup();
    let tid_others = other_events
        .iter()
        .map(|e| (e.as_str(), &totals.events[e].by_tid))
        .collect::<Vec<_>>();
    let func_others = other_events
        .iter()
        .map(|e| (e.as_str(), &totals.events[e].by_func))
        .collect::<Vec<_>>();
    MipsCounts {
        source: source.to_owned(),
        cmdline: cmdline.to_owned(),
        duration_s,
        duration_source: duration_source.to_owned(),
        events,
        instruction_event: instructions.map(|(name, _)| name.clone()),
        cycle_event: cycles.map(|(name, _)| name.clone()),
        threads: rows(
            instructions.map(|(_, c)| &c.by_tid),
            cycles.map(|(_, c)| &c.by_tid),
            &tid_others,
            |(pid, tid)| {
                let thread = match thread_name(tid) {
                    name if name.is_empty() => format!("tid {tid}"),
                    name => name,
                };
                match process_name(pid) {
                    process if process.is_empty() => thread,
                    process => format!("{thread} · {process}"),
                }
            },
        ),
        functions: rows(
            instructions.map(|(_, c)| &c.by_func),
            cycles.map(|(_, c)| &c.by_func),
            &func_others,
            &function_name,
        ),
    }
}

/// The MIPS of a recording. `process_name`, `thread_name` and `function_name` name the
/// ids; `cmdline` is the record command (its `--duration` is the recording's length,
/// else the first to the last sample of any event).
pub fn summarize(
    totals: &CounterTotals,
    cmdline: &str,
    process_name: impl Fn(u32) -> String,
    thread_name: impl Fn(u32) -> String,
    function_name: impl Fn(i64) -> String,
) -> MipsReport {
    let Some((instruction_event, instructions)) = totals
        .events
        .iter()
        .filter(|(name, _)| is_instruction_event(name))
        .max_by_key(|(_, counts)| counts.total)
    else {
        let mut events = totals.events.keys().cloned().collect::<Vec<_>>();
        events.sort();
        return MipsReport::Missing { events };
    };
    let cycles = totals
        .events
        .iter()
        .filter(|(name, _)| is_cycle_event(name))
        .max_by_key(|(_, counts)| counts.total);
    let (duration_s, duration_source) = duration(totals, cmdline);
    let columns = extra_columns(totals.events.keys().map(String::as_str));
    let mut extras = columns
        .iter()
        .map(|c| c.event.as_str())
        .collect::<Vec<_>>();
    extras.dedup();
    let extras = extras
        .into_iter()
        .map(|event| (event, &totals.events[event]))
        .collect::<Vec<_>>();
    let row = |name: String, instr: u64, cyc: Option<u64>, extra: Vec<u64>| {
        let mips = instr as f64 / duration_s / 1e6;
        let mcps = cyc.map(|c| c as f64 / duration_s / 1e6);
        let extra = columns
            .iter()
            .map(|column| {
                let index = extras.iter().position(|(e, _)| *e == column.event);
                column.value(index.map(|i| extra[i]), Some(instr), cyc, duration_s)
            })
            .collect();
        MipsRow {
            name,
            mips,
            mcps,
            cpi: cyc.filter(|_| instr > 0).map(|c| c as f64 / instr as f64),
            extra,
        }
    };
    let top = |pick: &dyn Fn(&EventCounts) -> Vec<(String, u64, Option<u64>, Vec<u64>)>| {
        let mut rows = pick(instructions);
        rows.sort_by(|a, b| b.1.cmp(&a.1));
        rows.into_iter()
            .take(TOP_ROWS)
            .map(|(name, instr, cyc, extra)| row(name, instr, cyc, extra))
            .collect::<Vec<_>>()
    };
    fn rows_of<K: Copy + std::hash::Hash + Eq>(
        instructions: &HashMap<K, u64>,
        cycles: Option<&HashMap<K, u64>>,
        extras: &[&HashMap<K, u64>],
        name: impl Fn(K) -> String,
    ) -> Vec<(String, u64, Option<u64>, Vec<u64>)> {
        instructions
            .iter()
            .map(|(key, count)| {
                (
                    name(*key),
                    *count,
                    cycles.map(|c| c.get(key).copied().unwrap_or(0)),
                    extras.iter().map(|m| m.get(key).copied().unwrap_or(0)).collect(),
                )
            })
            .collect()
    }
    let cycle_counts = cycles.map(|(_, c)| c);
    let by_pid = extras.iter().map(|(_, c)| &c.by_pid).collect::<Vec<_>>();
    let by_tid = extras.iter().map(|(_, c)| &c.by_tid).collect::<Vec<_>>();
    let by_func = extras.iter().map(|(_, c)| &c.by_func).collect::<Vec<_>>();
    let processes = top(&|i| {
        rows_of(&i.by_pid, cycle_counts.map(|c| &c.by_pid), &by_pid, |pid| {
            match process_name(pid) {
                name if name.is_empty() => format!("pid {pid}"),
                name => format!("{name} ({pid})"),
            }
        })
    });
    let threads = top(&|i| {
        rows_of(
            &i.by_tid,
            cycle_counts.map(|c| &c.by_tid),
            &by_tid,
            // The process is named after its main thread, when that was sampled.
            |(pid, tid)| match process_name(pid) {
                process if process.is_empty() => {
                    format!("{} ({tid}) · pid {pid}", thread_name(tid))
                }
                process => format!("{} ({tid}) · {process}", thread_name(tid)),
            },
        )
    });
    let functions = top(&|i| {
        rows_of(&i.by_func, cycle_counts.map(|c| &c.by_func), &by_func, &function_name)
    });
    MipsReport::Summary(MipsSummary {
        instruction_event: instruction_event.clone(),
        cycle_event: cycles.map(|(name, _)| name.clone()),
        extra_columns: columns.clone(),
        duration_s,
        duration_source,
        total: row(
            t("mips.all").into(),
            instructions.total,
            cycle_counts.map(|c| c.total),
            extras.iter().map(|(_, c)| c.total).collect(),
        ),
        processes,
        threads,
        functions,
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The MIPS section, hidden until report_html.js moves it into its own tab ("MIPS 比較",
/// after Flamegraph). Without an instruction event there is nothing to show and no tab.
pub fn html(report: &MipsReport) -> String {
    let mut out = String::from(
        r#"<div id="mips_summary" class="container-fluid" style="display:none">"#,
    );
    out.push_str(&format!("<h4>{}</h4>", t("mips.title")));
    match report {
        MipsReport::Missing { .. } => return String::new(),
        MipsReport::Summary(summary) => {
            let with_cycles = summary.cycle_event.is_some();
            out.push_str(&format!(
                "<p>{}{}</p>",
                tf(
                    "mips.definition",
                    &[
                        &escape(&summary.instruction_event),
                        &format!("{:.3}", summary.duration_s),
                        &summary.duration_source
                    ]
                ),
                summary.cycle_event.as_ref().map_or(String::new(), |cycles| tf(
                    "mips.cycles_definition",
                    &[&escape(cycles)]
                ))
            ));
            if !summary.extra_columns.is_empty() {
                out.push_str(&format!("<p>{}</p>", extra_columns_note()));
            }
            let table = |title: &str, rows: &[MipsRow]| {
                let mut t = format!(
                    r#"<h5>{title}</h5><div class="mipsScroll"><table class="table table-sm table-bordered" style="width:auto"><thead><tr><th>{}</th><th class="textRight">MIPS</th>{}{}</tr></thead><tbody>"#,
                    t("mips.name"),
                    if with_cycles {
                        r#"<th class="textRight">MCPS</th><th class="textRight">CPI</th>"#
                    } else {
                        ""
                    },
                    summary
                        .extra_columns
                        .iter()
                        .map(|c| format!(
                            r#"<th class="textRight">{}<br><small>{}</small></th>"#,
                            escape(&c.event),
                            c.unit()
                        ))
                        .collect::<String>()
                );
                for row in rows {
                    t.push_str(&format!(
                        r#"<tr><td><pre style="margin:0">{}</pre></td><td class="textRight">{:.1}</td>"#,
                        escape(&row.name),
                        row.mips
                    ));
                    if with_cycles {
                        t.push_str(&format!(
                            r#"<td class="textRight">{}</td><td class="textRight">{}</td>"#,
                            row.mcps.map_or("-".into(), |v| format!("{v:.1}")),
                            row.cpi.map_or("-".into(), |v| format!("{v:.2}"))
                        ));
                    }
                    for (value, column) in row.extra.iter().zip(&summary.extra_columns) {
                        t.push_str(&format!(
                            r#"<td class="textRight">{}</td>"#,
                            column.format(*value)
                        ));
                    }
                    t.push_str("</tr>");
                }
                t.push_str("</tbody></table></div>");
                t
            };
            out.push_str(&table(t("mips.overall"), std::slice::from_ref(&summary.total)));
            out.push_str(&table(&tf("mips.processes", &[&TOP_ROWS]), &summary.processes));
            out.push_str(&table(&tf("mips.threads", &[&TOP_ROWS]), &summary.threads));
            out.push_str(&table(&tf("mips.functions", &[&TOP_ROWS]), &summary.functions));
        }
    }
    out.push_str("</div>");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn totals() -> CounterTotals {
        let mut totals = CounterTotals::default();
        // 2 s recording: game (pid 10, tids 10 and 11) and system (pid 20).
        for (event, pid, tid, func, time, period) in [
            ("instructions", 10, 10, 1, 0, 3_000_000_000),
            ("instructions", 10, 11, 2, 1_000_000_000, 1_000_000_000),
            ("instructions", 20, 20, 3, 2_000_000_000, 200_000_000),
            ("cpu-cycles", 10, 10, 1, 0, 6_000_000_000),
            ("cpu-cycles", 10, 11, 2, 1_000_000_000, 1_000_000_000),
            ("cpu-cycles", 20, 20, 3, 2_000_000_000, 400_000_000),
        ] {
            totals.add(event, pid, tid, func, time, period);
        }
        totals
    }

    fn summary(cmdline: &str) -> MipsSummary {
        match summarize(
            &totals(),
            cmdline,
            |pid| format!("p{pid}"),
            |tid| format!("t{tid}"),
            |func| format!("f{func}"),
        ) {
            MipsReport::Summary(summary) => summary,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn mips_per_recording_process_thread_and_function() {
        let s = summary("simpleperf record -a -e cpu-cycles,instructions --duration 4 -o x");
        assert_eq!(s.duration_s, 4.0);
        assert_eq!(s.instruction_event, "instructions");
        assert_eq!(s.cycle_event.as_deref(), Some("cpu-cycles"));
        // 4.2e9 instructions over 4 s.
        assert!((s.total.mips - 1_050.0).abs() < 1e-9);
        assert!((s.total.mcps.unwrap() - 1_850.0).abs() < 1e-9);
        assert_eq!(s.processes[0].name, "p10 (10)");
        assert!((s.processes[0].mips - 1_000.0).abs() < 1e-9);
        assert_eq!(s.threads[0].name, "t10 (10) · p10");
        assert!((s.threads[0].cpi.unwrap() - 2.0).abs() < 1e-9);
        assert_eq!(s.functions.len(), 3);
        assert_eq!(s.functions[2].name, "f3");
        assert!((s.functions[2].mips - 50.0).abs() < 1e-9);
        // Without --duration: the samples' span (0 to 2 s).
        let s = summary("simpleperf record -p 10 -e instructions");
        assert_eq!(s.duration_s, 2.0);
        assert!((s.total.mips - 2_100.0).abs() < 1e-9);
        let html = html(&MipsReport::Summary(s));
        assert!(html.contains("2100.0") && html.contains("CPI"), "{html}");
    }

    /// Other events: each counter's rate (million / s), a stall event's share of the
    /// cycles, a miss event's MPKI; a tracepoint's count.
    #[test]
    fn other_events_rate_and_ratio_columns() {
        let mut totals = totals();
        totals.add("stalled-cycles-backend", 10, 10, 1, 0, 3_000_000_000);
        totals.add("cache-misses", 10, 11, 2, 0, 5_000_000);
        totals.add("sched:sched_switch", 10, 10, 1, 0, 9);
        let MipsReport::Summary(s) =
            summarize(&totals, "", |_| String::new(), |_| String::new(), |_| String::new())
        else {
            panic!()
        };
        let kinds: Vec<(&str, ColumnKind)> =
            s.extra_columns.iter().map(|c| (c.event.as_str(), c.kind)).collect();
        assert_eq!(
            kinds,
            vec![
                ("cache-misses", ColumnKind::Rate),
                ("cache-misses", ColumnKind::Mpki),
                ("sched:sched_switch", ColumnKind::Count),
                ("stalled-cycles-backend", ColumnKind::Rate),
                ("stalled-cycles-backend", ColumnKind::StallPct),
            ]
        );
        // 2 s. Thread 10: 3e9 stalled of 6e9 cycles; thread 11: 5e6 misses, 1e9 instructions.
        assert_eq!(s.threads[0].extra, vec![Some(0.0), Some(0.0), Some(9.0), Some(1_500.0), Some(50.0)]);
        assert_eq!(s.threads[1].extra, vec![Some(2.5), Some(5.0), Some(0.0), Some(0.0), Some(0.0)]);
        let page = html(&MipsReport::Summary(s));
        assert!(page.contains("% cycles") && page.contains("50.0%") && page.contains("MPKI"), "{page}");
        // Without cycles: no stall share.
        let mut no_cycles = CounterTotals::default();
        no_cycles.add("instructions", 1, 1, 0, 0, 1_000);
        no_cycles.add("stalled-cycles-frontend", 1, 1, 0, 1_000_000_000, 100);
        let MipsReport::Summary(s) =
            summarize(&no_cycles, "", |_| String::new(), |_| String::new(), |_| String::new())
        else {
            panic!()
        };
        assert_eq!(s.total.extra[1], None);
        assert!(html(&MipsReport::Summary(s)).contains(">-</td>"));
        assert!(!is_tracepoint("instructions:u") && is_tracepoint("sched:sched_switch"));
    }

    /// Counts for comparing: threads keyed by name and process (same-named threads added
    /// up, pids and tids dropped), functions by name, every key with both events.
    #[test]
    fn counts_key_threads_by_name_for_comparing() {
        let mut totals = totals();
        // A second thread named like tid 11 in the same process, and a cycles-only key.
        totals.add("instructions", 10, 12, 2, 1_500_000_000, 500_000_000);
        totals.add("cpu-cycles", 20, 21, 4, 1_000_000_000, 7);
        let c = counts(
            &totals,
            "a/perf.data",
            "simpleperf record --duration 4",
            |pid| if pid == 10 { "game".into() } else { String::new() },
            |tid| if tid == 12 { "t11".into() } else { format!("t{tid}") },
            |func| format!("f{func} [lib.so]"),
        );
        assert_eq!(c.duration_s, 4.0);
        assert_eq!(c.cycle_event.as_deref(), Some("cpu-cycles"));
        let thread = |name: &str| c.threads.iter().find(|r| r.name == name).unwrap().clone();
        assert_eq!(thread("t11 · game").instructions, Some(1_500_000_000));
        assert_eq!(thread("t11 · game").cycles, Some(1_000_000_000));
        // An unnamed process: the thread name alone.
        assert_eq!(thread("t20").instructions, Some(200_000_000));
        assert_eq!(thread("t21").instructions, Some(0));
        assert_eq!(thread("t21").cycles, Some(7));
        assert_eq!(c.functions.len(), 4);
        let json = serde_json::to_string(&c).unwrap();
        assert_eq!(serde_json::from_str::<MipsCounts>(&json).unwrap(), c);
    }

    #[test]
    fn no_instruction_event_says_what_to_record() {
        let mut totals = CounterTotals::default();
        totals.add("cpu-cycles", 1, 1, 0, 0, 10);
        let report = summarize(
            &totals,
            "",
            |_| String::new(),
            |_| String::new(),
            |_| String::new(),
        );
        // An unnamed process (its main thread never sampled) is shown by pid.
        let mut named = CounterTotals::default();
        named.add("instructions", 7, 8, 0, 0, 1_000_000);
        named.add("instructions", 7, 8, 0, 1_000_000_000, 1_000_000);
        let MipsReport::Summary(s) = summarize(
            &named,
            "",
            |_| String::new(),
            |_| "w".into(),
            |_| String::new(),
        ) else {
            panic!()
        };
        assert_eq!(s.processes[0].name, "pid 7");
        assert_eq!(s.threads[0].name, "w (8) · pid 7");
        assert_eq!(
            report,
            MipsReport::Missing {
                events: vec!["cpu-cycles".into()]
            }
        );
        assert!(html(&report).is_empty(), "no MIPS tab without instructions");
        assert!(is_instruction_event("instructions:u") && is_instruction_event("raw-inst-retired"));
        assert!(!is_instruction_event("sched:sched_switch") && is_cycle_event("cpu-cycles:k"));
    }
}
