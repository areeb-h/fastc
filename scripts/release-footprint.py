#!/usr/bin/env python3
import json, os, pathlib, subprocess, tempfile, platform, time
root = pathlib.Path(__file__).resolve().parents[1]
binary = (root / "dist/fastc").resolve()
def size(path):
    return sum(p.stat().st_size for p in path.rglob("*") if p.is_file() and not p.is_symlink())
with tempfile.TemporaryDirectory() as tmp:
    base = pathlib.Path(tmp)
    project = base / "project"
    project.mkdir()
    cache = base / "cache"
    home = base / "home"
    home.mkdir()
    env = dict(os.environ, HOME=str(home), XDG_CACHE_HOME=str(cache))
    source = project / "main.fc"
    source.write_text('fn main() { print("Hello, Fastc!") }\n')
    output = project / "hello"
    def build():
        start = time.monotonic()
        subprocess.run([str(binary), "build", str(source), "-o", str(output)], cwd=project, env=env, check=True)
        elapsed = time.monotonic() - start
        assert subprocess.check_output([str(output)], text=True).strip() == "Hello, Fastc!"
        return {"build_seconds": round(elapsed, 6), "project_bytes": size(project), "cache_bytes": size(cache), "home_bytes": size(home), "executable_bytes": output.stat().st_size}
    report = {"revision": subprocess.check_output(["git","rev-parse","HEAD"], cwd=root,text=True).strip(), "platform": platform.platform(), "cc": subprocess.check_output(["cc", "--version"], text=True).splitlines()[0], "rustc": subprocess.check_output(["rustc", "--version"], text=True).strip(), "compiler_bytes": binary.stat().st_size, "archive_bytes": (root/"dist/fastc-linux-x86_64.tar.gz").stat().st_size, "source_bytes": source.stat().st_size, "cargo_target_bytes": size(root/"target"), "cold": build(), "warm": build()}
    print(json.dumps(report, indent=2))
