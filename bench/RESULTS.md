# Benchmark results

Run on 2026-12-15, 15:13 to 16:09, at `de9a663` with `pnpm bench:all`: three
full rounds on one Mac, focused, on power. Apple M4 Max, 36 GB, macOS 26.7.3,
Electron 45.7.0, xterm.js 6.0.0. Raw reports are in `bench/results/`.

VERDICT-ENGINE: PASS
VERDICT-UI: PASS-WITH-CHANGES

Two limits were missed as first written. Pat accepted both misses on 2026-12-15,
knowing the results, and changed the limits for later runs:

| Limit | Was | Now | This run against the new limit |
|---|---|---|---|
| App memory with no session | <= 350 MB | <= 450 MB | 407.8, 408.6, 407.7 |
| Engine memory change over 20 restarts | <= 5%, from before the first attach | <= 5%, from after it | 1.19, 1.82, 1.52 |

The table shows the run against the limits as they were. Nothing else changed.

| ID | What | Key | Runs 1, 2, 3 | Limit | Median |
|---|---|---|---|---|---|
| B1 | Engine memory, 300 terminals | `engine-screen.engine_footprint_mb` | 255.3, 254.6, 255.4 | <= 1,000 MB | Pass |
| B2 | App memory, 300 sessions, 8 shown | `parked300.electron_total_mb` | 969.1, 837.2, 847.5 | <= 900 MB | Pass |
| B2 | App memory, no session | `idle.electron_total_mb` | 407.8, 408.6, 407.7 | <= 350 MB | **Miss** |
| B3 | Flood of 100 MB | `flood.throughput_mb_s` | 51.03, 51.96, 52.62 | >= 20 MB/s | Pass |
| B3 | Frame p95 of the other panes in a flood | `flood.flood_frame_p95_ms` | 16.7, 16.7, 16.7 | <= 18 ms | Pass |
| B4 | Frame p95, 10 streams | `parked300.frame_p95_ms` | 17.1, 9.2, 10.1 | <= 18 ms | Pass |
| B4 | Frame p99 | `parked300.frame_p99_ms` | 17.6, 9.3, 10.3 | <= 33 ms | Pass |
| B4 | Dropped frames | `parked300.dropped_frame_pct` | 0.02, 0, 0 | <= 1% | Pass |
| B5 | Key to screen p50 | `latency.input_latency_p50_ms` | 21.1, 20.3, 19.8 | <= 25 ms | Pass |
| B5 | Key to screen p95 | `latency.input_latency_p95_ms` | 25.7, 25.6, 25.2 | <= 50 ms | Pass |
| B6 | First paint p95, 20 restarts | `restart.first_paint_p95_ms` | 749.6, 747.8, 741 | <= 750 ms | Pass |
| B6 | Cells that differ, 5 fixtures | `restart.screen_diff_cells` | 0, 0, 0 | 0 | Pass |
| B6 | Sessions lost | `restart.sessions_lost` | 0, 0, 0 | 0 | Pass |
| B6 | Engine memory change over 20 restarts | `restart.engine_footprint_change_pct` | 6.07, 6.55, 7.03 | <= 5% | **Miss** |
| B7 | Engine CPU, 290 idle | `engine-screen.cpu_idle_pct` | 0, 0, 0 | <= 1% of a core | Pass |
| B7 | Engine CPU, 10 streaming | `engine-screen.cpu_active_pct` | 22.01, 25.94, 33.38 | <= 40% of a core | Pass |
| B8 | Spawn p95 | `engine-screen.spawn_p95_ms` | 8.056, 7.702, 7.852 | <= 100 ms | Pass |
| B8 | 300 spawns in a row | `engine-screen.spawn_total_s` | 1.742, 1.653, 1.654 | <= 30 s | Pass |
| B10 | Events appended per second | `sqlite.sustained_events_per_sec` | 4998.4, 4998.7, 4997.4 | >= 2,000 | Pass |
| B10 | Commit p99 | `sqlite.p99_commit_ms` | 0.326, 0.208, 0.221 | <= 25 ms | Pass |
| B11 | Extreme colours: errors | `extreme-colors.renderer_errors` | 0, 0, 0 | 0 | Pass |
| B11 | Extreme colours: characters not drawn | `extreme-colors.characters_not_drawn_pct` | 0.217, 0.049, 0.423 | <= 1% | Pass |
| B11 | Extreme colours: footprint growth, second half | `extreme-colors.memory_growth_pct` | -1, 7.8, -0.1 | <= 10% | Pass |

B11 is judged on its worst run, the others on the median.

## The load

Speed is judged on 512 colours. This was decided by Pat on 2026-12-15, after the first
measurements, made with a new random 24-bit colour every few characters, missed
most limits. That load stays as B11: it has to be survived, not to be fast. No
limit was changed.

## The two misses

**App memory with no session, 408 MB against 350 MB.** The same in all three
runs. It is what Electron costs before Goober does anything. This figure counts
pages shared between Electron's four processes once for each. `footprint`, the
figure Activity Monitor shows, is 340 MB. It is not a better measure to pass
by: with 300 sessions `footprint` is 1,012 MB, because it also counts graphics
memory, and that would miss the 900 MB limit the other figure passes.

**Engine memory over 20 restarts, +6.1, +6.5, +7.0% against 5%.** Most of it is one step when
the app first connects (+12.4, +11.9, +13.9 MB). From the first restart to the twentieth it
grows 1.2, 1.8, 1.5%. That is not the shape of a leak, but 20 restarts cannot rule
out a slow one. The 8-hour soak has to.

## Close to a limit

- First paint p95 passes by 2 ms. The times fall into two groups, around 530 ms
  and 735 ms, so something waits about 200 ms in half of the starts.
- App memory with 300 sessions missed in the first run (969 MB) and passed in
  the other two (837 and 848 MB).

## Conditions

Load average 2.7 at the start, median 3.2, highest 9.4, on 14 cores. Other apps
were open, and a virtual machine was running. 12.7 GB of swap was in use.

## Not measured yet

R1 (memory of idle coding CLIs), R2 (another app for comparison), the hook
probe, and the notification and Keychain probes.
