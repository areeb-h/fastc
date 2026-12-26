#!/usr/bin/env bash
# The access log's cost (ADR 0063 section 12): /plaintext throughput of
# fastc/logged.fc, a `serve` route table, with std.http's access log
# written to /dev/null and with it turned off, in alternating rounds so
# drift hits both alike.
# The target is a median within 5%. When the rounds of one setting
# spread more than the difference between them, the machine can't tell
# and the verdict is "inconclusive", never a pass. Exits 1 only when
# the log is clearly over the target, and 2 when a server doesn't start.
# Usage: bash bench/http/log_overhead.sh [rounds] [seconds]
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
root="$(cd "$here/../.." && pwd)"
rounds="${1:-7}"
secs="${2:-4}"
conns="${CONNS:-50}"
# One CPU for the server and two for oha, apart, from the CPUs this
# process may use: 2 and 4-5 with six or more, as measured before.
read -r -a cpus < <(python3 -c 'import os; print(*sorted(os.sched_getaffinity(0)))')
if (( ${#cpus[@]} >= 6 )); then
    default_server="${cpus[2]}" default_oha="${cpus[4]},${cpus[5]}"
elif (( ${#cpus[@]} >= 3 )); then
    default_server="${cpus[0]}" default_oha="${cpus[1]},${cpus[2]}"
elif (( ${#cpus[@]} == 2 )); then
    default_server="${cpus[0]}" default_oha="${cpus[1]}"
else
    default_server="${cpus[0]}" default_oha="${cpus[0]}"
fi
server_cpus="${SERVER_CPUS:-$default_server}"
oha_cpus="${OHA_CPUS:-$default_oha}"

cd "$here"
mkdir -p build
cargo build -q --release --manifest-path "$root/Cargo.toml" -p fastc
"$root/target/release/fastc" build fastc/logged.fc -o build/fastc-logged

server_pid=""
stop() {
    if [[ -n "$server_pid" ]]; then
        kill "$server_pid" 2>/dev/null || true
        wait "$server_pid" 2>/dev/null || true
        server_pid=""
    fi
}
trap stop EXIT

rps() { # settings… -> requests per second
    # A port no other process holds, so the server answering is this one.
    port=$(python3 -c 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')
    # The log goes to stderr: to a file, this would time the disk as well.
    env "$@" PORT=$port WORKERS=1 taskset -c "$server_cpus" build/fastc-logged >/dev/null 2>/dev/null &
    server_pid=$!
    local ready=""
    for _ in $(seq 100); do
        if curl -fs "http://127.0.0.1:$port/plaintext" >/dev/null 2>&1; then
            ready=1
            break
        fi
        if ! kill -0 "$server_pid" 2>/dev/null; then
            break
        fi
        sleep 0.05
    done
    if [[ -z "$ready" ]]; then
        echo "the server ($*) didn't answer on port $port:" >&2
        stop
        # Again, to say why.
        env "$@" PORT=$port WORKERS=1 timeout 2 build/fastc-logged >/dev/null || true
        exit 2
    fi
    taskset -c "$oha_cpus" oha --no-tui -z 1s -c "$conns" "http://127.0.0.1:$port/plaintext" >/dev/null
    taskset -c "$oha_cpus" oha --no-tui --output-format json -z "${secs}s" -c "$conns" "http://127.0.0.1:$port/plaintext" |
        python3 -c "import json, sys; print(round(json.load(sys.stdin)['summary']['requestsPerSec']))"
    stop
}

on=() off=()
for i in $(seq "$rounds"); do
    on+=("$(rps FASTC_LOG_FORMAT=json)")
    off+=("$(rps FASTC_LOG=std.http=warn)")
    echo "round $i: log on ${on[-1]} req/s, off ${off[-1]} req/s"
done

python3 - "${on[*]}" "${off[*]}" <<'EOF'
import statistics, sys
on = [int(x) for x in sys.argv[1].split()]
off = [int(x) for x in sys.argv[2].split()]
m_on, m_off = statistics.median(on), statistics.median(off)
cost = (m_off - m_on) / m_off * 100
spread = max((max(xs) - min(xs)) / statistics.median(xs) * 100 for xs in (on, off))
print(f"median: log on {m_on:.0f} req/s, off {m_off:.0f} req/s; cost {cost:.1f}%; spread within a setting {spread:.1f}%")
if spread > max(cost, 5.0):
    print("verdict: inconclusive, the rounds of one setting differ more than the settings do")
elif cost <= 5.0:
    print("verdict: within the 5% target")
else:
    print("verdict: over the 5% target")
    sys.exit(1)
EOF
