#!/bin/bash
# #2966 part 2: the mutants of the flush and of the host's drop
unset RUSTUP_TOOLCHAIN; red=0
# Each part has its own limit: a part that hangs costs minutes, and the next one still runs.
part() { local min=$1; echo "== $2 $(date -u +%T)"; shift 2; timeout -k 30 "${min}m" "$@" 2>&1; local e=$?; echo "exit $e"; [ $e = 0 ] || red=1; }
mkdir -p .scratch; cat > .scratch/mut.py <<'PYEOF'
import subprocess,sys
L='crates/knobas-source/src/lib.rs'; H='crates/knobas-wasm-host/src/declared_paths.rs'
SRC='cargo test -p knobas-source --lib -- only_a_declared_save'; HOST='cargo test -p knobas-wasm-host --lib -- declared_paths::'
muts=[
 ("the declaration isn't asked",L,"descriptor.compares_read.contains(id)\n                    && sets","sets",SRC),
 ("a field left out of the values as read is let through",L,"sets.all(|field| read.contains_key(field))","sets.any(|field| read.contains_key(field))",SRC),
 ("the labels count as a field the save sets",L,'!field.starts_with("knobas:")','field.as_str() != READ_FIELD',SRC),
 ("a save that sets nothing is let through",L,"\n                    && sets.peek().is_some()","",SRC),
 ("the flush asks the template, not the source it sends to",'crates/knobas-sync/src/write_queue.rs',"let built = source.descriptor();","let built = template(deps, &entity).await?.unwrap_or_else(|| source.descriptor());",'cargo test -p knobas-sync --test it -- write_queue::a_save_is_held'),
 ("a 1.20.0 component keeps its list",H,"        descriptor.compares_read.clear();\n","",HOST),
]
muts=[m for m in muts if m[1] in ['crates/knobas-sync/src/write_queue.rs', 'crates/knobas-wasm-host/src/declared_paths.rs']]
bad=0
for name,p,a,b,cmd in muts:
    base=open(p).read(); assert base.count(a)==1,(name,base.count(a))
    open(p,'w').write(base.replace(a,b))
    print('=== MUTANT',name); print(subprocess.run(['git','diff','-U0','--',p],capture_output=True,text=True).stdout)
    r=subprocess.run('env -u RUSTUP_TOOLCHAIN '+cmd,shell=True,capture_output=True,text=True); out=r.stdout+r.stderr
    ok='test result: FAILED' in out
    print('KILLED' if ok else 'NOT KILLED',[l for l in out.splitlines() if l.startswith('test ') and 'FAILED' in l or l.startswith('error')],flush=True)
    bad|=not ok
    subprocess.run(['git','checkout','--',p],check=True)
sys.exit(bad)
PYEOF
part 25 "baseline, the flush" cargo test -p knobas-sync --test it -- write_queue::a_save_is_held
part 20 "baseline, the drop" cargo test -p knobas-wasm-host --lib -- declared_paths::
[ $red = 0 ] || { echo "BASELINE RED, no mutants"; exit 1; }
part 45 "mutants" python3 .scratch/mut.py
git status --short -- crates
echo "DONE red=$red"; exit $red
