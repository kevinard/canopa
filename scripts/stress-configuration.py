#!/usr/bin/env python3
"""Repeat compiled Notify suites under optional load and record startup phases.

Build first: bash scripts/test-notify.sh --test integration --no-run
Pass its executable path from Cargo's output. Each run uses a fresh private bus.
"""

import argparse
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time


def pressure():
    return {kind: Path(f'/proc/pressure/{kind}').read_text()
            for kind in ['cpu', 'memory', 'io']}


def free_space(artifacts):
    return {str(path): shutil.disk_usage(path).free
            for path in [artifacts.resolve(), Path(tempfile.gettempdir())]}


def startup_phases(trace):
    """Seconds each traced process spent reaching every phase from the previous one."""
    processes = []
    current = {}
    ticks = os.sysconf('SC_CLK_TCK')
    for line in trace.read_text().splitlines() if trace.exists() else []:
        pid, seconds, name = line.split(' ', 2)
        if name.startswith('exec '):
            # A reused PID starts a new process.
            current[pid] = [('exec', int(name[5:]) / ticks)]
            processes.append((int(pid), current[pid]))
        elif pid in current:
            # Daemons opened inside the test process have no start of their own.
            current[pid].append((name, float(seconds)))
    return [dict(pid=pid, last=phases[-1][0], total=round(phases[-1][1] - phases[0][1], 2),
                 phases={name: round(max(0, at - before), 2)
                         for (_, before), (name, at) in zip(phases, phases[1:])})
            for pid, phases in processes]


def slowest(processes):
    phases = {}
    for process in processes:
        for name, seconds in process['phases'].items():
            phases[name] = max(seconds, phases.get(name, 0))
    return phases


def repeat(command, stopped, running, log):
    """Keep a workload such as a build running until the stress run ends."""
    while not stopped.is_set():
        running[:] = [subprocess.Popen(command, shell=True, stdout=log,
                                       stderr=subprocess.STDOUT, start_new_session=True)]
        if stopped.is_set():
            kill_group(running[0])
        if running[0].wait() != 0 and not stopped.is_set():
            # A workload that cannot start must not spin.
            stopped.wait(1)


def kill_group(child):
    try:
        os.killpg(child.pid, signal.SIGKILL)
    except ProcessLookupError:
        pass


def terminate(_signal, _frame):
    # Supervisor cancellation must release workers and the detached test group.
    raise KeyboardInterrupt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--test-binary', type=Path, required=True)
    parser.add_argument('--artifacts', type=Path, required=True)
    parser.add_argument('--runs', type=int, default=5)
    parser.add_argument('--cpu-workers', type=int, default=0)
    parser.add_argument('--suite', action='append',
                        help='Test module, default configuration_intake; repeatable')
    parser.add_argument('--load-command',
                        help='Shell command repeated during the runs, such as a build')
    args = parser.parse_args()
    signal.signal(signal.SIGTERM, terminate)
    if not 1 <= args.runs <= 100 or not 0 <= args.cpu_workers <= 64:
        parser.error('runs must be 1..100 and cpu-workers 0..64')
    binary = args.test_binary.resolve(strict=True)
    suites = args.suite or ['configuration_intake']
    args.artifacts.mkdir(parents=True, mode=0o700, exist_ok=False)
    artifacts = args.artifacts.resolve()
    toolchain = subprocess.run(['rustc', '-Vv'], capture_output=True, text=True).stdout
    workers = []
    results = []
    stopped = threading.Event()
    workload = []
    load_log = (artifacts / 'load.log').open('w')
    load = threading.Thread(target=repeat, args=(args.load_command, stopped, workload, load_log))
    try:
        if args.load_command:
            load.start()
        for _ in range(args.cpu_workers):
            workers.append(subprocess.Popen([sys.executable, '-c', 'while True: pass']))
        for index in range(args.runs):
            before = pressure()
            start = time.monotonic()
            trace = artifacts / f'run-{index + 1}.phases'
            with (artifacts / f'run-{index + 1}.log').open('w') as log:
                child = subprocess.Popen(['dbus-run-session', '--', str(binary),
                                          *(f'{suite}::' for suite in suites), '--nocapture'],
                                         stdout=log, stderr=subprocess.STDOUT,
                                         env={**os.environ, 'CANOPA_NOTIFY_STARTUP_TRACE': str(trace)},
                                         start_new_session=True)
                code = 'interrupted'
                try:
                    code = child.wait(timeout=120)
                except subprocess.TimeoutExpired:
                    code = 'timeout'
                finally:
                    # Includes daemon children if libtest panicked or timed out.
                    kill_group(child)
                    child.wait()
                    processes = startup_phases(trace)
                    result = dict(run=index + 1, result=code, seconds=time.monotonic() - start,
                                  pressure_before=before, pressure_after=pressure(),
                                  free_bytes=free_space(artifacts),
                                  slowest_phases=slowest(processes), processes=processes)
                    results.append(result)
                    print(f'run {index + 1}: {code} ({result["seconds"]:.2f}s) '
                          f'{json.dumps(result["slowest_phases"])}', flush=True)
    finally:
        stopped.set()
        for child in workload:
            kill_group(child)
        if load.is_alive():
            load.join()
        for worker in workers:
            worker.terminate()
        for worker in workers:
            worker.wait()
        load_log.close()
        (artifacts / 'results.json').write_text(json.dumps(
            dict(binary=str(binary), suites=suites, cpu_workers=args.cpu_workers,
                 load_command=args.load_command, toolchain=toolchain,
                 cpus=sorted(os.sched_getaffinity(0)), results=results), indent=2) + '\n')
    return int(any(result['result'] != 0 for result in results))


if __name__ == '__main__':
    sys.exit(main())
