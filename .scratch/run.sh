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
[{"name": "today: a failed read fails the run", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "                Err(error) if rejects_the_credential(&error) => return Err(error),\n                Err(error) => {\n                    if error.status() == Some(403) {", "new": "                Err(error) if error.status() != Some(403) => return Err(error),\n                Err(error) => {\n                    if error.status() == Some(403) {", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "a 401 is kept", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "                Err(error) if rejects_the_credential(&error) => return Err(error),\n                Err(error) => {\n                    if error.status() == Some(403) {", "new": "                Err(error) => {\n                    if error.status() == Some(403) {", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "the failed page is not owed", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "                    missing.waiting.insert(id.clone());\n                    missing.owed.insert(id.clone());", "new": "                    missing.waiting.insert(id.clone());", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "the pages behind a failed read are not owed", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "                if at < asked && ended {", "new": "                if at < asked && ended && id.is_empty() {", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "an owed page that never answers ends the reads", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "ended = got_no_answer(&error) && !is_owed;", "new": "ended = got_no_answer(&error);", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "every failure ends the reads", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "ended = got_no_answer(&error) && !is_owed;", "new": "ended = !is_owed;", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "no failure ends the reads", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "ended = got_no_answer(&error) && !is_owed;", "new": "ended = got_no_answer(&error) && id.is_empty();", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "one ten for both kinds", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "let waits = &mut waits_of[usize::from(!is_owed)];", "new": "let waits = &mut waits_of[usize::from(!is_owed && id.is_empty())];", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "no ten", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "ended || *waits >= STOP_ASKING_AFTER {", "new": "ended || *waits >= 100 * STOP_ASKING_AFTER {", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "a page gone without a record is not counted", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "                            *waits += 1;\n                            missing.waiting", "new": "                            missing.waiting", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}, {"name": "any failed search counts toward the end", "file": "crates/knobas-source-confluence/src/sync.rs", "old": "usize::from(got_no_answer(&error));", "new": "1;", "cmd": ["cargo", "test", "-p", "knobas-source-confluence", "--lib"]}]
JSEOF
python3 .scratch/mutate.py .scratch/m.json
