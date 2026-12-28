"""Offers a tested installer to every copy that updates itself.
Usage: publish.py <TravelMode-x.y.z-setup.exe>, then commit and push `download`."""
import hashlib, json, pathlib, re, shutil, sys
setup = pathlib.Path(sys.argv[1])
version = re.fullmatch(r"TravelMode-(\d+\.\d+\.\d+)-setup\.exe", setup.name)[1]
out = pathlib.Path(__file__).parent.parent / "download"
out.mkdir(exist_ok=True)
for old in out.glob("TravelMode-*-setup.exe"):
    old.unlink()
shutil.copy(setup, out)
digest = hashlib.sha256(setup.read_bytes()).hexdigest()
(out / "latest.json").write_text(json.dumps({"version": version, "sha256": digest}, indent=2) + "\n")
print(version, digest)
