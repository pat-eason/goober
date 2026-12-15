//! `engine-bench serve`: terminals behind a Unix socket.
//!
//! Stands in for the engine while the UI is benchmarked. It has the framing,
//! the credit scheme and the attach behaviour of the planned protocol, and
//! none of its authentication. The methods are listed in `bench/README.md`.

use std::collections::HashMap;
use std::io::{BufReader, Write};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use goober_pty::{
    OutputStream, Received, Screen, ScreenCell, ScreenColor, TermSize, Terminal, raise_nofile,
};
use serde_json::{Value, json};

use crate::Result;
use crate::data_dir::DataDir;
use crate::fleet::{Fleet, FleetArgs, Launcher};
use crate::metrics::{cpu_time, mb, memory, round};
use crate::protocol::{CONTROL, CREDIT, MAX_OUTPUT, OUTPUT, parse_credit, read_frame, write_frame};

#[derive(clap::Args)]
pub struct Args {
    #[command(flatten)]
    fleet: FleetArgs,
}

/// Output is held back this long to send fewer, larger frames. The first
/// output after a pause goes out at once.
const COALESCE: Duration = Duration::from_millis(16);

/// How often a pump checks whether it should stop.
const CHECK: Duration = Duration::from_millis(200);

struct Server {
    terminals: Mutex<HashMap<u32, Arc<Terminal>>>,
    next_id: AtomicU32,
    launcher: Launcher,
    data_dir: DataDir,
    started: Instant,
    stopping: Mutex<bool>,
    stop: Condvar,
}

pub fn serve(args: Args) -> Result<()> {
    let started = Instant::now();
    raise_nofile()?;
    let data_dir = DataDir::open()?;
    let run_dir = data_dir.path().join("run");
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&run_dir)?;
    let socket = run_dir.join("engine.sock");
    let listener = bind(&socket)?;

    let fleet = Fleet::spawn(&args.fleet, data_dir.path())?;
    fleet.wait_until_filled()?;
    let Fleet {
        terminals,
        launcher,
        ..
    } = fleet;
    let count = terminals.len() as u32;
    let server = Arc::new(Server {
        terminals: Mutex::new(
            (0..count)
                .zip(terminals.into_iter().map(Arc::new))
                .collect(),
        ),
        next_id: AtomicU32::new(count),
        launcher,
        data_dir,
        started,
        stopping: Mutex::new(false),
        stop: Condvar::new(),
    });
    println!(
        "{}",
        json!({"socket": socket, "pid": std::process::id(), "terminals": count})
    );
    std::io::stdout().flush()?;

    // Whoever started this ends it by closing its input, or with `shutdown`.
    let on_input = Arc::clone(&server);
    thread::spawn(move || {
        let _ = std::io::copy(&mut std::io::stdin(), &mut std::io::sink());
        on_input.shut_down();
    });
    let on_accept = Arc::clone(&server);
    thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let server = Arc::clone(&on_accept);
            thread::spawn(move || {
                if let Err(err) = Client::run(server, client) {
                    eprintln!("engine-bench: connection closed: {err}");
                }
            });
        }
    });

    let stopping = server
        .stopping
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    drop(server.stop.wait_while(stopping, |stopping| !*stopping));
    let terminals = std::mem::take(&mut *server.terminals());
    for terminal in terminals.values() {
        terminal.terminate(Duration::from_secs(2));
    }
    std::fs::remove_file(socket)?;
    Ok(())
}

