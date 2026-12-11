all: good bad dep_on_bad other
good: ; @echo good
bad: ; @echo bad; exit 1
dep_on_bad: bad ; @echo dep_on_bad
other: ; @echo other
nodep: missing ; @echo nodep
withmissing: nodep good ; @echo withmissing
ign: ; -@exit 3
chain: a1 ; @echo chain
a1: a2 ; @echo a1
a2: ; @echo a2; false
