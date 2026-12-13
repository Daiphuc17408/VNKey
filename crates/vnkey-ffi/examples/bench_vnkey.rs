use std::fs;
use std::hint::black_box;
use std::time::Instant;

use vnkey_core::{InputLanguage, KeyCode, KeyEvent, VietnameseMethod, VnkeyEngine};
use vnkey_ffi::{
    VnkeyActionKind, VnkeyEngineHandle, VnkeyError, VnkeyInputContextHandle, VnkeyKeyEvent,
    vnkey_context_create, vnkey_context_destroy, vnkey_context_last_action,
    vnkey_context_last_commit, vnkey_context_last_preedit, vnkey_engine_create,
    vnkey_engine_destroy, vnkey_process_key,
};

const KEY_CHAR: i32 = 0;
const KEY_SPACE: i32 = 4;
const WARMUP_EVENTS: usize = 5_000;
const BENCH_EVENTS: usize = 100_000;
const SAMPLE_PHRASE: &str = "vieetj nam quee huowng ";

fn read_vm_rss_kb() -> u64 {
    let Ok(status) = fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest
                .split_whitespace()
                .next()
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
        }
    }
    0
}

fn read_io_bytes() -> (u64, u64) {
    let Ok(io) = fs::read_to_string("/proc/self/io") else {
        return (0, 0);
    };
    let mut read_b = 0;
    let mut write_b = 0;
    for line in io.lines() {
        if let Some(v) = line.strip_prefix("read_bytes:") {
            read_b = v.trim().parse().unwrap_or(0);
        } else if let Some(v) = line.strip_prefix("write_bytes:") {
            write_b = v.trim().parse().unwrap_or(0);
        }
    }
    (read_b, write_b)
}

fn report_stats(
    label: &str,
    latencies_ns: &mut [u64],
    total_ns: u128,
    io_before: (u64, u64),
    io_after: (u64, u64),
) {
    latencies_ns.sort_unstable();
    let len = latencies_ns.len();
    let p50 = latencies_ns[len * 50 / 100];
    let p95 = latencies_ns[len * 95 / 100];
    let p99 = latencies_ns[len * 99 / 100];
    let throughput = (len as f64) / (total_ns as f64 / 1_000_000_000.0);
    let rss_kb = read_vm_rss_kb();
    println!(
        "[{label}] events={len} p50={p50}ns p95={p95}ns p99={p99}ns throughput={throughput:.0} ev/s wall_ms={:.2} rss={rss_kb} KiB io_delta=({}, {}) bytes",
        total_ns as f64 / 1_000_000.0,
        io_after.0.saturating_sub(io_before.0),
        io_after.1.saturating_sub(io_before.1),
    );
}

fn build_core_events(count: usize) -> Vec<KeyEvent> {
    let chars: Vec<char> = SAMPLE_PHRASE.chars().collect();
    (0..count)
        .map(|i| {
            let ch = chars[i % chars.len()];
            if ch == ' ' {
                KeyEvent::press(KeyCode::Space)
            } else {
                KeyEvent::char_press(ch)
            }
        })
        .collect()
}

fn build_ffi_events(count: usize) -> Vec<VnkeyKeyEvent> {
    let chars: Vec<char> = SAMPLE_PHRASE.chars().collect();
    (0..count)
        .map(|i| {
            let ch = chars[i % chars.len()];
            if ch == ' ' {
                VnkeyKeyEvent {
                    key_code: KEY_SPACE,
                    unicode_scalar: 0x0020,
                    raw_code: 0x0020,
                    modifiers: 0,
                    is_release: false,
                }
            } else {
                VnkeyKeyEvent {
                    key_code: KEY_CHAR,
                    unicode_scalar: ch as u32,
                    raw_code: ch as u32,
                    modifiers: 0,
                    is_release: false,
                }
            }
        })
        .collect()
}

fn main() {
    println!(
        "VNKey M6 Benchmark (release): idle_rss={} KiB",
        read_vm_rss_kb()
    );

    // 1. vnkey-core benchmark
    let core_warmup = build_core_events(WARMUP_EVENTS);
    let core_events = build_core_events(BENCH_EVENTS);
    let mut engine = VnkeyEngine::new(InputLanguage::Vn, VietnameseMethod::Telex).expect("engine");
    for ev in &core_warmup {
        black_box(engine.process_key(ev).expect("core warmup"));
    }
    let io_before = read_io_bytes();
    let mut core_lat = Vec::with_capacity(BENCH_EVENTS);
    let t_start = Instant::now();
    for ev in &core_events {
        let t0 = Instant::now();
        let action = engine.process_key(ev).expect("core bench");
        black_box(action);
        core_lat.push(t0.elapsed().as_nanos() as u64);
    }
    let total_ns = t_start.elapsed().as_nanos();
    let io_after = read_io_bytes();
    report_stats("vnkey-core", &mut core_lat, total_ns, io_before, io_after);

    // 2. vnkey-ffi benchmark
    let mut eng: VnkeyEngineHandle = 0;
    let mut ctx: VnkeyInputContextHandle = 0;
    assert_eq!(
        unsafe { vnkey_engine_create(&raw mut eng) },
        VnkeyError::Ok as i32
    );
    assert_eq!(
        unsafe { vnkey_context_create(eng, &raw mut ctx) },
        VnkeyError::Ok as i32
    );

    let ffi_warmup = build_ffi_events(WARMUP_EVENTS);
    let ffi_events = build_ffi_events(BENCH_EVENTS);
    let mut buf = [0u8; 256];
    let mut out_len = 0usize;
    let mut action_kind = 0i32;

    for ev in &ffi_warmup {
        assert_eq!(unsafe { vnkey_process_key(ctx, ev) }, VnkeyError::Ok as i32);
    }

    let io_before = read_io_bytes();
    let mut ffi_lat = Vec::with_capacity(BENCH_EVENTS);
    let t_start = Instant::now();
    for ev in &ffi_events {
        let t0 = Instant::now();
        assert_eq!(unsafe { vnkey_process_key(ctx, ev) }, VnkeyError::Ok as i32);
        assert_eq!(
            unsafe { vnkey_context_last_action(ctx, &raw mut action_kind) },
            VnkeyError::Ok as i32
        );
        if action_kind == VnkeyActionKind::Commit as i32
            || action_kind == VnkeyActionKind::CommitAndPreedit as i32
        {
            let _ = unsafe {
                vnkey_context_last_commit(ctx, buf.as_mut_ptr(), buf.len(), &raw mut out_len)
            };
        }
        if action_kind == VnkeyActionKind::UpdatePreedit as i32
            || action_kind == VnkeyActionKind::CommitAndPreedit as i32
        {
            let _ = unsafe {
                vnkey_context_last_preedit(ctx, buf.as_mut_ptr(), buf.len(), &raw mut out_len)
            };
        }
        black_box(out_len);
        ffi_lat.push(t0.elapsed().as_nanos() as u64);
    }
    let total_ns = t_start.elapsed().as_nanos();
    let io_after = read_io_bytes();
    report_stats("vnkey-ffi", &mut ffi_lat, total_ns, io_before, io_after);

    let _ = vnkey_context_destroy(ctx);
    let _ = vnkey_engine_destroy(eng);
}
