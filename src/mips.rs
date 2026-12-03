//! MIPS (million instructions per second) from the instruction counts in a perf.data.
//!
//! simpleperf samples an event: every sample carries the event count since the previous
//! sample of that thread (`period`), so the periods of the `instructions` event add up to
//! the instructions the recorded threads retired. MIPS = instructions / recording seconds /
//! 10^6, AProfiler's definition everywhere else (GAR, RTB): the whole recording, each
//! process, each thread and each function (its own samples, the instruction the sample
//! hit). With `cpu-cycles` recorded too, MCPS (million cycles per second) and CPI follow.
//! Without an instruction event the report says what to record instead.

use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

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

/// One row of a MIPS table.
#[derive(Clone, Debug, PartialEq)]
pub struct MipsRow {
    pub name: String,
    pub mips: f64,
    /// Million cycles per second, with a cycle event recorded.
    pub mcps: Option<f64>,
    pub cpi: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MipsSummary {
    pub instruction_event: String,
    pub cycle_event: Option<String>,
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
        Some(seconds) => (seconds, "錄製指令的 --duration"),
        None => (span_s.max(1e-9), "第一個到最後一個樣本"),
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
        name: impl Fn(K) -> String,
    ) -> Vec<CountsRow> {
        let mut by_name: BTreeMap<String, CountsRow> = BTreeMap::new();
        for (map, is_cycles) in [(instructions, false), (cycles, true)] {
            let Some(map) = map else { continue };
            for (key, count) in map {
                let name = name(*key);
                let row = by_name.entry(name.clone()).or_insert_with(|| CountsRow {
                    name,
                    instructions: instructions.map(|_| 0),
                    cycles: cycles.map(|_| 0),
                });
                let slot = if is_cycles { &mut row.cycles } else { &mut row.instructions };
                *slot.get_or_insert(0) += count;
            }
        }
        by_name.into_values().collect()
    }
    let mut events: Vec<String> = totals.events.keys().cloned().collect();
    events.sort();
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
    let row = |name: String, instr: u64, cyc: Option<u64>| {
        let mips = instr as f64 / duration_s / 1e6;
        let mcps = cyc.map(|c| c as f64 / duration_s / 1e6);
        MipsRow {
            name,
            mips,
            mcps,
            cpi: cyc.filter(|_| instr > 0).map(|c| c as f64 / instr as f64),
        }
    };
    fn top<K: Copy + std::hash::Hash + Eq>(
        instructions: &HashMap<K, u64>,
        cycles: Option<&HashMap<K, u64>>,
        name: impl Fn(K) -> String,
        row: &dyn Fn(String, u64, Option<u64>) -> MipsRow,
    ) -> Vec<MipsRow> {
        let mut keys = instructions.iter().collect::<Vec<_>>();
        keys.sort_by(|a, b| b.1.cmp(a.1));
        keys.into_iter()
            .take(TOP_ROWS)
            .map(|(key, count)| {
                row(
                    name(*key),
                    *count,
                    cycles.map(|c| c.get(key).copied().unwrap_or(0)),
                )
            })
            .collect()
    }
    let cycle_counts = cycles.map(|(_, c)| c);
    MipsReport::Summary(MipsSummary {
        instruction_event: instruction_event.clone(),
        cycle_event: cycles.map(|(name, _)| name.clone()),
        duration_s,
        duration_source,
        total: row(
            "全部".into(),
            instructions.total,
            cycle_counts.map(|c| c.total),
        ),
        processes: top(
            &instructions.by_pid,
            cycle_counts.map(|c| &c.by_pid),
            |pid| match process_name(pid) {
                name if name.is_empty() => format!("pid {pid}"),
                name => format!("{name} ({pid})"),
            },
            &row,
        ),
        threads: top(
            &instructions.by_tid,
            cycle_counts.map(|c| &c.by_tid),
            // The process is named after its main thread, when that was sampled.
            |(pid, tid)| match process_name(pid) {
                process if process.is_empty() => {
                    format!("{} ({tid}) · pid {pid}", thread_name(tid))
                }
                process => format!("{} ({tid}) · {process}", thread_name(tid)),
            },
            &row,
        ),
        functions: top(
            &instructions.by_func,
            cycle_counts.map(|c| &c.by_func),
            &function_name,
            &row,
        ),
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// The MIPS section put above the report.
pub fn html(report: &MipsReport) -> String {
    let mut out = String::from(
        r#"<div id="mips_summary" class="container-fluid" style="margin:8px 0"><h4>MIPS</h4>"#,
    );
    match report {
        MipsReport::Missing { events } => {
            out.push_str(&format!(
                "<p>沒有 instructions 事件，無法計算 MIPS（這次錄的事件：{}）。要 MIPS 請用 <code>-e cpu-cycles,instructions</code> 錄製（AProfiler SimplePerf 頁的 Events 選 <code>cpu-cycles,instructions</code>）。</p>",
                escape(&events.join(", "))
            ));
        }
        MipsReport::Summary(summary) => {
            let with_cycles = summary.cycle_event.is_some();
            out.push_str(&format!(
                "<p>MIPS = {} 事件的指令數 ÷ {:.3} 秒（{}）÷ 10<sup>6</sup>；函式是取樣落在該函式本身的指令。{}</p>",
                escape(&summary.instruction_event),
                summary.duration_s,
                summary.duration_source,
                summary.cycle_event.as_ref().map_or(String::new(), |cycles| format!(
                    "MCPS = {} ÷ 秒 ÷ 10<sup>6</sup>，CPI = cycles ÷ instructions。",
                    escape(cycles)
                ))
            ));
            let table = |title: &str, rows: &[MipsRow]| {
                let mut t = format!(
                    r#"<h5>{title}</h5><table class="table table-sm table-bordered" style="width:auto"><thead><tr><th>名稱</th><th class="textRight">MIPS</th>{}</tr></thead><tbody>"#,
                    if with_cycles {
                        r#"<th class="textRight">MCPS</th><th class="textRight">CPI</th>"#
                    } else {
                        ""
                    }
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
                    t.push_str("</tr>");
                }
                t.push_str("</tbody></table>");
                t
            };
            out.push_str(&table("整體", std::slice::from_ref(&summary.total)));
            out.push_str(&table("行程（前 30）", &summary.processes));
            out.push_str(&table("執行緒（前 30）", &summary.threads));
            out.push_str(&table("函式（前 30，自身）", &summary.functions));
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
        assert!(html(&report).contains("cpu-cycles,instructions"));
        assert!(is_instruction_event("instructions:u") && is_instruction_event("raw-inst-retired"));
        assert!(!is_instruction_event("sched:sched_switch") && is_cycle_event("cpu-cycles:k"));
    }
}
