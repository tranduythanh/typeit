#!/usr/bin/env python3
"""Refresh checked-in browser assets; npm dependencies and cache stay outside BoxSync."""
import hashlib
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

repo = Path(__file__).resolve().parent.parent
with tempfile.TemporaryDirectory(prefix="typeit-preview-vendor-") as work:
    work = Path(work).resolve()
    for name in ["package.json", "package-lock.json"]:
        shutil.copy2(repo / "scripts/preview-deps" / name, work / name)
    subprocess.run(["npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], cwd=work, check=True)
    source = work / "node_modules"
    dest = repo / "preview/vendor"
    if dest.exists():
        shutil.rmtree(dest)
    files = {
        "markdown-it/dist/browser/markdown-it.umd.min.js": "markdown-it.min.js",
        "markdown-it/LICENSE": "markdown-it.LICENSE",
        "markdown-it-texmath/texmath.js": "texmath.js",
        "markdown-it-texmath/license.txt": "texmath.LICENSE",
        "mathjax/tex-svg.js": "mathjax/tex-svg.js",
        "mathjax/input/tex/extensions": "mathjax/input/tex/extensions",
        "mathjax/ui/safe.js": "mathjax/ui/safe.js",
        "mathjax/a11y/assistive-mml.js": "mathjax/a11y/assistive-mml.js",
        "mathjax/LICENSE": "mathjax/LICENSE",
        "@mathjax/mathjax-newcm-font/svg": "fonts/mathjax-newcm-font/svg",
    }
    for src, target in files.items():
        src, target = source / src, dest / target
        target.parent.mkdir(parents=True, exist_ok=True)
        if src.is_dir():
            shutil.copytree(src, target)
        else:
            shutil.copy2(src, target)
    # Preserve licenses for dependencies folded into the markdown-it browser build.
    for package in ["argparse", "entities", "linkify-it", "mdurl", "punycode.js", "uc.micro"]:
        for license in (source / package).iterdir():
            if license.name.lower().startswith(("license", "copying")) and license.is_file():
                target = dest / "licenses" / package / license.name
                target.parent.mkdir(parents=True, exist_ok=True)
                shutil.copy2(license, target)
    # The font package declares Apache-2.0; retain a copy of that license as well.
    shutil.copy2(source / "mathjax/LICENSE", dest / "fonts/LICENSE")
    hashes = {str(p.relative_to(dest)): hashlib.sha256(p.read_bytes()).hexdigest()
              for p in sorted(dest.rglob("*")) if p.is_file()}
    (repo / "preview/vendor.sha256.json").write_text(json.dumps(hashes, indent=2) + "\n")
    print(f"Vendored {len(hashes)} files")