fn bind(socket: &PathBuf) -> Result<UnixListener> {
    if UnixStream::connect(socket).is_ok() {
        return Err("another server is using this data directory".into());
    }
    let _ = std::fs::remove_file(socket);
    let listener = UnixListener::bind(socket)?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

impl Server {
    fn terminals(&self) -> MutexGuard<'_, HashMap<u32, Arc<Terminal>>> {
        self.terminals
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn terminal(&self, params: &Value) -> Result<(u32, Arc<Terminal>)> {
        let id = number(params, "terminal")?;
        let terminal = self.terminals().get(&id).cloned();
        Ok((id, terminal.ok_or("no such terminal")?))
    }

    fn shut_down(&self) {
        *self.stopping.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.stop.notify_all();
    }

    fn spawn(&self, params: &Value) -> Result<Value> {
        let program: Vec<String> = serde_json::from_value(params["program"].clone())?;
        let terminal = self.launcher.start(&program, size(params)?)?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let pid = terminal.pid();
        self.terminals().insert(id, Arc::new(terminal));
        Ok(json!({"terminal": id, "pid": pid}))
    }

    fn close(&self, params: &Value) -> Result<Value> {
        let (id, terminal) = self.terminal(params)?;
        let status = terminal.terminate(Duration::from_secs(2));
        self.terminals().remove(&id);
        Ok(json!({"status": format!("{status:?}")}))
    }

    fn stats(&self) -> Result<Value> {
        let uptime = self.started.elapsed().as_secs_f64();
        let memory = memory(self.data_dir.path())?;
        let terminals: Vec<Value> = self
            .terminals()
            .iter()
            .map(|(id, terminal)| {
                let stats = terminal.stats();
                json!({
                    "terminal": id,
                    "output_bytes": stats.output_bytes,
                    "input_bytes": stats.input_bytes,
                    "ended": terminal.exit_status().is_some(),
                })
            })
            .collect();
        Ok(json!({
            "engine_footprint_mb": mb(memory.footprint),
            "engine_rss_mb": mb(memory.rss),
            "memory_source": memory.source,
            "cpu_s": round(cpu_time()?.as_secs_f64(), 3),
            "uptime_s": round(uptime, 3),
            "terminals": terminals,
        }))
    }
}

/// One connection.
struct Client {
    server: Arc<Server>,
    socket: Arc<Mutex<UnixStream>>,
    attached: HashMap<u32, Arc<Credit>>,
}

impl Client {
    fn run(server: Arc<Server>, socket: UnixStream) -> Result<()> {
        let mut requests = BufReader::new(socket.try_clone()?);
        let mut client = Self {
            server,
            socket: Arc::new(Mutex::new(socket)),
            attached: HashMap::new(),
        };
        while let Some(frame) = read_frame(&mut requests)? {
            match frame.kind {
                CONTROL => client.request(&serde_json::from_slice(&frame.payload)?)?,
                CREDIT => {
                    let (terminal, bytes) = parse_credit(&frame.payload)?;
                    // Credit for a terminal that was just detached is late.
                    if let Some(credit) = client.attached.get(&terminal) {
                        credit.grant(bytes);
                    }
                }
                _ => return Err("clients do not send output".into()),
            }
        }
        Ok(())
    }

    fn request(&mut self, request: &Value) -> Result<()> {
        let id = &request["id"];
        let method = request["method"].as_str().unwrap_or_default();
        if method == "attach" {
            return self.attach(id, &request["params"]);
        }
        let result = self.call(method, &request["params"]);
        self.respond(id, result)?;
        if method == "shutdown" {
            self.server.shut_down();
        }
        Ok(())
    }

    fn respond(&self, id: &Value, result: Result<Value>) -> Result<()> {
        let response = match result {
            Ok(result) => json!({"id": id, "result": result}),
            Err(err) => json!({"id": id, "error": err.to_string()}),
        };
        Ok(send(
            &self.socket,
            CONTROL,
            &[response.to_string().as_bytes()],
        )?)
    }

    fn call(&mut self, method: &str, params: &Value) -> Result<Value> {
        let server = &self.server;
        match method {
            "list" => {
                let mut ids: Vec<u32> = server.terminals().keys().copied().collect();
                ids.sort_unstable();
                Ok(json!({ "terminals": ids }))
            }
            "spawn" => server.spawn(params),
            "close" => server.close(params),
            "detach" => {
                self.attached.remove(&number(params, "terminal")?);
                Ok(json!({}))
            }
            "input" => {
                let data = params["data"].as_str().ok_or("data must be a string")?;
                server.terminal(params)?.1.write_input(data.as_bytes())?;
                Ok(json!({}))
            }
            "resize" => {
                server.terminal(params)?.1.resize(size(params)?)?;
                Ok(json!({}))
            }
            "screen" => {
                let screen = server.terminal(params)?.1.screen();
                Ok(screen_json(&screen.ok_or("no live grid in this mode")?))
            }
            "stats" => server.stats(),
            "shutdown" => Ok(json!({})),
            _ => Err(format!("unknown method {method:?}").into()),
        }
    }

    /// Respond, send the snapshot, then stream live output as credit allows.
    fn attach(&mut self, id: &Value, params: &Value) -> Result<()> {
        let (terminal, handle) = match self.server.terminal(params) {
            Ok(found) => found,
            Err(err) => return self.respond(id, Err(err)),
        };
        let started = Instant::now();
        let attachment = handle.attach();
        let snapshot = attachment.snapshot;
        let response = json!({
            "terminal": terminal,
            "cols": snapshot.size.cols,
            "rows": snapshot.size.rows,
            "snapshot_bytes": snapshot.vt.len(),
            "offset": snapshot.offset,
            "snapshot_ms": round(started.elapsed().as_secs_f64() * 1e3, 3),
        });
        self.respond(id, Ok(response))?;
        for part in snapshot.vt.chunks(MAX_OUTPUT) {
            send(&self.socket, OUTPUT, &[&terminal.to_be_bytes(), part])?;
        }

        let credit = Arc::new(Credit::default());
        // Attaching again replaces, and so ends, an earlier attachment.
        self.attached.insert(terminal, Arc::clone(&credit));
        let pump = Pump {
            terminal,
            output: attachment.output,
            credit: Arc::downgrade(&credit),
            socket: Arc::clone(&self.socket),
        };
        thread::spawn(move || pump.run());
        Ok(())
    }
}

fn send(socket: &Mutex<UnixStream>, kind: u8, parts: &[&[u8]]) -> std::io::Result<()> {
    let mut socket = socket.lock().unwrap_or_else(PoisonError::into_inner);
    write_frame(&mut *socket, kind, parts)
}

/// Bytes the client has said it will take.
#[derive(Default)]
struct Credit {
    bytes: Mutex<u64>,
    granted: Condvar,
}

impl Credit {
    fn lock(&self) -> MutexGuard<'_, u64> {
        self.bytes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn grant(&self, bytes: u32) {
        *self.lock() += u64::from(bytes);
        self.granted.notify_all();
    }

    /// Wait a moment for credit and return what there is, spending none.
    fn available(&self) -> u64 {
        let bytes = self.lock();
        let waited = self
            .granted
            .wait_timeout_while(bytes, CHECK, |bytes| *bytes == 0);
        *waited.unwrap_or_else(PoisonError::into_inner).0
    }

    fn spend(&self, bytes: usize) {
        *self.lock() -= bytes as u64;
    }
}

/// Moves live output of one attached terminal to the client.
struct Pump {
    terminal: u32,
    output: OutputStream,
    /// Gone once the client detaches or disconnects.
    credit: std::sync::Weak<Credit>,
    socket: Arc<Mutex<UnixStream>>,
}

impl Pump {
    fn run(self) {
        let mut last_sent: Option<Instant> = None;
        while let Some(credit) = self.credit.upgrade() {
            let available = credit.available();
            if available == 0 {
                continue;
            }
            let limit = MAX_OUTPUT.min(available as usize);
            let mut data = match self.output.recv(limit, CHECK) {
                Received::Data(data) => data,
                Received::TimedOut => continue,
                Received::Ended => break,
            };
            while data.len() < limit {
                let since = last_sent.map_or(COALESCE, |at| at.elapsed());
                let Some(left) = COALESCE.checked_sub(since).filter(|d| !d.is_zero()) else {
                    break;
                };
                match self.output.recv(limit - data.len(), left) {
                    Received::Data(more) => data.extend(more),
                    Received::TimedOut | Received::Ended => break,
                }
            }
            credit.spend(data.len());
            if send(&self.socket, OUTPUT, &[&self.terminal.to_be_bytes(), &data]).is_err() {
                return;
            }
            last_sent = Some(Instant::now());
        }
        if self.credit.strong_count() > 0 {
            let event = json!({"event": "ended", "terminal": self.terminal});
            let _ = send(&self.socket, CONTROL, &[event.to_string().as_bytes()]);
        }
    }
}

fn number<T: TryFrom<u64>>(params: &Value, name: &str) -> Result<T> {
    let value = params[name].as_u64().and_then(|n| T::try_from(n).ok());
    value.ok_or_else(|| format!("{name} must be a small whole number").into())
}

fn size(params: &Value) -> Result<TermSize> {
    Ok(TermSize::new(
        number(params, "cols")?,
        number(params, "rows")?,
    ))
}

/// Each cell is `[text, foreground, background, attributes]`. A colour is null
/// for the default, a palette index, or `"#rrggbb"`.
fn screen_json(screen: &Screen) -> Value {
    let color = |color| match color {
        ScreenColor::Default => Value::Null,
        ScreenColor::Indexed(index) => json!(index),
        ScreenColor::Rgb(r, g, b) => json!(format!("#{r:02x}{g:02x}{b:02x}")),
    };
    let attributes = |cell: &ScreenCell| {
        let set = [
            cell.bold,
            cell.dim,
            cell.italic,
            cell.underline,
            cell.inverse,
            cell.hidden,
            cell.strikeout,
        ];
        (0..)
            .zip(set)
            .map(|(bit, on)| u32::from(on) << bit)
            .sum::<u32>()
    };
    let rows: Vec<Vec<Value>> = screen
        .rows
        .iter()
        .map(|row| {
            row.iter()
                .map(|cell| json!([cell.text, color(cell.fg), color(cell.bg), attributes(cell)]))
                .collect()
        })
        .collect();
    json!({
        "cols": screen.size.cols,
        "rows": screen.size.rows,
        "cursor": {"row": screen.cursor.0, "col": screen.cursor.1},
        "cells": rows,
    })
}
