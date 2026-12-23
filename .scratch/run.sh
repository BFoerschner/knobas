#!/usr/bin/env bash
set -uo pipefail
export CARGO_TERM_COLOR=never
red=0
echo "== clippy"
cargo clippy -p knobas-source-gitea --all-targets -- -D warnings || red=1
echo "== full tests"
cargo test -p knobas-source-gitea --lib --test it || red=1
echo "== 6 mutants"
cat > .scratch/mutate.py <<'PYEOF'
import subprocess,sys,json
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
print("== mutants done, red=%d"%red); sys.exit(red)
PYEOF
cat > .scratch/m.json <<'JSEOF'
[
  {"name": "today: a cut on the first row of a page starts over from page 1", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "                        start -= 1;\n", "new": "                        start = 1;\n", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--test", "it", "sync_ahead::"]},
  {"name": "a page that starts on the window's top is trusted", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "(Some(first), Some(upper)) if first > upper => {}", "new": "(Some(first), Some(upper)) if first >= upper => {}", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--test", "it", "sync_ahead::"]},
  {"name": "a page that starts below the window is trusted", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "(Some(first), Some(upper)) if first > upper => {}", "new": "(Some(first), Some(upper)) if first != upper => {}", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--test", "it", "sync_ahead::"]},
  {"name": "a cut walk forgets what it did not get to", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "        .filter(|_| walk.stopped_on.is_some())\n", "new": "        .filter(|_| false)\n", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--test", "it", "sync_ahead::"]},
  {"name": "the catch-up's window is handed again", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "            .chain(met.iter().map(|(sha, _)| sha))\n", "new": "            .chain(examined.iter().map(|(sha, _)| sha))\n", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--test", "it", "sync_ahead::"]},
  {"name": "commits are judged where they are not read", "file": "crates/knobas-source-gitea/src/sync.rs", "old": "                commits: owed.commits && read.commits,\n", "new": "                commits: owed.commits,\n", "cmd": ["cargo", "test", "-p", "knobas-source-gitea", "--lib", "each_kind_is_judged_by_its_own_position"]}
]
JSEOF
python3 .scratch/mutate.py .scratch/m.json || red=1
echo "== overall red=$red"
exit $red
