# Benchmarks

Tools that measure whether the planned stack is fast and small enough. They are
not part of the product, and nothing under `crates/` may depend on them. The
terminal code they measure is the real one, `crates/goober-pty`, and programs are
started the way the engine starts them. `scripts/smoke-300.sh` measures the
engine itself, through its socket.

```sh
cargo build --release
target/release/engine-bench run --grid screen --json out.json
target/release/engine-bench sqlite
```

Measure release builds only, on a machine that is plugged in and otherwise
idle. Every command uses `GOOBER_DATA_DIR` if it is set, refuses the real data
directory, and otherwise creates a temporary directory and removes it at the
end. Megabytes are 1,000,000 bytes.

## `engine-bench run`

Starts `--sessions` terminals one after the other. Each prints `--scrollback`
lines and goes quiet. After `--idle-duration` seconds, `--active` of them stream
`--bytes-per-sec` each for `--duration` seconds. Memory is measured at the end
of that, with the streams still running. Then every terminal is attached to
once and the snapshots are timed.

| Option | Default | |
|---|---|---|
| `--sessions` | 300 | |
| `--active` | 10 | Terminals that stream |
| `--scrollback` | 2000 | Lines each terminal prints first. Not a history size |
| `--bytes-per-sec` | 1000000 | Per active terminal |
| `--colors` | `512` | Of everything the terminals print: 512 fixed ones, or `random` for any of 16 million. Also for `serve` |
| `--grid` | `screen` | `screen`, `alacritty2000` or `none` |
| `--cols`, `--rows` | 120, 40 | |
| `--duration` | 60 | Seconds of streaming |
| `--idle-duration` | 60 | Seconds of idle CPU measurement |
| `--json` | standard output | Report file |

The grid modes differ in one thing only, the live grid. All three keep the
512 KiB output ring and a thread per terminal, so `screen` minus `none` is the
cost of the screens, and `alacritty2000` minus `screen` the cost of live
history.

| Key | Meaning |
|---|---|
| `engine_footprint_mb` | `phys_footprint` from `footprint`, what Activity Monitor shows. Includes compressed memory. `memory_source` is `ps_rss` if the tool was missing |
| `engine_rss_mb` | Resident size from `ps` |
| `uptime_at_measurement_s` | Age of the process when those two were read |
| `memory_timeline` | The same two at every stage of the run |
| `footprint_after_snapshots_mb` | After attaching to every terminal |
| `footprint_per_session_kb` | Growth since before the first terminal, divided by sessions |
| `ring_mb`, `live_history_lines_max` | What the terminals say they hold |
| `spawn_p95_ms`, `spawn_total_s` | Until the program is running, and for all of them |
| `snapshot_p95_ms` | From the attach call to a complete snapshot, streams running |
| `cpu_idle_pct`, `cpu_active_pct` | Engine only, as a percentage of one core |
| `stream_mb_per_s` | What the active terminals really delivered: `stream_bytes` in `stream_s`, from when all of them stream |
| `samples` | The smaller of the spawn and snapshot sample counts |

Good to know when reading them:

- Every session prints different text, seeded by its number, so nothing can be
  shared between them.
- A printed line is full width and changes colour every 8 to 12 characters.
  That is dense for real output. It makes 2,000 lines overflow the ring, so
  `screen` is measured at its largest.
- The colours make no difference to the engine, which keeps them in the cell
  either way: the footprint of 300 terminals is 255 to 256 MB with both. They
  do to a view; see [shell/README.md](shell/README.md).
- CPU does not include the load generators. It also does not include sending
  output to a view, because nothing is attached. `serve` covers that.
- The run fails if a terminal ends early, if attaching sends a program any
  input, or if a process is left over.

## `engine-bench sqlite`

Offers `--events-per-sec` events for `--seconds` to one writer thread. Each is
its own transaction unless `--batch` is raised: an append to a log guarded by
triggers, a text row, and a projection update, in WAL mode with
`synchronous=NORMAL`. `sustained_events_per_sec` is `events` in `elapsed_s`,
which runs to the last commit, so falling behind lowers it.
`--events-per-sec 0` finds the ceiling.

## The search index

```sh
GOOBER_SEARCH_DOCS=200000 cargo test --release -p goober-search search_latency -- --ignored --nocapture
```

