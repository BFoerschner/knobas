#!/usr/bin/env bash
set -uo pipefail
export CARGO_TERM_COLOR=never
mkdir -p .scratch/out
cat > .scratch/mutate.py <<'PYEOF'
import subprocess,sys,json
# argv: json file [[name, file, old, new, test command...]]
red=0
for m in json.load(open(sys.argv[1])):
    p=m["file"]; s=open(p).read()
    if s.count(m["old"])!=1: print("== NOT APPLIED",m["name"],s.count(m["old"])); red=1; continue
    open(p,"w").write(s.replace(m["old"],m["new"]))
    print("== mutant",m["name"]); sys.stdout.flush()
    d=subprocess.run(["git","diff","-U0","--",p],capture_output=True,text=True).stdout
    print("\n".join(l for l in d.splitlines() if l[:1] in "+-" and l[:3] not in("+++","---")))
    b=subprocess.run(m["cmd"]+["--no-run"],capture_output=True,text=True)
    if b.returncode: print("DID NOT COMPILE\n"+b.stderr[-3000:]); red=1
    else:
        r=subprocess.run(m["cmd"],capture_output=True,text=True); o=r.stdout
        dead=sorted({l.split()[1] for l in o.splitlines() if l.startswith("test ") and l.endswith("FAILED") and "result" not in l})
        print(("KILLED by "+", ".join(dead)) if r.returncode and dead else "SURVIVED\n"+o[-600:]+r.stderr[-600:])
        if not (r.returncode and dead): red=1
    open(p,"w").write(s); sys.stdout.flush()
print("== done, red=%d"%red); sys.exit(red)
PYEOF
cat > .scratch/m.json <<'JSEOF'
[{"name": "today: a cut on the first row of a page starts over from page 1", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "                        start -= 1;\n", "new": "                        start = 1;\n", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "a page that starts on the window's top is trusted", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "(Some(first), Some(upper)) if first > upper => {}", "new": "(Some(first), Some(upper)) if first >= upper => {}", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "a page that starts below the window is trusted", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "(Some(first), Some(upper)) if first > upper => {}", "new": "(Some(first), Some(upper)) if first != upper => {}", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}]
JSEOF
python3 .scratch/mutate.py .scratch/m.json
