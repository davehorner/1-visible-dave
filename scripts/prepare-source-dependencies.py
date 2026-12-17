"""Prepare pinned sibling SDKs and the tracked GPUI Mobile compatibility patch.

Existing checkouts are verified, never reset or replaced. Use --verify-only to
check an already prepared development workspace without network or mutations.
"""
import argparse
import json
from pathlib import Path
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[1]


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

    args = ['--verify-only'] if verify_only else []
    run(sys.executable, str(ROOT.parent / 'gpui-nightshade/scripts/prepare.py'), *args)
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
