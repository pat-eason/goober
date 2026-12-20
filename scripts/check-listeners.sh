#!/usr/bin/env bash
# Goober listens on its Unix socket and nowhere else (I1), with one exception:
# the sign-in with ChatGPT listens on 127.0.0.1 for one callback, in one file
# (docs/SECURITY.md, "Signing in with ChatGPT"). Fails when a TCP listener or
# socket, a UDP socket, an address of the Internet family or an HTTP server
# appears in crates/*/src outside that file, and when that file binds anything
# but 127.0.0.1 and port 0, or more than once. Tests are exempt: blocks under
# #[cfg(test)] and files named *_tests.rs or testing.rs.
# Usage: check-listeners.sh [repo-root]
set -euo pipefail
. "$(dirname "$0")/lib/gate.sh"
gate_init "${1:-}"

scope='^crates/[^/]+/src/.*\.rs$'
place=crates/goober-chatgpt-auth/src/listener.rs
# Files that only tests compile, each named with the line that makes it so.
# A file whose `#[cfg(test)]` goes away is no longer exempt.
tests_only='crates/goober-chat/src/provider/stub.rs'
for file in $tests_only; do
  parent=$(dirname "$file")/mod.rs
  name=$(basename "$file" .rs)
  if [ -f "$file" ] && ! grep -B1 -x "mod $name;" "$parent" 2>/dev/null | grep -qx '#\[cfg(test)\]'; then
    gate_fail "$file is exempt as a file of tests, and $parent does not compile it for tests only"
  fi
done
exempt="^($place|$(printf '%s' "$tests_only" | tr ' ' '|'))\$"

# A listener, a socket that could be one, or what it is made from.
sockets='(TcpListener|TcpSocket|UdpSocket|SockaddrIn6?([^A-Za-z0-9_]|$)|sockaddr_in6?([^A-Za-z0-9_]|$)|SockAddr::|AF_INET6?([^A-Za-z0-9_]|$)|AddressFamily::Inet6?([^A-Za-z0-9_]|$)|Domain::IPV[46]|socket2::)'
gate_fail_if_output "a listener or an Internet socket outside of $place" \
  "$(gate_rust "$scope" "$exempt" | grep -E "$sockets" || true)"

# HTTP servers, by their crates.
servers='(^|[^A-Za-z0-9_])(axum|actix_web|actix_http|warp|tiny_http|rouille|tide|poem|rocket|salvo|tower_http)::|hyper(_util)?::server'
gate_fail_if_output "an HTTP server; the sign-in reads its one request by itself" \
  "$(gate_rust "$scope" | grep -E "$servers" || true)"
gate_fail_if_output "an HTTP server crate" \
  "$(gate_grep -E '^(axum|actix-web|actix-http|warp|tiny_http|rouille|tide|poem|rocket|salvo|tower-http)[[:space:]]*=|features[[:space:]]*=.*"server"' \
    '^crates/[^/]+/Cargo\.toml$' || true)"

# The one place: one bind, to 127.0.0.1 and port 0, and no other address.
if [ -f "$place" ]; then
  code=$(gate_rust "^$place\$")
  binds=$(printf '%s\n' "$code" | grep -c 'bind(' || true)
  if [ "$binds" -ne 1 ]; then gate_fail "$place has $binds binds instead of one"; fi
  gate_fail_if_output "$place binds something else than 127.0.0.1 and port 0" \
    "$(printf '%s\n' "$code" | grep 'bind(' | grep -vF 'bind(SocketAddr::from((Ipv4Addr::LOCALHOST, 0)))' || true)"
  gate_fail_if_output "$place names another address" \
    "$(printf '%s\n' "$code" | grep -E 'UNSPECIFIED|Ipv6Addr|"[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|0\.0\.0\.0|set_reuse(addr|port)\(true' || true)"
elif [ -f Cargo.toml ] && [ -d crates/goober-chatgpt-auth ]; then
  gate_fail "$place is missing"
fi

gate_done
