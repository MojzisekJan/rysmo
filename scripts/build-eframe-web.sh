#!/usr/bin/env bash
set -euo pipefail
project_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
build_profile="${1:-web-dev}"
case "$build_profile" in web-dev|web-release) ;; *) echo "Usage: scripts/build-eframe-web.sh [web-dev|web-release]" >&2; exit 2;; esac
cd "$project_root"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-2}"
task_target="${CARGO_TARGET_DIR:-$project_root/target}"
bindgen_version="$(python3 -c 'import tomllib; print(next(p["version"] for p in tomllib.load(open("Cargo.lock","rb"))["package"] if p["name"]=="wasm-bindgen"))')"
if [[ "$(uname -s)" == Darwin ]]; then task_trunk_cache="$HOME/Library/Caches/dev.trunkrs.trunk"; else task_trunk_cache="${XDG_CACHE_HOME:-$HOME/.cache}/trunk"; fi
if [[ -x "$task_trunk_cache/wasm-bindgen-$bindgen_version/wasm-bindgen" ]]; then export PATH="$task_trunk_cache/wasm-bindgen-$bindgen_version:$PATH"; fi
wasm_optimizer=""
for cached_optimizer in "$task_trunk_cache"/wasm-opt-*/bin/wasm-opt; do
    if [[ -x "$cached_optimizer" ]]; then wasm_optimizer="$cached_optimizer"; break; fi
done
if [[ -z "$wasm_optimizer" ]] && command -v wasm-opt >/dev/null 2>&1; then
    wasm_optimizer="$(command -v wasm-opt)"
fi
build_started="$(date +%s)"
cargo build --locked --offline --target-dir "$task_target" --target wasm32-unknown-unknown --profile "$build_profile" -p rysmo_eframe_web -p rysmo_worker
staging="$project_root/target/eframe-web-stage"
python3 - "$staging" <<'PY'
import pathlib,shutil,sys
p=pathlib.Path(sys.argv[1]);shutil.rmtree(p,ignore_errors=True);p.mkdir(parents=True)
PY
wasm-bindgen "$task_target/wasm32-unknown-unknown/$build_profile/rysmo_eframe_web.wasm" --target web --no-typescript --out-name rysmo_eframe_web --out-dir "$staging"
mkdir -p "$staging/worker"
wasm-bindgen "$task_target/wasm32-unknown-unknown/$build_profile/rysmo_worker.wasm" --target web --no-typescript --out-name rysmo_worker --out-dir "$staging/worker"
cp crates/rysmo_worker/worker.mjs "$staging/worker/worker.mjs"
if [[ "$build_profile" == web-release ]]; then
    if [[ -z "$wasm_optimizer" ]]; then
        echo "wasm-opt is required for equivalent web-release output; install/cache it with Trunk first." >&2
        exit 1
    fi
    "$wasm_optimizer" -Oz "$staging/rysmo_eframe_web_bg.wasm" -o "$staging/rysmo_eframe_web_bg.opt.wasm"
    mv "$staging/rysmo_eframe_web_bg.opt.wasm" "$staging/rysmo_eframe_web_bg.wasm"
fi
python3 - "$build_profile" "$build_started" <<'PY'
import gzip,hashlib,json,pathlib,re,shutil,subprocess,sys,time,zipfile
stage=pathlib.Path('target/eframe-web-stage');out=pathlib.Path('target/eframe-web')
html=pathlib.Path('crates/rysmo_eframe_web/index.html').read_text()
entry='<script type="module">import init from "./rysmo_eframe_web.js";init().then(wasm=>dispatchEvent(new CustomEvent("TrunkApplicationStarted",{detail:{wasm}}))).catch(error=>{document.getElementById("loading-status").textContent="Cannot start Rysmo: "+error;console.error(error);});</script>'
html,count=re.subn(r'<link\b[^>]*data-trunk[^>]*rel="rust"[^>]*>',entry,html)
assert count==1
html=html.replace('</head>', '<meta name="rysmo-worker" content="./worker/worker.mjs"></head>')
(stage/'index.html').write_text(html)
shutil.copyfile('LICENSE',stage/'LICENSE')
shutil.copyfile('NOTICE.md',stage/'NOTICE.md')
shutil.copyfile('crates/rysmo_renderer/NOTICE.md',stage/'RENDERER-NOTICE.md')
shutil.copyfile('crates/rysmo_renderer/assets/README.md',stage/'RENDERER-ASSETS.md')
shutil.copyfile('crates/rysmo_app/web_diagnostics.mjs',stage/'web_diagnostics.mjs')
wasm=(stage/'rysmo_eframe_web_bg.wasm').read_bytes()
runtime_files=sorted(p for p in stage.rglob('*') if p.is_file())
runtime_bytes=sum(p.stat().st_size for p in runtime_files)
runtime_gzip_bytes=sum(len(gzip.compress(p.read_bytes(),compresslevel=9,mtime=0)) for p in runtime_files)
zip_path=pathlib.Path('target/eframe-web.zip')
with zipfile.ZipFile(zip_path,'w',zipfile.ZIP_DEFLATED,compresslevel=9) as archive:
    for path in runtime_files:
        # Stable metadata keeps the downloadable ZIP hash independent of build
        # time, filesystem timestamps and host umask.
        info=zipfile.ZipInfo(path.relative_to(stage).as_posix(),date_time=(1980,1,1,0,0,0))
        info.create_system=3
        info.external_attr=(0o100644 << 16)
        info.compress_type=zipfile.ZIP_DEFLATED
        archive.writestr(info,path.read_bytes(),compress_type=zipfile.ZIP_DEFLATED,compresslevel=9)
report={'profile':sys.argv[1],'elapsed_seconds':int(time.time())-int(sys.argv[2]),'wasm_bytes':len(wasm),'wasm_gzip_bytes':len(gzip.compress(wasm,compresslevel=9,mtime=0)),'runtime_asset_bytes':runtime_bytes,'runtime_asset_gzip_bytes':runtime_gzip_bytes,'zip_bytes':zip_path.stat().st_size,'wasm_sha256':hashlib.sha256(wasm).hexdigest(),'revision':subprocess.check_output(['git','rev-parse','HEAD'],text=True).strip(),'dirty':bool(subprocess.check_output(['git','status','--porcelain','--untracked-files=all'],text=True)),'scope':'Primary Rysmo eframe browser distribution; editor port acceptance remains in progress.'}
(stage/'build-report.json').write_text(json.dumps(report,indent=2)+'\n')
shutil.rmtree(out,ignore_errors=True);stage.rename(out)
print(json.dumps(report,indent=2))
PY
