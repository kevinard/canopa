#!/usr/bin/env python3
"""Verify staged package paths without host service changes."""
import configparser
import importlib.util
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import unittest
from unittest import mock
from xml.etree import ElementTree

ROOT = Path(__file__).resolve().parents[1]


def module(name):
    spec = importlib.util.spec_from_file_location(name.replace('-', '_'), ROOT / 'scripts' / f'{name}.py')
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


install = module('install-system')
attributions = module('dependency-attributions')
documentation = module('package-documentation')


class SystemInstallTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory(prefix='canopa-system-test-')
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.bin = self.root / 'bin'
        self.bin.mkdir()
        for name in install.PROGRAMS:
            path = self.bin / name
            path.write_text('#!/bin/sh\nexit 0\n')
            path.chmod(0o755)
        self.frontend = self.root / 'frontend-build.json'
        self.compositor = self.root / 'niri-build.json'
        builds = {self.frontend: 'frontend', self.compositor: 'niri'}
        notice = self.root / 'LICENSE'
        notice.write_text('Original fork license\n')

        def verify_build(receipt, kind):
            self.assertEqual(kind, builds[receipt])
            pin = install.desktop_sharing.fork_sources.pin(install.desktop_sharing.FORKS[kind])
            metadata = dict(fork=install.desktop_sharing.FORKS[kind],
                            upstream={key: pin[key] for key in install.desktop_sharing.fork_sources.ORIGIN_FIELDS},
                            sha256='a' * 64)
            if 'cargo_git' in pin:
                metadata['cargo_git'] = {name: {key: spec[key] for key in ('repository', 'commit', 'packages')}
                                         for name, spec in pin['cargo_git'].items()}
            if 'subprojects' in pin:
                metadata['subprojects'] = {key: value for key, value in pin['subprojects'].items() if key != 'description'}
            notices = {Path(name): notice for name in install.desktop_sharing.expected_notices(kind)}
            return self.bin / 'canopa-shell', metadata, notices

        verifier = mock.patch.object(install.desktop_sharing, 'verified_build', side_effect=verify_build)
        verifier.start()
        self.addCleanup(verifier.stop)

    def test_desktop_staging_uses_system_paths_and_does_not_enable_units(self):
        destination = self.root / 'desktop'
        receipt = self.root / 'cups-build.json'
        with mock.patch.object(install.print_runtime, 'stage') as print_client:
            install.stage(destination, self.bin, frontend=self.frontend, print_client=receipt)
        print_client.assert_called_once_with(destination / 'usr', receipt)
        for name in install.PROGRAMS:
            self.assertTrue(os.access(destination / 'usr/bin' / name, os.X_OK))
        units = destination / 'usr/lib/systemd/user'
        for path in units.glob('*.service'):
            text = path.read_text()
            self.assertNotIn('%h/.local/bin', text)
            # Only the assistive services are for people to enable.
            self.assertEqual('[Install]' in text, 'canopa-screen-' in path.name)
        self.assertEqual(list(destination.rglob('*.wants')), [])
        self.assertIn('CANOPA_SESSION=1', (units / 'canopa-session.target').read_text())
        self.assertIn('/usr/bin/stasis', (units / 'canopa-idle.service').read_text())
        service = 'org.freedesktop.FileManager1.service'
        self.assertFalse((destination / 'usr/share/dbus-1/services' / service).exists())
        activation = (destination / 'usr/share/canopa/dbus-1/services' / service).read_text()
        self.assertIn('Name=org.freedesktop.FileManager1\n', activation)
        self.assertIn('Exec=/usr/bin/canopa-files --daemon\n', activation)
        self.assertTrue((destination / 'usr/share/applications/org.canopa.Files.desktop').is_file())
        service = 'org.freedesktop.Notifications.service'
        self.assertFalse((destination / 'usr/share/dbus-1/services' / service).exists())
        activation = (destination / 'usr/share/canopa/dbus-1/services' / service).read_text()
        self.assertIn('Name=org.freedesktop.Notifications\n', activation)
        self.assertIn('Exec=/usr/bin/canopa-notify daemon --service\n', activation)
        self.assertIn('SystemdService=canopa-notify.service\n', activation)
        settings = (destination / 'usr/share/dbus-1/services/org.canopa.Settings.service').read_text()
        self.assertIn('Name=org.canopa.Settings\n', settings)
        self.assertIn('Exec=/usr/bin/canopa-settings\n', settings)
        self.assertTrue((destination / 'etc/pam.d/canopa-lock').is_file())
        self.assertFalse((destination / 'etc/greetd/config.toml').exists())
        data = destination / 'usr/share/xdg-desktop-portal'
        portal = configparser.ConfigParser(interpolation=None)
        portal.optionxform = str
        portal.read(data / 'canopa-portals.conf')
        self.assertEqual(dict(portal['preferred']), {
            'default': 'canopa;gtk;',
            'org.freedesktop.impl.portal.Notification': 'canopa-notify;',
            'org.freedesktop.impl.portal.Secret': 'gnome-keyring;',
        })
        descriptor = configparser.ConfigParser(interpolation=None)
        descriptor.read(data / 'portals/canopa.portal')
        self.assertEqual(set(descriptor['portal']['Interfaces'].strip(';').split(';')), {
            'org.freedesktop.impl.portal.' + name for name in (
                'Settings', 'FileChooser', 'AppChooser', 'Access', 'Account', 'Background', 'DynamicLauncher',
                'Lockdown', 'Wallpaper', 'Screenshot', 'ScreenCast', 'RemoteDesktop', 'Clipboard',
                'InputCapture', 'GlobalShortcuts', 'Usb',
            )
        })
        self.assertTrue(os.access(destination / 'usr/lib/canopa/xdg-desktop-portal', os.X_OK))
        self.assertTrue((destination / 'usr/share/licenses/canopa/xdg-desktop-portal/COPYING').is_file())
        frontend = json.loads((destination / 'usr/share/canopa/portal-frontend-provenance.json').read_text())
        self.assertEqual(frontend['source']['upstream']['repository'], 'https://github.com/kevinard/xdg-desktop-portal')
        self.assertEqual(frontend['source']['subprojects']['paths'], ['subprojects/gvdb', 'subprojects/libglnx'])
        self.assertFalse((destination / 'usr/lib/xdg-desktop-portal').exists())
        self.assertIn('ExecStart=/usr/lib/canopa/portal-frontend',
                      (units / 'xdg-desktop-portal.service.d/50-canopa.conf').read_text())
        wireplumber = destination / 'usr/share/wireplumber'
        self.assertTrue((wireplumber / 'scripts/canopa-screencast.lua').is_file())
        self.assertTrue((wireplumber / 'wireplumber.conf.d/90-canopa-screencast.conf').is_file())
        for path in (destination / 'usr/share/applications').glob('*.desktop'):
            subprocess.run(['desktop-file-validate', str(path)], check=True)
        for name in ('org.canopa.Files', 'org.canopa.Settings'):
            launcher = configparser.ConfigParser(interpolation=None)
            launcher.optionxform = str
            launcher.read(destination / f'usr/share/applications/{name}.desktop')
            entry = launcher['Desktop Entry']
            metainfo = ElementTree.parse(destination / f'usr/share/metainfo/{name}.metainfo.xml')
            self.assertEqual(metainfo.findtext('id'), name)
            self.assertEqual(metainfo.findtext('launchable'), f'{name}.desktop')
            language = '{http://www.w3.org/XML/1998/namespace}lang'
            for tag, key in (('name', 'Name'), ('summary', 'Comment')):
                texts = {f'{key}[{text.get(language)}]' if text.get(language) else key: text.text
                         for text in metainfo.findall(tag)}
                self.assertEqual(texts, {k: v for k, v in entry.items() if k.split('[')[0] == key})

    def test_debian_staging_uses_its_pam_stack(self):
        for family, include in (('arch', 'auth include system-auth'), ('debian', '@include common-auth')):
            destination = self.root / family
            install.stage(destination, self.bin, frontend=self.frontend, family=family)
            self.assertIn(include, (destination / 'etc/pam.d/canopa-lock').read_text())
        with self.assertRaisesRegex(ValueError, 'Arch only'):
            install.stage(self.root / 'oo7', self.bin, component='oo7', family='debian')

    def test_frontend_dispatch_requires_the_canopa_session(self):
        stock = self.bin / 'stock'
        private = self.bin / 'private'
        for binary in (stock, private):
            binary.write_text(f'#!/bin/sh\nprintf "%s\\n" {binary.name} "$XDG_CURRENT_DESKTOP" "$@"\n')
            binary.chmod(0o755)
        script = (ROOT / 'packaging/system/canopa-portal-frontend').read_text().replace(
            '/usr/lib/canopa/xdg-desktop-portal', str(private))
        arch, debian = '/usr/lib/xdg-desktop-portal', '/usr/libexec/xdg-desktop-portal'
        missing = str(self.bin / 'missing')
        wrapper = script.replace(debian, missing).replace(arch, str(stock))
        on_debian = script.replace(debian, str(stock)).replace(arch, missing)
        self.assertEqual(subprocess.check_output(
            ['sh', '-c', on_debian, 'portal-frontend'], text=True,
            env={**os.environ, 'CANOPA_SESSION': '', 'XDG_CURRENT_DESKTOP': 'gnome'}).splitlines(),
            ['stock', 'gnome'])
        for active, session_desktop, desktop, selected, portal_desktop in [
                ('1', 'canopa', 'niri', 'private', 'canopa:niri'),
                ('1', 'canopa', 'canopa:niri', 'private', 'canopa:niri'),
                ('1', 'niri', 'niri', 'stock', 'niri'),
                ('', 'canopa', 'canopa', 'stock', 'canopa')]:
            with self.subTest(active=active, session_desktop=session_desktop, desktop=desktop):
                result = subprocess.check_output(['sh', '-c', wrapper, 'portal-frontend', '--version'],
                    env={**os.environ, 'CANOPA_SESSION': active, 'XDG_SESSION_DESKTOP': session_desktop,
                         'XDG_CURRENT_DESKTOP': desktop}, text=True)
                self.assertEqual(result.splitlines(), [selected, portal_desktop, '--version'])

    def test_login_and_compositor_packages_preserve_ownership_and_provenance(self):
        login = self.root / 'login'
        (self.bin / 'canopa-greeter-displays').write_text('#!/bin/sh\nexit 0\n')
        install.stage(login, self.bin, component='login')
        self.assertFalse((login / 'etc/greetd/config.toml').exists())
        self.assertIn('canopa-greeter', (login / 'usr/lib/sysusers.d/canopa-login.conf').read_text())
        greetd = login / 'usr/share/canopa/greetd'
        self.assertIn('--compositor niri"', (greetd / 'canopa.toml').read_text())
        self.assertIn('--compositor cage"', (greetd / 'canopa-cage.toml').read_text())
        self.assertIn('--compositor weston"', (greetd / 'canopa-weston.toml').read_text())
        for name in ('canopa.toml', 'canopa-cage.toml', 'canopa-weston.toml'):
            text = (greetd / name).read_text()
            self.assertIn('/usr/bin/canopa-greeter session', text)
            self.assertIn('user = "canopa-greeter"', text)
        helper = login / 'usr/lib/canopa/greeter-displays'
        self.assertTrue(helper.is_file() and helper.stat().st_mode & 0o111)
        policy = (login / 'usr/share/polkit-1/actions/org.canopa.greeter.policy').read_text()
        # pkexec runs exactly the installed helper.
        self.assertIn('<annotate key="org.freedesktop.policykit.exec.path">/usr/lib/canopa/greeter-displays</annotate>', policy)
        compositor = self.root / 'compositor'
        install.stage(compositor, self.bin, self.compositor, component='compositor')
        self.assertTrue((compositor / 'usr/lib/canopa/niri').is_file())
        self.assertFalse((compositor / 'usr/bin/niri').exists())
        self.assertEqual(os.readlink(compositor / 'usr/bin/canopa-niri'), '/usr/lib/canopa/niri')
        record = json.loads((compositor / 'usr/share/canopa/compositor-provenance.json').read_text())
        pin = json.loads((ROOT / 'packaging/forks.json').read_text())['niri']
        self.assertEqual(record['source']['upstream']['repository'], 'https://github.com/kevinard/niri')
        self.assertEqual(record['source']['upstream']['commit'], pin['commit'])
        self.assertEqual(record['source']['upstream']['archive_sha256'], pin['archive_sha256'])
        self.assertEqual(record['source']['cargo_git']['smithay']['commit'], pin['cargo_git']['smithay']['commit'])
        self.assertEqual(len(record['binary_sha256']), 64)
        licenses = compositor / 'usr/share/licenses/canopa-compositor'
        self.assertEqual(sorted(str(path.relative_to(licenses)) for path in licenses.rglob('*') if path.is_file()),
                         ['niri/LICENSE', 'smithay/LICENSE.txt'])

    def test_oo7_package_is_separate_and_preserves_other_portal_choices(self):
        destination = self.root / 'oo7'
        (self.bin / 'canopa-keyring-prompter').write_text('#!/bin/sh\nexit 0\n')
        install.stage(destination, self.bin, component='oo7')
        self.assertFalse((destination / 'etc/pam.d/greetd').exists())
        pam = (destination / 'etc/pam.d/canopa-oo7').read_text().splitlines()
        hooks = [line.split() for line in pam if line and not line.startswith('#')]
        self.assertEqual(hooks, [[phase, 'optional', 'pam_oo7.so']
                                 for phase in ('auth', 'session')])
        portal = configparser.ConfigParser(interpolation=None)
        portal.optionxform = str
        portal.read(ROOT / 'packaging/system/canopa-portals.conf')
        expected = dict(portal['preferred'])
        expected['org.freedesktop.impl.portal.Secret'] = 'oo7-portal;'
        portal.clear()
        portal.read(destination / 'etc/xdg/xdg-desktop-portal/canopa-portals.conf')
        self.assertEqual(dict(portal['preferred']), expected)
        self.assertTrue(os.access(destination / 'usr/lib/canopa/oo7-wait-for-pam', os.X_OK))
        drop_in = destination / 'usr/lib/systemd/user/oo7-daemon.service.d/50-canopa-login.conf'
        self.assertIn('ExecStartPost=/usr/lib/canopa/oo7-wait-for-pam %t ${MAINPID}', drop_in.read_text())
        self.assertTrue(os.access(destination / 'usr/lib/canopa/canopa-keyring-prompter', os.X_OK))
        service = 'org.gnome.keyring.SystemPrompter.service'
        self.assertFalse((destination / 'usr/share/dbus-1/services' / service).exists())
        self.assertIn('Exec=/usr/lib/canopa/canopa-keyring-prompter',
                      (destination / 'usr/share/canopa/dbus-1/services' / service).read_text())
        self.assertEqual(list(destination.rglob('*.wants')), [])

    def test_system_unit_graph_has_no_ordering_cycle(self):
        destination = self.root / 'desktop'
        install.stage(destination, self.bin, frontend=self.frontend)
        units = destination / 'usr/lib/systemd/user'
        for name in ('basic', 'shutdown', 'sockets', 'graphical-session-pre', 'graphical-session', 'xdg-desktop-autostart'):
            (units / f'{name}.target').write_text('[Unit]\nDescription=Private fixture\n')
        (units / 'dbus.socket').write_text('[Socket]\nListenStream=%t/bus\n')
        (units / 'dbus.service').write_text('[Service]\nExecStart=/usr/bin/true\n')
        for path in units.glob('*.service'):
            path.write_text(re.sub(r'^(Exec(?:Start|Reload))=.*$', lambda match: match[1]+'=/usr/bin/true', path.read_text(), flags=re.M))
        runtime = self.root / 'runtime'
        runtime.mkdir(mode=0o700)
        result = subprocess.run(['systemd-analyze', '--user', '--man=no', '--recursive-errors=yes', 'verify', str(units / 'canopa-compositor.service'), str(units / 'canopa-session.target')],
                                env={**os.environ, 'SYSTEMD_UNIT_PATH': str(units), 'XDG_RUNTIME_DIR': str(runtime)}, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_refuses_root_destination_and_missing_builds(self):
        with self.assertRaises(ValueError): install.stage(Path('/'), self.bin)
        with self.assertRaisesRegex(ValueError, 'frontend.*build receipt'):
            install.stage(self.root / 'missing-frontend', self.bin)
        (self.bin / 'canopa-settings').unlink()
        with self.assertRaisesRegex(ValueError, 'canopa-settings'): install.stage(self.root / 'missing', self.bin)

    def test_upstream_members_inherit_only_matching_workspace_notices(self):
        upstream = self.root / 'upstream'
        member = upstream / 'member'
        member.mkdir(parents=True)
        (upstream / 'Cargo.toml').write_text('[workspace]\n[workspace.package]\nlicense="MIT"\n')
        (upstream / 'LICENSE').write_text('Original upstream copyright and permission notice\n')
        package = dict(name='fixture', version='1.0', id='fixture', source=None,
                       license='MIT', license_file=None, manifest_path=str(member / 'Cargo.toml'))
        destination = self.root / 'notices'
        attributions.collect_notices(package, destination)
        self.assertEqual((destination / 'fixture-1.0/LICENSE').read_text(), (upstream / 'LICENSE').read_text())
        package['license'] = 'Apache-2.0'
        with self.assertRaisesRegex(RuntimeError, 'No notices'):
            attributions.collect_notices(package, self.root / 'rejected-notices')

    def test_source_archive_docs_retain_development_notes_without_scratch_data(self):
        guide = self.root / 'guide.md'
        guide.write_text('[Design](.scratch/feature/PRD.md)\n')
        output = self.root / 'documentation'
        with mock.patch.object(documentation, 'ROOT', self.root), \
                mock.patch.object(documentation, 'FILES', {'guide.md': 'share/guide.md'}):
            documentation.stage(output)
            self.assertIn('development checkout: `.scratch/feature/PRD.md`', (output / 'share/guide.md').read_text())
            guide.write_text('[Broken](missing.md)\n')
            with self.assertRaisesRegex(ValueError, 'missing source reference'):
                documentation.stage(output)
            guide.write_text('![Missing](.scratch/private.png)\n')
            with self.assertRaisesRegex(ValueError, 'unshipped image'):
                documentation.stage(output)

if __name__ == '__main__':
    unittest.main()
