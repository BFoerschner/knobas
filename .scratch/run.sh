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
[{"name": "jira: no debt is stored", "file": "crates/knobas-source-jira/src/sync.rs", "old": "let ahead_owed = !walked_whole && (owed_before || left_alone || unread_ahead);", "new": "let ahead_owed = !walked_whole && (owed_before || unread_ahead);", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}, {"name": "jira: the next run forgets the debt", "file": "crates/knobas-source-jira/src/sync.rs", "old": "let ahead_owed = !walked_whole && (owed_before || left_alone || unread_ahead);", "new": "let ahead_owed = !walked_whole && (left_alone || unread_ahead);", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}, {"name": "jira: a backfill that met nothing forgets the mark", "file": "crates/knobas-source-jira/src/sync.rs", "old": "let ahead_owed = !walked_whole && (owed_before || left_alone || unread_ahead);", "new": "let ahead_owed = !walked_whole && (owed_before || left_alone);", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}, {"name": "jira: the debt outlives its walk", "file": "crates/knobas-source-jira/src/sync.rs", "old": "let ahead_owed = !walked_whole && (owed_before || left_alone || unread_ahead);", "new": "let ahead_owed = owed_before || left_alone || unread_ahead;", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}, {"name": "jira: no second walk is owed", "file": "crates/knobas-source-jira/src/sync.rs", "old": "next.ahead_owed = ahead_owed || nameless;", "new": "next.ahead_owed = ahead_owed || (nameless && !walked_whole);", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}, {"name": "jira: a walk without names that met nothing is forgotten", "file": "crates/knobas-source-jira/src/sync.rs", "old": "next.ahead_owed = ahead_owed || nameless;", "new": "next.ahead_owed = ahead_owed || (nameless && walked_whole);", "cmd": ["cargo", "test", "-p", "knobas-source-jira", "--lib"]}]
JSEOF
python3 .scratch/mutate.py .scratch/m.json
