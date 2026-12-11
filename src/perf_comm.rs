//! Process names from a perf.data's COMM records.
//!
//! The samples name a process only through its main thread (`tid == pid`): a process whose
//! main thread was never sampled has no name there, so the same thread is `GameThread ·
//! com.example` in one recording and a bare `GameThread` in another. simpleperf writes a
//! COMM record for every thread alive when the recording starts (and the kernel one for
//! each later rename), so the main thread's COMM names the process whether it ran or not.

use std::collections::HashMap;
use std::io::{BufReader, Read, Seek};
use std::path::Path;

const MAGIC: &[u8; 8] = b"PERFILE2";
const PERF_RECORD_COMM: u32 = 3;

/// The name of every process with a COMM record for its main thread (the last one wins, as
/// a rename or exec replaces the earlier). An unreadable or non-perf file gives none.
pub fn process_names(path: &Path) -> HashMap<u32, String> {
    std::fs::File::open(path)
        .ok()
        .and_then(|file| read_process_names(BufReader::with_capacity(1 << 20, file)).ok())
        .unwrap_or_default()
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn read_process_names(mut file: impl Read + Seek) -> std::io::Result<HashMap<u32, String>> {
    let invalid = || std::io::Error::from(std::io::ErrorKind::InvalidData);
    // magic, header size, attr size, attrs {offset, size}, data {offset, size}.
    let mut header = [0u8; 56];
    file.read_exact(&mut header)?;
    if &header[..8] != MAGIC {
        return Err(invalid());
    }
    let (data_offset, data_size) = (u64_at(&header, 40), u64_at(&header, 48));
    file.seek(std::io::SeekFrom::Start(data_offset))?;
    let mut names = HashMap::new();
    let mut left = data_size;
    let mut record = Vec::new();
    while left >= 8 {
        let mut head = [0u8; 8];
        file.read_exact(&mut head)?;
        let kind = u32_at(&head, 0);
        let size = u16::from_le_bytes([head[6], head[7]]) as u64;
        if size < 8 || size > left {
            break;
        }
        left -= size;
        let body = (size - 8) as usize;
        if kind != PERF_RECORD_COMM || body < 8 {
            file.seek_relative(body as i64)?;
            continue;
        }
        record.resize(body, 0);
        file.read_exact(&mut record)?;
        let (pid, tid) = (u32_at(&record, 0), u32_at(&record, 4));
        if pid != tid {
            continue;
        }
        let comm = &record[8..];
        let comm = &comm[..comm.iter().position(|&b| b == 0).unwrap_or(comm.len())];
        let comm = String::from_utf8_lossy(comm).into_owned();
        if !comm.is_empty() {
            names.insert(pid, comm);
        }
    }
    Ok(names)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A perf.data of `records` (type, body) in its data section.
    fn perf_data(records: &[(u32, Vec<u8>)]) -> Vec<u8> {
        let mut data = Vec::new();
        for (kind, body) in records {
            data.extend(kind.to_le_bytes());
            data.extend(0u16.to_le_bytes());
            data.extend(((body.len() + 8) as u16).to_le_bytes());
            data.extend(body);
        }
        let mut file = MAGIC.to_vec();
        for value in [104u64, 0, 0, 0, 104, data.len() as u64] {
            file.extend(value.to_le_bytes());
        }
        file.resize(104, 0);
        file.extend(data);
        file
    }

    fn comm(pid: u32, tid: u32, name: &str) -> (u32, Vec<u8>) {
        let mut body = pid.to_le_bytes().to_vec();
        body.extend(tid.to_le_bytes());
        body.extend(name.as_bytes());
        body.resize((body.len() + 8) & !7, 0);
        (PERF_RECORD_COMM, body)
    }

    #[test]
    fn main_thread_comm_names_the_process_last_one_winning() {
        let file = perf_data(&[
            comm(7, 7, "zygote64"),
            (9, vec![0; 24]),
            comm(7, 8, "GameThread"),
            comm(7, 7, "com.aprofiler.powertest"),
            comm(9, 9, "surfaceflinger"),
        ]);
        let names = read_process_names(std::io::Cursor::new(file)).unwrap();
        assert_eq!(names.len(), 2);
        assert_eq!(names[&7], "com.aprofiler.powertest");
        assert_eq!(names[&9], "surfaceflinger");
    }

    #[test]
    fn not_a_perf_data_gives_no_names() {
        assert!(read_process_names(std::io::Cursor::new(vec![0u8; 64])).is_err());
        assert!(process_names(Path::new("no/such/perf.data")).is_empty());
    }
}
