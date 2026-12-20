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
[{"name": "today: the activity line keeps the position", "file": "crates/knobas-sync/src/lib.rs", "old": "        fields.remove(\"cursor\");", "new": "        fields.remove(\"no-such-field\");", "cmd": ["cargo", "test", "-p", "knobas-sync", "--test", "it", "a_finished_run_keeps_no_cursor_in_the_log"]}, {"name": "today: a position in the column is read", "file": "crates/knobas-sync/src/run_log.rs", "old": "null::text as cursor_after", "new": "cursor_after", "cmd": ["cargo", "test", "-p", "knobas-sync", "--test", "it", "a_finished_run_keeps_no_cursor_in_the_log"]}, {"name": "today: a finished run writes the column", "file": "crates/knobas-sync/src/run_log.rs", "old": "swept = $5, error = $6\n", "new": "swept = $5, error = $6, cursor_after = 'c-9'\n", "cmd": ["cargo", "test", "-p", "knobas-sync", "--test", "it", "a_finished_run_keeps_no_cursor_in_the_log"]}]
JSEOF
python3 .scratch/mutate.py .scratch/m.json
