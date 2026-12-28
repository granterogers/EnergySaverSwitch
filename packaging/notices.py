"""Collects the licences of everything compiled into the Windows programs."""
import json, pathlib, subprocess
root = pathlib.Path(__file__).resolve().parent.parent
def cargo(*a): return subprocess.run(["cargo", *a], cwd=root, check=True, capture_output=True, text=True).stdout
used = {l.split()[0] + "@" + l.split()[1].lstrip("v") for p in ("tm-tray", "tm-settings")
        for l in cargo("tree", "-p", p, "--target", "x86_64-pc-windows-msvc", "-e", "normal,no-proc-macro", "--prefix", "none").splitlines() if l.strip()}
seen, out = {}, ["Travel Mode includes the following third-party software.\n",
  "Poppins font. Copyright 2020 The Poppins Project Authors. SIL Open Font License 1.1.\n\n" + (root / "assets/fonts/OFL.txt").read_text()]
for p in sorted(json.loads(cargo("metadata", "--format-version", "1"))["packages"], key=lambda p: p["name"]):
    if f"{p['name']}@{p['version']}" not in used or p["name"].startswith("tm-"): continue
    lic = p["license"] or "see text"
    if "GPL" in lic and "OR" not in lic: raise SystemExit(f"{p['name']} is {lic}")
    d = pathlib.Path(p["manifest_path"]).parent
    texts = [f.read_text(errors="replace") for f in sorted(d.iterdir()) if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE")) and f.suffix != ".spdx"]
    seen.setdefault("\n".join(texts), []).append(f"{p['name']} {p['version']} ({lic}) {p['repository'] or ''}")
for text, names in seen.items():
    out.append("-" * 72 + "\n" + "\n".join(names) + "\n\n" + (text or "Licence text: see the repository above.\n"))
(root / "packaging/THIRD-PARTY-NOTICES.txt").write_text("\n".join(out), encoding="utf-8")
print(sum(map(len, seen.values())), "packages")
