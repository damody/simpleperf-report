//! Every text the reports show, in English, Traditional and Simplified Chinese: the HTML
//! report (`report_html.js` takes the [`Lang`]'s table as JSON, see [`js_table`]) and the
//! MIPS / compare pages written here. `--lang` picks the language; without it, zh-TW. An
//! empty translation falls back to English. `{0}`, `{1}` are filled by [`tf`] (and by `t()`
//! in report_html.js).

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    ZhTw,
    ZhCn,
}

impl Lang {
    /// `en`, `en-US`, `zh-TW`, `zh-CN` (any case); anything else is none.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let tag = tag.trim().to_ascii_lowercase().replace('_', "-");
        match tag.as_str() {
            "en" | "en-us" => Some(Self::En),
            "zh-tw" | "zh-hant" | "zh" => Some(Self::ZhTw),
            "zh-cn" | "zh-hans" => Some(Self::ZhCn),
            _ => None,
        }
    }

    /// The `<html lang>` value.
    pub fn tag(self) -> &'static str {
        match self {
            Self::En => "en-US",
            Self::ZhTw => "zh-TW",
            Self::ZhCn => "zh-CN",
        }
    }
}

static LANG: OnceLock<Lang> = OnceLock::new();

/// Sets the language once, at start (`--lang`).
pub fn set_lang(lang: Lang) {
    let _ = LANG.set(lang);
}

pub fn lang() -> Lang {
    LANG.get().copied().unwrap_or(Lang::ZhTw)
}

