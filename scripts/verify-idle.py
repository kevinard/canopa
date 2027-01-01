#!/usr/bin/env python3
"""canopa-idle with private Niri, logind FD inhibitors and isolated PAM policies."""
import argparse
import importlib.util
import json
import os
from pathlib import Path
import signal
import socket
import subprocess
import sys
import tempfile
import time
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('desktop', ROOT/'scripts/validate-desktop.py')
desktop = importlib.util.module_from_spec(spec)
spec.loader.exec_module(desktop)


def verify(binaries, session):
    root = session.runtime
    session.start_niri('prefer-no-csd\nanimations { off; }\nxwayland-satellite { off; }\nhotkey-overlay { skip-at-startup; }\n')
    niri = next(p for p in session.processes if p.args[0] == 'niri')
    session.env['DBUS_SYSTEM_BUS_ADDRESS'] = session.env['DBUS_SESSION_BUS_ADDRESS']
    session.env.pop('XDG_SESSION_ID', None)
    session.start(['/usr/bin/python3', str(ROOT/'scripts/desktop-fixture/lock-logind.py'), str(root)], 'logind.log')
    session.wait_for(lambda: (root/'logind-ready').exists(), 'private logind')
    session.start(['wtype', '-s', '600000'], 'keyboard.log')
    pam = root/'pam'
    pam.mkdir()
    module = root/'pam-interactive.so'
    subprocess.run(['cc', '-shared', '-fPIC', '-Wall', '-Wextra', str(ROOT/'scripts/desktop-fixture/lock-pam-interactive.c'), '-lpam', '-o', str(module)], check=True)
    (pam/'canopa-lock').write_text(f'auth required {module} password {root}\naccount required {module}\n')
    prefix = ['bwrap', '--ro-bind', '/', '/', '--dev', '/dev', '--bind', str(root), str(root), '--ro-bind', str(pam), '/etc/pam.d', '--die-with-parent']
    config_home = Path(session.env['XDG_CONFIG_HOME'])/'canopa'
    config_home.mkdir(parents=True)
    config = config_home/'config.kdl'
    # The shortest delays; logind's fixture suspends only its own records.
    config.write_text('schema-version 1\nlockscreen { auth-timeout 20; widgets "keyboard"; }\n'
                      'idle { ac { lock 5; displays-off 5; suspend 600; }; }\n')
    locker = binaries/'canopa-lock'
    idle = binaries/'canopa-idle'
    jobs = []
    stopped = False
    def events():
        return json.loads((root/'logind-state.json').read_text())
    def auth_count():
        try:
            return sum(line.endswith(' started') for line in (root/'auth-events').read_text().splitlines())
        except FileNotFoundError:
            return 0
    def run(*args):
        return session.run([*prefix, *map(str, args)])
    def start(command, name):
        log = (session.output/name).open('w')
        process = subprocess.Popen([*prefix, *map(str, command)], env=session.env, stdout=log, stderr=log, start_new_session=True)
        log.close()
        jobs.append(process)
        return process
    def notify_start(command, name):
        path = root/(name+'.sock')
        sock = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM)
        sock.bind(str(path))
        sock.settimeout(12)
        session.env['NOTIFY_SOCKET'] = str(path)
        process = session.start([*prefix, *map(str, command)], name+'.log')
        session.env.pop('NOTIFY_SOCKET')
        try:
            assert sock.recv(1024) == b'READY=1'
        finally:
            sock.close()
        return process
    def locked():
        session.wait_for(lambda: events()['locked'] and auth_count(), 'actual compositor lock and PAM prompt')
        time.sleep(.8)
    def unlock():
        session.run(['wtype', '-k', 'Left'])
        session.run(['wtype', '-d', '15', 'canopa-fixture-password', '-k', 'Return'])
        session.wait_for(lambda: not events()['locked'], 'authenticated unlock')
        time.sleep(.3)
    def bus(method, *args):
        return session.run(['busctl', '--address='+session.env['DBUS_SESSION_BUS_ADDRESS'], 'call', 'org.freedesktop.login1', '/org/freedesktop/login1', 'org.freedesktop.login1.Manager', method, *args])
    def status():
        return json.loads(run(locker, 'status'))
    try:
        listener = notify_start([locker, '--canopa-config', config, 'daemon'], 'listener')
        initial = status()
        assert initial['sleep_coordinator'] and not initial['ready'] and initial['session'] == 'canopa-fixture'
        assert any(e.get('inhibitor') == 'acquired' for e in events()['events'])
        supervisor = notify_start([idle, 'run'], 'idle')
        def idle_state():
            return run(idle, 'status').strip()
        assert idle_state() == 'active'
        locked()
        session.capture('automatic-lock.png')
        assert status()['ready']
        # Niri answers the request to turn the displays off; a refusal is logged.
        time.sleep(6)
        assert 'DisplaysOff' not in (session.output/'idle.log').read_text()
        assert run(idle, 'pause').strip() == 'paused' == idle_state()
        unlock()
        assert run(idle, 'toggle').strip() == 'active'
        # An application's inhibitor holds the actions off without a pause.
        (root/'logind-control.json').write_text(json.dumps({'blocked': 'idle', 'power-revision': 1}))
        session.wait_for(lambda: idle_state() == 'inhibited', 'logind idle inhibitor')
        before = len(events()['events'])
        time.sleep(7)
        assert not any('locked' in e and e['locked'] for e in events()['events'][before:]), 'locked while inhibited'
        assert run(idle, 'pause').strip() == 'paused'
        # A stalled compositor must not produce a readiness acknowledgement or
        # allow Canopa's own suspend command to request system sleep.
        niri.send_signal(signal.SIGSTOP)
        stopped = True
        before = len(events()['events'])
        request = start([idle, 'suspend'], 'failed-suspend.log')
        assert request.wait(timeout=9) != 0
        assert not any(e.get('sleep') == 'requested' for e in events()['events'][before:])
        assert not status()['ready']
        # An externally initiated sleep must keep the actual FD inhibitor until
        # the compositor replies. This is a real Unix FD passed over private D-Bus.
        bus('Suspend', 'b', 'false')
        pending = start([locker, 'ensure', '--timeout-ms', '300'], 'failed-ensure.log')
        assert pending.wait(timeout=4) != 0
        time.sleep(.3)
        assert not any(e.get('inhibitor') == 'released' or e.get('sleep') == 'performed' for e in events()['events'][before:])
        niri.send_signal(signal.SIGCONT)
        stopped = False
        locked()
        session.wait_for(lambda: any(e.get('sleep') == 'performed' for e in events()['events'][before:]), 'sleep after compositor acknowledgement')
        performed = [e for e in events()['events'][before:] if e.get('sleep') == 'performed']
        assert performed and all(e['locked'] for e in performed)
        assert any(e.get('locked') is True for e in events()['events'][before:])
        session.capture('sleep-lock.png')
        acquired = sum(e.get('inhibitor') == 'acquired' for e in events()['events'])
        bus('Resume')
        session.wait_for(lambda: sum(e.get('inhibitor') == 'acquired' for e in events()['events']) > acquired, 'fresh inhibitor after resume')
        unlock()
        # Explicit suspend also waits for locking before it calls logind.Suspend.
        before = len(events()['events'])
        request = start([idle, 'suspend'], 'explicit-suspend.log')
        locked()
        assert request.wait(timeout=8) == 0
        session.wait_for(lambda: any(e.get('sleep') == 'performed' for e in events()['events'][before:]), 'coordinated explicit sleep')
        assert all(e.get('locked') for e in events()['events'][before:] if e.get('sleep') in ('requested', 'performed'))
        bus('Resume')
        unlock()
        # Concurrent foreground callers share one PAM transaction, remain alive
        # while locked, and both finish only after the authenticated unlock.
        before = auth_count()
        first = start([locker], 'foreground-first.log')
        second = start([locker], 'foreground-second.log')
        locked()
        time.sleep(.3)
        assert auth_count() == before+1 and first.poll() is None and second.poll() is None
        current = status()
        run(locker, 'ensure')
        assert status()['generation'] == current['generation']
        unlock()
        assert first.wait(timeout=5) == 0 and second.wait(timeout=5) == 0
        # Losing the lock coordinator ends the idle service but preserves an
        # already active locker: nothing may suspend an unlocked session.
        first = start([locker], 'foreground-preserved.log')
        locked()
        listener.send_signal(signal.SIGTERM)
        listener.wait(timeout=5)
        session.processes.remove(listener)
        assert supervisor.wait(timeout=8) != 0
        session.processes.remove(supervisor)
        assert events()['locked']
        unlock()
        assert first.wait(timeout=5) != 0
        result = {'status': 'passed', 'checks': ['inhibitor before listener readiness',
            'automatic idle locking', 'displays off after the lock',
            'foreground locker lifetime and LockedHint integration', 'pause and toggle',
            'logind idle inhibitor holds the lock off',
            'own suspend refused before compositor readiness', 'ensure timeout cannot acknowledge stalled compositor',
            'external sleep holds real inhibitor FD', 'sleep follows compositor acknowledgement',
            'resume reacquires inhibitor', 'explicit suspend locks first', 'concurrent requests share one locker',
            'foreground clients wait for authenticated unlock', 'coordinator loss stops the idle service',
            'listener stop preserves active lock']}
        (session.output/'summary.json').write_text(json.dumps(result, indent=2)+'\n')
        print(json.dumps(result, indent=2))
    finally:
        if stopped:
            niri.send_signal(signal.SIGCONT)
        (session.output/'logind-events.json').write_text(json.dumps(events(), indent=2)+'\n')
        for process in jobs:
            if process.poll() is None:
                desktop.stop(process)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bin-dir', type=Path, default=ROOT/'target/debug')
    parser.add_argument('--output', type=Path, default=ROOT/'target/native-runs/verify-idle')
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='canopa-idle-') as temporary:
        root = Path(temporary)
        root.chmod(0o700)
        session = desktop.Session(root, args.output.resolve())
        try:
            verify(args.bin_dir.resolve(), session)
        finally:
            session.close()

if __name__ == '__main__':
    main()
