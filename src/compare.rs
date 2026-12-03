//! Two recordings compared (`simpleperf_report compare`): the heaviest threads and
//! functions of a base and a target recording, each side's MIPS, MCPS and IPC and the
//! differences.
//!
//! - Threads match by `thread · process` (pids and tids differ between runs; threads of
//!   one name in a process are added up), functions by `function [module]` (an unknown
//!   symbol is named by its module and address, as the report shows it).
//! - Load: cycles per second (MCPS) when both recordings have a cycle event, else
//!   instructions per second (MIPS); per second because the recordings can be of
//!   different lengths, cycles because they are the CPU time a thread used whatever it
//!   executed. The rows are the heaviest by the two sides' load added up.
//! - MIPS / MCPS = the count ÷ the recording's seconds ÷ 10^6 (as the report), IPC =
//!   instructions ÷ cycles.
//! - A row only one side has says so (`僅基準` / `僅對照`).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::mips::{CountsRow, MipsCounts};

/// Rows compared by default.
pub const TOP_THREADS: usize = 20;
pub const TOP_FUNCTIONS: usize = 100;

/// One side's rates of a row; `None`: not computable (event not recorded) or the row is
/// not on that side.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Rates {
    pub mips: Option<f64>,
    pub mcps: Option<f64>,
    pub ipc: Option<f64>,
}

/// Target minus base, and that as a % of the base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Delta {
    pub abs: Option<f64>,
    pub pct: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Presence {
    Both,
    BaseOnly,
    TargetOnly,
}

