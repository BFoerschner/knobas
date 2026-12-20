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
[{"name": "an idle run does not store that a read is owed", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "entry.ahead_owed != stood.ahead_owed\n            || entry.ahead_walked_at != stood.ahead_walked_at\n            || (*entry != stood && has_one_to_lower(&stood, clock.present))", "new": "entry.ahead_walked_at != stood.ahead_walked_at\n            || (*entry != stood && has_one_to_lower(&stood, clock.present))", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "an idle run does not store that a read was made", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "entry.ahead_owed != stood.ahead_owed\n            || entry.ahead_walked_at != stood.ahead_walked_at\n            || (*entry != stood && has_one_to_lower(&stood, clock.present))", "new": "entry.ahead_owed != stood.ahead_owed\n            || (*entry != stood && has_one_to_lower(&stood, clock.present))", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "an idle run does not store a lowered newest", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "entry.ahead_owed != stood.ahead_owed\n            || entry.ahead_walked_at != stood.ahead_walked_at\n            || (*entry != stood && has_one_to_lower(&stood, clock.present))", "new": "entry.ahead_owed != stood.ahead_owed\n            || entry.ahead_walked_at != stood.ahead_walked_at", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "only the pull requests' catch-up is stored", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "    pulls_catch_up(entry, present) != entry.pulls_catching_up\n        || commits_catch_up(entry, present) != entry.commits_catching_up", "new": "    pulls_catch_up(entry, present) != entry.pulls_catching_up", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "only the commits' catch-up is stored", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "    pulls_catch_up(entry, present) != entry.pulls_catching_up\n        || commits_catch_up(entry, present) != entry.commits_catching_up", "new": "    commits_catch_up(entry, present) != entry.commits_catching_up", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "pull requests that are not read keep a newest past the clock", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "after.pulls_catching_up.clone_from(&held);", "new": "after.pulls_catching_up.clone_from(&before.pulls_catching_up);", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "a commit leaves the set by the clock", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "**when > present || since.is_none_or(|since| **when >= since)", "new": "**when > present", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "a commit leaves the set on the watermark's own second", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "**when > present || since.is_none_or(|since| **when >= since)", "new": "**when > present || since.is_none_or(|since| **when > since)", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}, {"name": "a commit never leaves the set", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "**when > present || since.is_none_or(|since| **when >= since)", "new": "**when > present || since.is_none_or(|since| **when >= since || true)", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "--test", "it"]}]
JSEOF
python3 .scratch/mutate.py .scratch/m.json