/// (key, English, Traditional Chinese, Simplified Chinese).
const TEXTS: &[(&str, &str, &str, &str)] = &[
    // Tabs.
    ("tab.chart", "Chart Statistics", "圖表統計", "图表统计"),
    ("tab.sample", "Sample Table", "取樣表", "采样表"),
    ("tab.flame", "Flamegraph", "火焰圖", "火焰图"),
    ("tab.mips", "MIPS Comparison", "MIPS 比較", "MIPS 比较"),
    ("tab.frame", "FrameGraph", "幀圖", "帧图"),
    // Progress.
    ("progress.load", "Load page...", "載入頁面…", "加载页面…"),
    ("progress.parse", "Parse Json data...", "解析資料…", "解析数据…"),
    ("progress.tabs", "Create tabs...", "建立分頁…", "创建分页…"),
    ("progress.chart", "Draw ChartStat...", "繪製圖表統計…", "绘制图表统计…"),
    ("progress.sample", "Draw SampleTable...", "繪製取樣表…", "绘制采样表…"),
    ("progress.flame", "Draw Flamegraph...", "繪製火焰圖…", "绘制火焰图…"),
    ("progress.function", "Draw Function...", "繪製函式…", "绘制函数…"),
    // Recording information.
    ("info.record_time", "Record Time", "錄製時間", "录制时间"),
    ("info.machine", "Machine Type", "機型", "机型"),
    ("info.android", "Android Version", "Android 版本", "Android 版本"),
    ("info.fingerprint", "Build Fingerprint", "Build 指紋", "Build 指纹"),
    ("info.kernel", "Kernel Version", "核心版本", "内核版本"),
    ("info.cmdline", "Record cmdline", "錄製指令", "录制命令"),
    ("info.total_samples", "Total Samples", "總取樣數", "总采样数"),
    ("weekday.mon", "Monday", "星期一", "星期一"),
    ("weekday.tue", "Tuesday", "星期二", "星期二"),
    ("weekday.wed", "Wednesday", "星期三", "星期三"),
    ("weekday.thu", "Thursday", "星期四", "星期四"),
    ("weekday.fri", "Friday", "星期五", "星期五"),
    ("weekday.sat", "Saturday", "星期六", "星期六"),
    ("weekday.sun", "Sunday", "星期日", "星期日"),
    // Names with what they are.
    ("label.event_type", "Event Type: {0}", "事件類型：{0}", "事件类型：{0}"),
    ("label.process", "Process: {0}", "行程：{0}", "进程：{0}"),
    ("label.thread", "Thread: {0}", "執行緒：{0}", "线程：{0}"),
    ("label.library", "Library: {0}", "函式庫：{0}", "库：{0}"),
    ("label.function", "Function: {0}", "函式：{0}", "函数：{0}"),
    // Columns.
    ("col.event_type", "Event Type", "事件類型", "事件类型"),
    ("col.process", "Process", "行程", "进程"),
    ("col.thread", "Thread", "執行緒", "线程"),
    ("col.library", "Library", "函式庫", "库"),
    ("col.function", "Function", "函式", "函数"),
    ("col.event_count", "Event Count", "事件數", "事件数"),
    ("col.total", "Total", "總計", "总计"),
    ("col.self", "Self", "自身", "自身"),
    ("col.samples", "Samples", "取樣數", "采样数"),
    ("col.line", "Line", "行", "行"),
    ("col.code", "Code", "程式碼", "代码"),
    ("col.frame", "Frame", "幀", "帧"),
    ("col.unit", " (in {0})", "（{0}）", "（{0}）"),
    // Chart Statistics.
    ("chart.processes", "Processes in event type {0}", "事件 {0} 的各行程", "事件 {0} 的各进程"),
    ("chart.threads", "Threads in process {0}", "行程 {0} 的各執行緒", "进程 {0} 的各线程"),
    ("chart.libraries", "Libraries in thread {0}", "執行緒 {0} 的各函式庫", "线程 {0} 的各库"),
    ("chart.functions", "Functions in library {0}", "函式庫 {0} 的各函式", "库 {0} 的各函数"),
    ("chart.legend_hint", "Click a row or a slice to look inside it.", "點一列或一片圓餅往下看。", "点一行或一块饼图往下看。"),
    ("btn.back", "Back", "返回", "返回"),
    ("btn.more", "More", "更多", "更多"),
    // Weight options.
    ("opt.percent", "Show percentage of event count", "顯示事件數百分比", "显示事件数百分比"),
    ("opt.count", "Show event count", "顯示事件數", "显示事件数"),
    ("opt.count_ms", "Show event count in milliseconds", "以毫秒顯示事件數", "以毫秒显示事件数"),
    ("opt.percent_all", "Show percentage of event count relative to all processes", "顯示佔所有行程事件數的百分比", "显示占所有进程事件数的百分比"),
    ("opt.percent_process", "Show percentage of event count relative to the current process", "顯示佔目前行程事件數的百分比", "显示占当前进程事件数的百分比"),
    ("opt.percent_thread", "Show percentage of event count relative to the current thread", "顯示佔目前執行緒事件數的百分比", "显示占当前线程事件数的百分比"),
    // Flame graphs and functions.
    ("flame.title", "Process {0} Thread {1} (Samples: {2})", "行程 {0} 執行緒 {1}（取樣數：{2}）", "进程 {0} 线程 {1}（采样数：{2}）"),
    ("flame.zoom_out", "Zoom out", "還原縮放", "还原缩放"),
    ("flame.search", "Search", "搜尋", "搜索"),
    ("flame.search_for", "Search for:", "搜尋：", "搜索："),
    ("flame.no_callchain", "This recording has no call graph (--call-graph), so the flame graphs have one level; to see call stacks, record again with Call Graph set to dwarf or fp.", "這次錄製沒有開呼叫圖（--call-graph），所以火焰圖只有一層；要看呼叫堆疊請把「呼叫圖」設成 dwarf 或 fp 重錄。", "这次录制没有开调用图（--call-graph），所以火焰图只有一层；要看调用堆栈请把“调用图”设成 dwarf 或 fp 重录。"),
    ("sample.no_callchain", "This recording has no call graph (--call-graph), so a function shows no callers or callees; to see them, record again with Call Graph set to dwarf or fp.", "這次錄製沒有開呼叫圖（--call-graph），所以點函式看到的呼叫者／被呼叫者只有函式本身；要看呼叫堆疊請把「呼叫圖」設成 dwarf 或 fp 重錄。", "这次录制没有开调用图（--call-graph），所以点函数看到的调用者／被调用者只有函数本身；要看调用堆栈请把“调用图”设成 dwarf 或 fp 重录。"),
    ("func.called_by", "Functions called by {0}", "{0} 呼叫的函式", "{0} 调用的函数"),
    ("func.calling", "Functions calling {0}", "呼叫 {0} 的函式", "调用 {0} 的函数"),
    ("func.source", "SourceCode:", "原始碼：", "源代码："),
    ("func.disassembly", "Disassembly:", "反組譯：", "反汇编："),
    // Sample table (DataTables).
    ("dt.search", "Search:", "搜尋：", "搜索："),
    ("dt.length", "Show _MENU_ entries", "每頁 _MENU_ 列", "每页 _MENU_ 行"),
    ("dt.info", "Showing _START_ to _END_ of _TOTAL_ entries", "第 _START_～_END_ 列，共 _TOTAL_ 列", "第 _START_～_END_ 行，共 _TOTAL_ 行"),
    ("dt.info_empty", "Showing 0 to 0 of 0 entries", "沒有資料", "没有数据"),
    ("dt.info_filtered", "(filtered from _MAX_ total entries)", "（從 _MAX_ 列篩選）", "（从 _MAX_ 行筛选）"),
    ("dt.zero", "No matching records found", "沒有符合的資料", "没有符合的数据"),
    ("dt.empty", "No data available in table", "沒有資料", "没有数据"),
    ("dt.first", "First", "第一頁", "首页"),
    ("dt.last", "Last", "最後一頁", "末页"),
    ("dt.next", "Next", "下一頁", "下一页"),
    ("dt.previous", "Previous", "上一頁", "上一页"),
    // FrameGraph.
    ("frame.target_fps", "Target FPS:", "目標 FPS：", "目标 FPS："),
    ("frame.view_title", "{0} — {1} (pid:{2} tid:{3}) marker: {4} — {5} frames", "{0} — {1}（pid:{2} tid:{3}）標記：{4} — {5} 幀", "{0} — {1}（pid:{2} tid:{3}）标记：{4} — {5} 帧"),
    ("frame.summary", "Total frames: {0} | Good: {1} (≤{2}ms) | Bad: {3} (&gt;{2}ms)", "總幀數：{0}｜正常：{1}（≤{2}ms）｜超時：{3}（&gt;{2}ms）", "总帧数：{0}｜正常：{1}（≤{2}ms）｜超时：{3}（&gt;{2}ms）"),
    ("frame.none", "No frames detected.", "沒有偵測到幀。", "没有检测到帧。"),
    ("frame.no_tree", "No matching call tree found in sample data.", "取樣資料裡找不到對應的呼叫樹。", "采样数据里找不到对应的调用树。"),
    ("frame.per_frame", "{0} — Per-Frame Execution Time", "{0} — 每幀執行時間", "{0} — 每帧执行时间"),
    // MIPS (mips.rs).
    ("mips.title", "MIPS", "MIPS", "MIPS"),
    ("mips.definition", "MIPS = instructions of the {0} event ÷ {1} s ({2}) ÷ 10<sup>6</sup>; a function's are the instructions sampled in the function itself.", "MIPS = {0} 事件的指令數 ÷ {1} 秒（{2}）÷ 10<sup>6</sup>；函式是取樣落在該函式本身的指令。", "MIPS = {0} 事件的指令数 ÷ {1} 秒（{2}）÷ 10<sup>6</sup>；函数是采样落在该函数本身的指令。"),
    ("mips.cycles_definition", " MCPS = {0} ÷ seconds ÷ 10<sup>6</sup>, CPI = cycles ÷ instructions.", "MCPS = {0} ÷ 秒 ÷ 10<sup>6</sup>，CPI = cycles ÷ instructions。", "MCPS = {0} ÷ 秒 ÷ 10<sup>6</sup>，CPI = cycles ÷ instructions。"),
    ("mips.duration_cmdline", "the record command's --duration", "錄製指令的 --duration", "录制命令的 --duration"),
    ("mips.duration_samples", "first to last sample", "第一個到最後一個樣本", "第一个到最后一个样本"),
    ("mips.all", "All", "全部", "全部"),
    ("mips.name", "Name", "名稱", "名称"),
    ("mips.overall", "Overall", "整體", "整体"),
    ("mips.processes", "Processes (top {0})", "行程（前 {0}）", "进程（前 {0}）"),
    ("mips.threads", "Threads (top {0})", "執行緒（前 {0}）", "线程（前 {0}）"),
    ("mips.functions", "Functions (top {0}, self)", "函式（前 {0}，自身）", "函数（前 {0}，自身）"),
    ("mips.unit_rate", "million / s", "百萬／秒", "百万／秒"),
    ("mips.unit_stall", "% cycles", "% cycles", "% cycles"),
    ("mips.unit_mpki", "MPKI (per 1000 instructions)", "MPKI（每千指令）", "MPKI（每千指令）"),
    ("mips.unit_count", "count", "次數", "次数"),
    ("mips.extra_note", "Other events: million / s = the event's sampled periods added up ÷ the recording's seconds ÷ 10<sup>6</sup> (as MIPS / MCPS); stalled-cycles-* also as a share of the cycles (the event ÷ cpu-cycles); events named *miss* (cache-misses, branch-misses, ...) also as MPKI = the event ÷ instructions × 1000; tracepoints as counts only. Without cpu-cycles, % cycles shows “-”. With more events than hardware counters, simpleperf multiplexes them: each event counts only while it is scheduled, not scaled up, as MIPS / MCPS.", "其他事件：百萬／秒 = 該事件取樣 period 的加總 ÷ 錄製秒數 ÷ 10<sup>6</sup>（和 MIPS／MCPS 同一套）；stalled-cycles-* 另列佔 cycles 的 %（該事件數 ÷ cpu-cycles）；名稱含 miss 的（cache-misses、branch-misses 等）另列 MPKI = 該事件數 ÷ 指令數 × 1000；tracepoint 只列次數。沒錄 cpu-cycles 時 % cycles 顯示「-」。事件多於硬體計數器時 simpleperf 會分時多工，各事件都只計入被排上的時間，未做比例換算，和 MIPS／MCPS 相同。", "其他事件：百万／秒 = 该事件采样 period 的加总 ÷ 录制秒数 ÷ 10<sup>6</sup>（和 MIPS／MCPS 同一套）；stalled-cycles-* 另列占 cycles 的 %（该事件数 ÷ cpu-cycles）；名称含 miss 的（cache-misses、branch-misses 等）另列 MPKI = 该事件数 ÷ 指令数 × 1000；tracepoint 只列次数。没录 cpu-cycles 时 % cycles 显示“-”。事件多于硬件计数器时 simpleperf 会分时复用，各事件都只计入被排上的时间，未做比例换算，和 MIPS／MCPS 相同。"),
    // SimplePerf comparison (compare.rs).
    ("cmp.title", "SimplePerf Comparison", "SimplePerf 比較", "SimplePerf 比较"),
    ("cmp.base", "Base", "基準", "基准"),
    ("cmp.target", "Target {0}", "對照 {0}", "对照 {0}"),
    ("cmp.only", "Only {0}", "僅{0}", "仅{0}"),
    ("cmp.lack", "Missing {0}", "缺 {0}", "缺 {0}"),
    ("cmp.list_sep", ", ", "、", "、"),
    ("cmp.name", "Name", "名稱", "名称"),
    ("cmp.status", "Status", "狀態", "状态"),
    ("cmp.file", "File", "檔案", "文件"),
    ("cmp.seconds", "Seconds", "秒數", "秒数"),
    ("cmp.none", "none", "沒有", "没有"),
    ("cmp.load", "Load", "負載", "负载"),
    ("cmp.diff", "{0} diff", "{0} 差", "{0} 差"),
    ("cmp.diff_pct", "{0} diff %", "{0} 差 %", "{0} 差 %"),
    ("cmp.section", "Section", "區塊", "区块"),
    ("cmp.threads", "Threads (top {0})", "執行緒（前 {0}）", "线程（前 {0}）"),
    ("cmp.functions", "Functions (top {0}, self)", "函式（前 {0}，自身）", "函数（前 {0}，自身）"),
    ("cmp.thread", "Thread", "執行緒", "线程"),
    ("cmp.function", "Function", "函式", "函数"),
    ("cmp.csv_seconds", "{0} s", "{0} 秒", "{0} 秒"),
    ("cmp.no_instructions", "{0} has no instructions event (recorded: {1}), so no MIPS, IPC or CPI; record with Events cpu-cycles,instructions.", "{0} 沒有 instructions 事件（錄到：{1}），算不出 MIPS、IPC 與 CPI；錄製時 Events 選 cpu-cycles,instructions。", "{0} 没有 instructions 事件（录到：{1}），算不出 MIPS、IPC 与 CPI；录制时 Events 选 cpu-cycles,instructions。"),
    ("cmp.no_cycles", "{0} has no cpu-cycles event (recorded: {1}), so no MCPS, IPC or CPI; record with Events cpu-cycles,instructions.", "{0} 沒有 cpu-cycles 事件（錄到：{1}），算不出 MCPS、IPC 與 CPI；錄製時 Events 選 cpu-cycles,instructions。", "{0} 没有 cpu-cycles 事件（录到：{1}），算不出 MCPS、IPC 与 CPI；录制时 Events 选 cpu-cycles,instructions。"),
    ("cmp.by_mips", "Not every recording has cycles: rows are ranked by MIPS.", "不是每份錄製都有 cycles：負載改用 MIPS 排序。", "不是每份录制都有 cycles：负载改用 MIPS 排序。"),
    ("cmp.lengths", "The recordings differ in length ({0}–{1} s): MIPS / MCPS are per second, so they compare directly.", "錄製長度不同（{0}～{1} 秒）：MIPS／MCPS 都是每秒的量，可以直接比。", "录制长度不同（{0}～{1} 秒）：MIPS／MCPS 都是每秒的量，可以直接比。"),
    ("cmp.definition", "MIPS / MCPS (usage) = sampled instructions / cycles ÷ the recording's seconds ÷ 10<sup>6</sup>: what was used over the whole recording, not the rate while running; IPC = instructions ÷ cycles, CPI = cycles ÷ instructions, both from the totals. Under each cell: the difference from the base and as a % (the base is 100%). The heaviest rows by all recordings' {0} added up; threads match by “thread · process”, functions by “function [module]” (a function's own samples).", "MIPS／MCPS（佔用）= 取樣到的指令數／cycles ÷ 錄製秒數 ÷ 10<sup>6</sup>，是整段錄製裡用掉的量，不是執行時的速率；IPC = 指令數 ÷ cycles，CPI = cycles ÷ 指令數，都用總數算。每格下方是對基準的差與差 %（基準為 100%）。依全部錄製 {0} 相加的負載取最重的列；執行緒以「執行緒 · 行程」名稱對應，函式以「函式 [模組]」對應（函式是取樣落在它本身的量）。", "MIPS／MCPS（占用）= 采样到的指令数／cycles ÷ 录制秒数 ÷ 10<sup>6</sup>，是整段录制里用掉的量，不是运行时的速率；IPC = 指令数 ÷ cycles，CPI = cycles ÷ 指令数，都用总数算。每格下方是对基准的差与差 %（基准为 100%）。依全部录制 {0} 相加的负载取最重的行；线程以“线程 · 进程”名称对应，函数以“函数 [模块]”对应（函数是采样落在它本身的量）。"),
];