impl Presence {
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "",
            Self::BaseOnly => "僅基準",
            Self::TargetOnly => "僅對照",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct CompareRow {
    pub name: String,
    pub presence: Presence,
    pub base: Rates,
    pub target: Rates,
    pub mips: Delta,
    pub mcps: Delta,
    pub ipc: Delta,
    /// The two sides' load added up (per second; see the module docs).
    pub load: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Side {
    pub source: String,
    pub duration_s: f64,
    pub instruction_event: Option<String>,
    pub cycle_event: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Comparison {
    pub base: Side,
    pub target: Side,
    /// `MCPS` or `MIPS`: what the rows are ranked by.
    pub load_by: String,
    /// Why a column is empty, and other caveats.
    pub notes: Vec<String>,
    pub threads: Vec<CompareRow>,
    pub functions: Vec<CompareRow>,
}

fn rates(row: Option<&CountsRow>, duration_s: f64) -> Rates {
    let Some(row) = row else {
        return Rates::default();
    };
    let per_s = |count: Option<u64>| count.map(|c| c as f64 / duration_s / 1e6);
    Rates {
        mips: per_s(row.instructions),
        mcps: per_s(row.cycles),
        ipc: match (row.instructions, row.cycles) {
            (Some(i), Some(c)) if c > 0 => Some(i as f64 / c as f64),
            _ => None,
        },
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

fn side(counts: &MipsCounts) -> Side {
    Side {
        source: counts.source.clone(),
        duration_s: counts.duration_s,
        instruction_event: counts.instruction_event.clone(),
        cycle_event: counts.cycle_event.clone(),
    }
}

fn compare_rows(
    base: &[CountsRow],
    base_s: f64,
    target: &[CountsRow],
    target_s: f64,
    by_cycles: bool,
    top: usize,
) -> Vec<CompareRow> {
    let mut names: BTreeMap<&str, (Option<&CountsRow>, Option<&CountsRow>)> = BTreeMap::new();
    for row in base {
        names.entry(&row.name).or_default().0 = Some(row);
    }
    for row in target {
        names.entry(&row.name).or_default().1 = Some(row);
    }
    let mut rows: Vec<CompareRow> = names
        .into_iter()
        .map(|(name, (b, t))| {
            let (base, target) = (rates(b, base_s), rates(t, target_s));
            let load_of = |r: &Rates| if by_cycles { r.mcps } else { r.mips }.unwrap_or(0.0);
            CompareRow {
                name: name.to_owned(),
                presence: match (b, t) {
                    (Some(_), None) => Presence::BaseOnly,
                    (None, Some(_)) => Presence::TargetOnly,
                    _ => Presence::Both,
                },
                mips: delta(base.mips, target.mips),
                mcps: delta(base.mcps, target.mcps),
                ipc: delta(base.ipc, target.ipc),
                load: load_of(&base) + load_of(&target),
                base,
                target,
            }
        })
        .filter(|row| row.load > 0.0)
        .collect();
    rows.sort_by(|a, b| b.load.total_cmp(&a.load).then_with(|| a.name.cmp(&b.name)));
    rows.truncate(top);
    rows
}

/// `base` and `target` compared: the `top_threads` and `top_functions` heaviest rows.
pub fn compare(
    base: &MipsCounts,
    target: &MipsCounts,
    top_threads: usize,
    top_functions: usize,
) -> Comparison {
    let by_cycles = base.cycle_event.is_some() && target.cycle_event.is_some();
    let mut notes = Vec::new();
    for (label, counts) in [("基準", base), ("對照", target)] {
        let events = counts.events.join(", ");
        if counts.instruction_event.is_none() {
            notes.push(format!(
                "{label}沒有 instructions 事件（錄到：{events}），算不出 MIPS 與 IPC；錄製時 Events 選 cpu-cycles,instructions。"
            ));
        }
        if counts.cycle_event.is_none() {
            notes.push(format!(
                "{label}沒有 cpu-cycles 事件（錄到：{events}），算不出 MCPS 與 IPC；錄製時 Events 選 cpu-cycles,instructions。"
            ));
        }
    }
    if !by_cycles {
        notes.push("至少一邊沒有 cycles：負載改用 MIPS 排序。".into());
    }
    if (base.duration_s - target.duration_s).abs() > 0.5 {
        notes.push(format!(
            "兩次錄製長度不同（{:.1} 秒 vs {:.1} 秒）：MIPS／MCPS 都是每秒的量，可以直接比。",
            base.duration_s, target.duration_s
        ));
    }
    Comparison {
        base: side(base),
        target: side(target),
        load_by: if by_cycles { "MCPS" } else { "MIPS" }.into(),
        notes,
        threads: compare_rows(
            &base.threads,
            base.duration_s,
            &target.threads,
            target.duration_s,
            by_cycles,
            top_threads,
        ),
        functions: compare_rows(
            &base.functions,
            base.duration_s,
            &target.functions,
            target.duration_s,
            by_cycles,
            top_functions,
        ),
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

const HEADERS: [&str; 16] = [
    "名稱",
    "狀態",
    "基準 MIPS",
    "對照 MIPS",
    "MIPS 差",
    "MIPS 差 %",
    "基準 MCPS",
    "對照 MCPS",
    "MCPS 差",
    "MCPS 差 %",
    "基準 IPC",
    "對照 IPC",
    "IPC 差",
    "IPC 差 %",
    "負載",
    "",
];

fn cells(row: &CompareRow) -> [String; 15] {
    [
        row.name.clone(),
        row.presence.label().to_owned(),
        num(row.base.mips, 1),
        num(row.target.mips, 1),
        signed(row.mips.abs, 1, ""),
        signed(row.mips.pct, 1, "%"),
        num(row.base.mcps, 1),
        num(row.target.mcps, 1),
        signed(row.mcps.abs, 1, ""),
        signed(row.mcps.pct, 1, "%"),
        num(row.base.ipc, 3),
        num(row.target.ipc, 3),
        signed(row.ipc.abs, 3, ""),
        signed(row.ipc.pct, 1, "%"),
        format!("{:.1}", row.load),
    ]
}

/// The comparison as a standalone HTML page.
pub fn html(c: &Comparison) -> String {
    let mut out = String::from(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><title>SimplePerf 比較</title><style>
body{font-family:"Segoe UI","Microsoft JhengHei",sans-serif;margin:16px;color:#222}
table{border-collapse:collapse;margin:8px 0 20px}th,td{border:1px solid #ccc;padding:3px 6px;font-size:13px}
th{background:#f0f0f0;position:sticky;top:0}td.n{text-align:right;font-variant-numeric:tabular-nums}
td.up{color:#b00020}td.down{color:#1b7f3b}tr.only td{background:#fff8e1}pre{margin:0;white-space:pre-wrap}
.notes li{color:#8a5a00}code{background:#f4f4f4;padding:0 3px}
</style></head><body><h2>SimplePerf 比較</h2>"#,
    );
    let side = |label: &str, s: &Side| {
        format!(
            "<p><b>{label}</b>：<code>{}</code>（{:.3} 秒；instructions 事件：{}；cycles 事件：{}）</p>",
            escape(&s.source),
            s.duration_s,
            escape(s.instruction_event.as_deref().unwrap_or("沒有")),
            escape(s.cycle_event.as_deref().unwrap_or("沒有")),
        )
    };
    out.push_str(&side("基準", &c.base));
    out.push_str(&side("對照", &c.target));
    out.push_str(&format!(
        "<p>MIPS／MCPS = 指令數／cycles ÷ 錄製秒數 ÷ 10<sup>6</sup>，IPC = 指令數 ÷ cycles；差 = 對照 − 基準，差 % 以基準為 100%。依兩邊 {} 相加的負載取最重的列；執行緒以「執行緒 · 行程」名稱對應，函式以「函式 [模組]」對應（函式是取樣落在它本身的量）。</p>",
        escape(&c.load_by)
    ));
    if !c.notes.is_empty() {
        out.push_str(r#"<ul class="notes">"#);
        for note in &c.notes {
            out.push_str(&format!("<li>{}</li>", escape(note)));
        }
        out.push_str("</ul>");
    }
    let table = |title: String, rows: &[CompareRow]| {
        let mut t = format!("<h3>{}</h3><table><thead><tr>", escape(&title));
        for h in &HEADERS[..15] {
            t.push_str(&format!("<th>{h}</th>"));
        }
        t.push_str("</tr></thead><tbody>");
        for row in rows {
            let class = if row.presence == Presence::Both { "" } else { " class=\"only\"" };
            t.push_str(&format!("<tr{class}>"));
            for (i, cell) in cells(row).iter().enumerate() {
                let trend = |d: &Delta| match d.abs {
                    Some(v) if v > 0.0 => " up",
                    Some(v) if v < 0.0 => " down",
                    _ => "",
                };
                match i {
                    0 => t.push_str(&format!("<td><pre>{}</pre></td>", escape(cell))),
                    1 => t.push_str(&format!("<td>{}</td>", escape(cell))),
                    4 | 5 => t.push_str(&format!("<td class=\"n{}\">{cell}</td>", trend(&row.mips))),
                    8 | 9 => t.push_str(&format!("<td class=\"n{}\">{cell}</td>", trend(&row.mcps))),
                    _ => t.push_str(&format!("<td class=\"n\">{cell}</td>")),
                }
            }
            t.push_str("</tr>");
        }
        t.push_str("</tbody></table>");
        t
    };
    out.push_str(&table(format!("執行緒（前 {}）", c.threads.len()), &c.threads));
    out.push_str(&table(format!("函式（前 {}，自身）", c.functions.len()), &c.functions));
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

/// The comparison as CSV (UTF-8 with BOM, for Excel): a `區塊` column says thread or
/// function.
pub fn csv(c: &Comparison) -> String {
    let mut out = String::from("\u{feff}區塊,");
    out.push_str(&HEADERS[..15].join(","));
    out.push('\n');
    for (section, rows) in [("執行緒", &c.threads), ("函式", &c.functions)] {
        for row in rows {
            let fields: Vec<String> = cells(row).iter().map(|f| csv_field(f)).collect();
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

    /// Rates per second (recordings of different lengths compare), differences target −
    /// base, rows ranked by both sides' MCPS, one-side rows marked.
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
        let c = compare(&base, &target, 2, 100);
        assert_eq!(c.load_by, "MCPS");
        assert!(c.notes.iter().any(|n| n.contains("長度不同")), "{:?}", c.notes);
        // Top 2 by MCPS added up: GameThread (1000 + 2000), RHIThread (500 + 500).
        assert_eq!(c.threads.len(), 2);
        let g = &c.threads[0];
        assert_eq!(g.name, "GameThread · game");
        assert_eq!(g.presence, Presence::Both);
        assert_eq!(g.base.mips, Some(2000.0));
        assert_eq!(g.target.mips, Some(3000.0));
        assert_eq!(g.mips.abs, Some(1000.0));
        assert_eq!(g.mips.pct, Some(50.0));
        assert_eq!(g.mcps.pct, Some(100.0));
        assert_eq!(g.base.ipc, Some(2.0));
        assert_eq!(g.target.ipc, Some(1.5));
        assert_eq!(g.ipc.pct, Some(-25.0));
        assert_eq!(c.threads[1].mips.pct, Some(0.0));
        // One-side rows.
        let all = compare(&base, &target, 20, 100);
        let only = |name: &str| all.threads.iter().find(|r| r.name == name).unwrap().presence;
        assert_eq!(only("old · game"), Presence::BaseOnly);
        assert_eq!(only("new · game"), Presence::TargetOnly);
        let old = all.threads.iter().find(|r| r.name == "old · game").unwrap();
        assert_eq!(old.target, Rates::default());
        assert_eq!(old.mips, Delta::default());
        assert_eq!(c.functions[0].ipc.abs, Some(-1.0));
        let html = html(&all);
        assert!(html.contains("僅基準") && html.contains("僅對照") && html.contains("+50.0%"), "{html}");
        let csv = csv(&all);
        assert!(csv.lines().nth(1).unwrap().starts_with("執行緒,GameThread · game,,2000.0,3000.0,+1000.0,+50.0%"), "{csv}");
        assert!(csv.contains("函式,Tick [libUE4.so]"));
    }

    /// Without cycles on a side: no MCPS / IPC there, the rows ranked by MIPS, and a note
    /// that says why.
    #[test]
    fn without_cycles_mcps_is_empty_and_the_reason_given() {
        let base = counts(10.0, vec![row("a · p", Some(1_000_000_000), Some(1_000_000_000))], vec![]);
        let mut target = counts(10.0, vec![row("a · p", Some(2_000_000_000), None)], vec![]);
        target.cycle_event = None;
        target.events = vec!["instructions".into()];
        let c = compare(&base, &target, 20, 100);
        assert_eq!(c.load_by, "MIPS");
        assert!(c.notes.iter().any(|n| n.starts_with("對照沒有 cpu-cycles")), "{:?}", c.notes);
        let a = &c.threads[0];
        assert_eq!(a.target.mcps, None);
        assert_eq!(a.mcps, Delta::default());
        assert_eq!(a.mips.pct, Some(100.0));
    }
}