Fills a store with that many things of every kind, a third of them files, by way
of events, and writes `bench/results/search-latency.json`. `queries` are whole
searches with 20 results of each kind and their marks, and the text is the
beginning of words in use. `commands_with_index` and `commands_without_index` are
the same commands on the same database. While the index is made again another
thread writes a message every few milliseconds, and `write_beside_it` is how long
each of these took. For a purge, `finished_after` is when its text is out of every
file, and `longest_wait_of_others` the longest that one small write took
meanwhile. Every purge makes the drive empty its cache several times, and
`of_nothing` is how long that alone takes. `purge_after_that` comes right after a workspace went to the Trash and
waits for the words of its files, up to 20,000. Commands, purges and the rebuild wait for the drive, so other
programs that write make them slower. `load_averages` are those before and after.

## `engine-bench serve`

Starts the same terminals as `run`, then serves them on a Unix socket until its
standard input closes or it gets `shutdown`. It prints one line when ready:

```json
{"socket": "/…/run/engine.sock", "pid": 123, "terminals": 300}
```

Keep its standard input open for as long as it should live. Terminals are
numbered from 0, and the first `--active` of them start streaming when sent a
carriage return. The next one stops them.

**This is not the engine's protocol.** It has the planned framing, credit and
attach behaviour so that a client can be measured against them. There is no
handshake or token; the socket is mode 0600 in a 0700 directory.

### Frames

A 4-byte big-endian payload length, a type byte, then the payload. The length
does not count itself or the type byte. An unknown type or an oversize frame
closes the connection.

| Type | Direction | Payload | Limit |
|---|---|---|---|
| `0x01` control | both | JSON | 4 MiB |
| `0x02` output | server to client | 4-byte big-endian terminal id, then bytes | 256 KiB |
| `0x03` credit | client to server | 4-byte big-endian terminal id, 4-byte big-endian byte count | 8 bytes |

Requests are `{"id", "method", "params"}`, answered by `{"id", "result"}` or
`{"id", "error"}`. Output frames may arrive between a request and its response.

| Method | Parameters | Result |
|---|---|---|
| `list` | | `terminals` |
| `spawn` | `program`, `cols`, `rows` | `terminal`, `pid`. `program` is arguments for `loadgen`, such as `["--wait", "flood", "--mb=100"]` |
| `attach` | `terminal` | `cols`, `rows`, `snapshot_bytes`, `offset`, `snapshot_ms` |
| `detach` | `terminal` | |
| `input` | `terminal`, `data` (text) | |
| `resize` | `terminal`, `cols`, `rows` | |
| `screen` | `terminal` | `cells` (rows of `[text, fg, bg, attributes]`), `cursor`, `cols`, `rows` |
| `stats` | | Memory, `cpu_s`, `uptime_s`, and bytes in and out per terminal |
| `close` | `terminal` | `status` |
| `shutdown` | | |

A cell's colour is `null` for the default, a palette index, or `"#rrggbb"`. Its
attributes are bits: bold 1, dim 2, italic 4, underline 8, inverse 16, hidden
32, strikeout 64. The second half of a wide character has empty text.

### Attaching

1. Send `attach`. The response gives `snapshot_bytes`.
2. The first `snapshot_bytes` bytes of output for that terminal are the
   snapshot. They need no credit. Write them to a terminal emulator of `cols` by
   `rows`. They begin with a full reset, so it may have content already.
3. Everything after that is live output and spends credit. Grant some to start,
   and more as the emulator finishes parsing. Credit adds up.

Output is sent at once after a pause, and otherwise every 16 ms or 128 KiB.
With no credit left, the server queues up to 1 MiB for the view and then stops
reading the terminal, which makes the program wait.

When a program ends and all its output was sent, the client gets
`{"event": "ended", "terminal"}`.

The engine has already answered every query in the output. The snapshot contains
none, but live output does, so **a client must drop what its emulator sends in
reply** to device, cursor, mode and colour queries.

## `loadgen`

The programs inside the terminals. `engine-bench` contains them, so it needs no
second binary; `target/release/loadgen` is for trying them by hand.

| Mode | |
|---|---|
| `idle-fill --lines N [--then-stream RATE]` | Print lines, then nothing. With `--then-stream`, each line typed starts or stops a stream |
| `stream --bytes-per-sec R` | Coloured text at a steady rate |
| `flood --mb N` | Coloured text as fast as possible, then exit |
| `redraw --fps N` | Repaint a full-screen program |
| `echo` | Print back every byte typed |

`--seed` changes the text, `--cols` and `--rows` the layout, and `--wait` holds
everything back until a line is typed. The first three print in 512 fixed
colours, or with `--colors random` in any of 16 million, with the same
characters and colour changes. `redraw` uses the 256-colour palette.
