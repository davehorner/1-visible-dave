"""Prepare pinned sibling SDKs and the tracked GPUI Mobile compatibility patch.

Existing checkouts are verified, never reset or replaced. Use --verify-only to
check an already prepared development workspace without network or mutations.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys
import re
import shutil
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def prepare_pd_audio(verify_only):
    checkout = ROOT.parent / 'gpui-pd'
    patch = ROOT / 'vendor/patches/gpui-pd-audio-retry.patch'
    applied = subprocess.run(['git', 'apply', '--reverse', '--check', str(patch)], cwd=checkout, capture_output=True)
    if applied.returncode == 0:
        return
    run('git', 'apply', '--check', str(patch), cwd=checkout)
    if verify_only:
        raise SystemExit('Pd audio retry patch has not been applied')
    run('git', 'apply', str(patch), cwd=checkout)


def prepare_nightshade(verify_only):
    sdk = ROOT.parent / 'gpui-nightshade'
    checkout = sdk / 'upstream/nightshade'
    patch = ROOT / 'vendor/patches/nightshade-adreno-materials.patch'
    applied = checkout.is_dir() and subprocess.run(
        ['git', 'apply', '--reverse', '--check', str(patch)], cwd=checkout, capture_output=True,
    ).returncode == 0
    if applied:
        pinned = subprocess.check_output(
            ['git', 'ls-tree', 'HEAD', 'upstream/nightshade'], cwd=sdk, text=True,
        ).split()[2]
        actual = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=checkout, text=True).strip()
        if actual != pinned:
            raise SystemExit(f'Wrong Nightshade revision: expected {pinned}, found {actual}')
        # Verify the SDK's prerequisite patch against a temporary copy with our
        # additional patch removed. Never undo changes in the user's checkout.
        combined = sdk / 'patches/nightshade/combined.patch'
        with tempfile.TemporaryDirectory(prefix='dave-nightshade-') as directory:
            temporary = Path(directory)
            paths = set(re.findall(r'^\+\+\+ b/(.+)$', combined.read_text() + '\n' + patch.read_text(), re.MULTILINE))
            for relative in paths:
                source = checkout / relative
                if source.is_file():
                    target = temporary / relative
                    target.parent.mkdir(parents=True, exist_ok=True)
                    shutil.copyfile(source, target)
            for filename in ['nightshade-picture-depth.patch', 'nightshade-compact-reveal.patch']:
                overlay = ROOT / 'vendor/patches' / filename
                present = subprocess.run(['git', 'apply', '--reverse', '--check', '--ignore-space-change', str(overlay)], cwd=temporary, capture_output=True)
                if present.returncode == 0:
                    run('git', 'apply', '--reverse', '--ignore-space-change', str(overlay), cwd=temporary)
            run('git', '-c', 'core.longpaths=true', 'apply', '--reverse', '--ignore-space-change', str(patch), cwd=temporary)
            run('git', '-c', 'core.longpaths=true', 'apply', '--reverse', '--check', '--ignore-space-change', str(combined), cwd=temporary)
        print('Nightshade integration and full-material Adreno patch verified.', flush=True)
        return
    args = ['--verify-only'] if verify_only else []
    run(sys.executable, str(sdk / 'scripts/prepare.py'), *args)
    run('git', 'apply', '--check', str(patch), cwd=checkout)
    if verify_only:
        raise SystemExit('Nightshade full-material Adreno patch has not been applied')
    run('git', 'apply', str(patch), cwd=checkout)


def run(*args, cwd=ROOT, **kwargs):
    return subprocess.run(args, cwd=cwd, check=True, **kwargs)


def prepare(verify_only=False):
    pins = json.loads((ROOT / 'scripts/source-dependencies.json').read_text())
    for name, pin in pins.items():
        checkout = ROOT.parent / name
        if not checkout.exists():
            if verify_only:
                raise SystemExit(f'Missing dependency checkout: {checkout}')
            run('git', 'clone', '--no-checkout', pin['repository'], str(checkout))
            run('git', 'checkout', '--detach', pin['revision'], cwd=checkout)
        revision = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=checkout, text=True).strip()
        if revision != pin['revision']:
            raise SystemExit(f'{name}: expected {pin["revision"]}, found {revision}; update the checkout or pin explicitly')
        print(f'{name}: {revision}', flush=True)

    prepare_pd_audio(verify_only)
    prepare_nightshade(verify_only)
    # Presentation-only depth access used for wall video occlusion.
    for checkout, filename in [
        (ROOT.parent / 'gpui-nightshade', 'gpui-nightshade-picture-depth.patch'),
        (ROOT.parent / 'gpui-nightshade/upstream/nightshade', 'nightshade-picture-depth.patch'),
        (ROOT.parent / 'gpui-nightshade/upstream/nightshade', 'nightshade-compact-reveal.patch'),
    ]:
        patch = ROOT / 'vendor/patches' / filename
        applied = subprocess.run(['git', 'apply', '--reverse', '--check', '--ignore-space-change', str(patch)], cwd=checkout, capture_output=True)
        if applied.returncode:
            run('git', 'apply', '--check', '--ignore-space-change', str(patch), cwd=checkout)
            if verify_only:
                raise SystemExit(f'{filename} has not been applied')
            run('git', 'apply', '--ignore-space-change', str(patch), cwd=checkout)
    mobile = ROOT / 'vendor/gpui-mobile'
    patch = ROOT / 'vendor/patches/gpui-mobile-gpui-03.patch'
    applied = subprocess.run(['git', 'apply', '--reverse', '--check', str(patch)], cwd=mobile, capture_output=True)
    if applied.returncode:
        if verify_only:
            raise SystemExit('GPUI Mobile compatibility patch is not applied')
        run('git', 'apply', '--check', str(patch), cwd=mobile)
        run('git', 'apply', str(patch), cwd=mobile)
    print('Pinned source dependencies and compatibility patches verified.', flush=True)


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--verify-only', action='store_true')
    prepare(parser.parse_args().verify_only)
