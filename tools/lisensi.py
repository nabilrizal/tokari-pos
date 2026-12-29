"""Writes the licences of every library in the program to one text file.

    python tools/lisensi.py installer/output/LICENSE-pustaka.txt

Libraries that come without a licence text are listed by name at the top.
"""

import json
import pathlib
import subprocess
import sys

TARGET = "x86_64-pc-windows-msvc"
NAMES = ("license", "licence", "copying", "unlicense", "notice", "copyright")


def shipped():
    """The libraries that end up in tokari.exe, without those for tests."""
    out = subprocess.run(
        ["cargo", "tree", "-p", "tokari-desktop", "-e", "normal", "--prefix", "none",
         "--target", TARGET, "--locked", "-f", "{p}"],
        check=True, capture_output=True, text=True, encoding="utf-8",
    ).stdout
    return {tuple(line.split()[:2]) for line in out.splitlines() if line.strip()}


def main(target):
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", TARGET],
        check=True, capture_output=True, text=True, encoding="utf-8",
    ).stdout)
    wanted = shipped()
    texts, plain = {}, []
    for package in sorted(meta["packages"], key=lambda p: (p["name"], p["version"])):
        name = (package["name"], "v" + package["version"])
        if name not in wanted or package["source"] is None:
            continue
        label = f"{package['name']} {package['version']} ({package['license']})"
        folder = pathlib.Path(package["manifest_path"]).parent
        files = sorted(
            [f for f in folder.iterdir() if f.is_file() and f.name.lower().startswith(NAMES)]
            + [f for f in folder.glob("LICENSES/*") if f.is_file()]
        )
        if not files:
            plain.append(f"{label}  {package.get('repository') or ''}")
        for file in files:
            text = file.read_text(encoding="utf-8", errors="replace").strip()
            texts.setdefault(text, []).append(label)

    lines = ["Tokari POS memakai pustaka berikut. Terima kasih kepada para pembuatnya.", ""]
    if plain:
        lines += ["Tanpa berkas lisensi sendiri. Teks umumnya ada di bawah:", *plain, ""]
    for text, users in sorted(texts.items(), key=lambda item: item[1]):
        lines += ["=" * 72, *users, "=" * 72, "", text, ""]
    target = pathlib.Path(target)
    target.parent.mkdir(parents=True, exist_ok=True)
    target.write_text("\n".join(lines), encoding="utf-8")
    print(f"{len(texts)} texts, {len(plain)} libraries without one: {target}")


main(sys.argv[1])
