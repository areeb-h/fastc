#!/usr/bin/env python3
"""Build and validate before measuring. All generated artifacts stay in target/."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import time

ROOT = Path(__file__).resolve().parents[2]
SOURCE = Path(__file__).resolve().parent
OUT = ROOT / 'target/selfhost-scanner'

def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], cwd=ROOT, check=True, **kwargs)

def capture(args):
    return run(args, text=True, stdout=subprocess.PIPE).stdout

def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--check-only', action='store_true')
    parser.add_argument('--sanitize', action='store_true', help='Sanitize generated C/runtime; check only')
    parser.add_argument('--string-match', action='store_true', help='Compare canonical and automatic string matching in the same process')
    args = parser.parse_args()
    global OUT
    if args.string_match:
        OUT = OUT / 'string-match'
    OUT.mkdir(parents=True, exist_ok=True)
    cargo = shutil.which('cargo') or str(Path.home() / '.cargo/bin/cargo')
    rustc = shutil.which('rustc') or str(Path.home() / '.cargo/bin/rustc')
    cc = os.environ.get('CC', 'cc')
    run([cargo, 'build', '--release', '-p', 'fastc', '-p', 'fastc_syntax'])
    fastc = ROOT / 'target/release/fastc'
    # Every optional optimization is off: measure the current canonical emitter.
    env = os.environ.copy()
    for key in list(env):
        if key.startswith('FASTC_'):
            env.pop(key)
    env['FASTC_OPT_PROFILE'] = 'canonical'
    generated = capture_with_env([fastc, 'explain-c', SOURCE.relative_to(ROOT) / 'scanner.fc'], env)
    (OUT / 'scanner.generated.c').write_text(generated)
    if args.string_match:
        automatic = OUT/'automatic'
        automatic.mkdir(exist_ok=True)
        env['FASTC_OPT_PROFILE'] = 'auto'
        for flag in ('PIPELINE_LAYOUT', 'OWNERSHIP_MOVE', 'OWNERSHIP_BORROW', 'SYMBOLIC', 'PREDICATE', 'SIMD', 'SIMD_WIDE'):
            env['FASTC_' + flag] = '0'
        env['FASTC_STRING_MATCH'] = '1'
        auto_c = capture_with_env([fastc, 'explain-c', SOURCE.relative_to(ROOT) / 'scanner.fc'], env)
        if 'fc_str_slice_view(' not in auto_c or 'fc_str_slice(' in auto_c:
            raise RuntimeError('automatic substring lowering did not engage')
        if 'fc_str_eq(' in auto_c:
            raise RuntimeError('automatic keyword dispatch did not engage')
        (automatic/'scanner.generated.c').write_text(auto_c)
    flags = ['-std=gnu11', '-O3', '-Wall', '-Wextra', '-Werror', '-I', ROOT/'runtime/include', '-I', OUT]
    if args.sanitize:
        flags += ['-fsanitize=address,undefined', '-fno-sanitize-recover=all', '-fno-omit-frame-pointer']
    sources = [SOURCE/'bridge.c', *sorted((ROOT/'runtime/src').glob('*.c'))]
    objects = []
    started = time.perf_counter()
    for source in sources:
        obj = OUT/(source.stem+'.o')
        run([cc, *flags, '-c', source, '-o', obj])
        objects.append(obj)
    archive = OUT/'libscanner.a'
    archive.unlink(missing_ok=True)
    run(['ar', 'rcs', archive, *objects])
    if args.string_match:
        exports = ['scanner_init', 'scanner_finish', 'scanner_text', 'scanner_text_free',
                   'scanner_keyword', 'scanner_tokens', 'scanner_digest', 'scanner_keywords',
                   'scanner_count_start', 'scanner_count_calls', 'scanner_count_bytes',
                   'scanner_count_stop', 'scanner_generated_main']
        defines = [f'-D{name}=auto_{name}' for name in exports]
        run([cc, '-I', automatic, *flags, *defines, '-c', SOURCE/'bridge.c', '-o', OUT/'auto-bridge.o'])
        auto_archive = OUT/'libscanner_auto.a'
        auto_archive.unlink(missing_ok=True)
        run(['ar', 'rcs', auto_archive, OUT/'auto-bridge.o'])
    c_compile_seconds = time.perf_counter()-started
    # Link the *existing* Rust keyword function, not a rewritten approximation.
    lib = ROOT/'target/release/libfastc_syntax.rlib'
    common = [rustc, '--edition=2021', '-O', SOURCE/'driver.rs', '--extern', f'fastc_syntax={lib}', '-L', ROOT/'target/release/deps', '-L', OUT, '-l', 'static=scanner', '-l', 'm']
    if args.string_match:
        common += ['--cfg', 'string_match_comparison', '-l', 'static=scanner_auto']
    if args.sanitize:
        common += ['-C', 'link-arg=-fsanitize=address,undefined', '-C', 'link-arg=-lasan', '-C', 'link-arg=-lubsan']
    binary = OUT/('check-san' if args.sanitize else 'scanner-bench')
    run([*common, '-o', binary])
    check_env = os.environ.copy()
    # LeakSanitizer cannot run under this execution host's process tracing.
    # Fastc's own tracker is enabled in check mode and still checks live blocks.
    if args.sanitize:
        check_env['ASAN_OPTIONS'] = 'detect_leaks=0'
        asan = capture([cc, '-print-file-name=libasan.so']).strip()
        if not Path(asan).is_file():
            raise RuntimeError('sanitizer check requires GCC libasan')
        check_env['LD_PRELOAD'] = asan
    checked = run([binary, 'check'], env=check_env, text=True, stdout=subprocess.PIPE).stdout
    print(checked, end='')
    if args.check_only or args.sanitize:
        return
    raw = capture([binary, 'bench'])
    (OUT/'samples.csv').write_text('corpus,implementation,sample,repetitions,units,nanoseconds\n'+raw)
    metrics_binary = OUT/'scanner-allocations'
    run([*common, '--cfg', 'allocation_metrics', '-o', metrics_binary])
    allocations = capture([metrics_binary, 'allocations'])
    (OUT/'allocations.csv').write_text('corpus,implementation,allocation_and_resize_calls,cumulative_requested_bytes\n'+allocations)
    rows = list(csv.DictReader(raw.splitlines(), fieldnames=['corpus','implementation','sample','repetitions','units','nanoseconds']))
    summary = {}
    for row in rows:
        key = (row['corpus'], row['implementation'])
        summary.setdefault(key, []).append(int(row['nanoseconds'])/int(row['repetitions'])/1e6)
    stats = {f'{c}/{i}': {'min_ms': min(v), 'median_ms': statistics.median(v), 'max_ms': max(v)} for (c,i),v in summary.items()}
    report = {'validation': checked.strip(), 'rustc': capture([rustc,'--version']).strip(), 'cc': capture([cc,'--version']).splitlines()[0], 'machine': platform.machine(), 'cpu': next((x.split(':',1)[1].strip() for x in Path('/proc/cpuinfo').read_text().splitlines() if x.startswith('model name')), 'unknown'), 'c_compile_seconds_including_runtime': c_compile_seconds, 'samples_per_mode': 10, 'flags': {'rust': '-O, no LTO', 'C': '-O3, no LTO', 'FASTC_STRING_MATCH': '0/1 same process' if args.string_match else '0'}, 'source_sha256': {p.name: hashlib.sha256(p.read_bytes()).hexdigest() for p in [SOURCE/'scanner.fc', SOURCE/'bridge.c', SOURCE/'driver.rs', SOURCE/'run.py']}, 'stats': stats}
    (OUT/'results.json').write_text(json.dumps(report, indent=2)+'\n')
    print(json.dumps(report, indent=2))
    print(allocations, end='')

def capture_with_env(args, env):
    return run(args, env=env, text=True, stdout=subprocess.PIPE).stdout

if __name__ == '__main__':
    main()
