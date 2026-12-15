# 0001: Rust engine, Electron window

**Status:** accepted. A Rust engine in its own process, with an Electron window
that uses xterm.js for terminals.

Approved: Pat, 2026-12-15

The benchmark decided it: `VERDICT-ENGINE: PASS`, `VERDICT-UI:
PASS-WITH-CHANGES`. Two limits were missed and changed with the results known;
[bench/RESULTS.md](../../bench/RESULTS.md) has the numbers, the misses and why
they were accepted. See `bench/README.md` and `bench/shell/README.md` for how it
is measured. The probes below are still open and do not hold up the engine.

The sections below are filled in by a person, because macOS asks for permission
and only a person can answer that. `scripts/verify-probes.sh` fails while a line
still says TODO.

## notification_probe

Run `scripts/probe-notification.sh`. It packages the benchmark app ad-hoc signed
with the bundle id and entitlements of the product, shows a notification, then
does the same with a changed build.

- run 1: TODO appears: yes|no, click_reaches_app: yes|no
- run 2: TODO appears: yes|no, click_reaches_app: yes|no

## keychain_probe

Run `scripts/probe-keychain.sh`. Two ad-hoc signed builds each write, read and
delete one entry. The third line is the case that an update creates: the new
build reads what the old one wrote.

- run 1: TODO prompted: yes|no
- run 2: TODO prompted: yes|no
- build 2 reads the entry of build 1: TODO prompted: yes|no

If a run stops half-way, remove its entry with
`security delete-generic-password -s app.goober.bench`.