fn pick(entry: &(&str, &'static str, &'static str, &'static str), lang: Lang) -> &'static str {
    let text = match lang {
        Lang::En => entry.1,
        Lang::ZhTw => entry.2,
        Lang::ZhCn => entry.3,
    };
    if text.is_empty() { entry.1 } else { text }
}

/// The text of `key` in the current language (the key itself when there is none).
pub fn t(key: &'static str) -> &'static str {
    TEXTS
        .iter()
        .find(|entry| entry.0 == key)
        .map_or(key, |entry| pick(entry, lang()))
}

/// [`t`] with `{0}`, `{1}`, … replaced by `args`.
pub fn tf(key: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let mut text = t(key).to_owned();
    for (index, arg) in args.iter().enumerate() {
        text = text.replace(&format!("{{{index}}}"), &arg.to_string());
    }
    text
}

/// The whole table in the current language, as JSON for report_html.js.
pub fn js_table() -> String {
    let lang = lang();
    let map: serde_json::Map<String, serde_json::Value> = TEXTS
        .iter()
        .map(|entry| (entry.0.to_owned(), pick(entry, lang).into()))
        .collect();
    serde_json::Value::Object(map).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_text_has_three_languages_and_unique_keys() {
        let mut keys = std::collections::HashSet::new();
        for (key, en, tw, cn) in TEXTS {
            assert!(keys.insert(*key), "duplicate {key}");
            assert!(!en.is_empty() && !tw.is_empty() && !cn.is_empty(), "{key}");
            // Placeholders agree.
            for i in 0..6 {
                let p = format!("{{{i}}}");
                assert_eq!(en.contains(&p), tw.contains(&p), "{key} {p}");
                assert_eq!(en.contains(&p), cn.contains(&p), "{key} {p}");
            }
        }
        assert_eq!(Lang::from_tag("zh-CN"), Some(Lang::ZhCn));
        assert_eq!(Lang::from_tag("en-US"), Some(Lang::En));
        assert_eq!(Lang::from_tag("zh-tw"), Some(Lang::ZhTw));
        assert_eq!(Lang::from_tag("fr"), None);
    }
}
