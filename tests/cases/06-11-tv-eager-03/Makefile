a: s != echo '$$HOME'
a: s2 != echo '$$$$x'
a: r := $$(s)
a: p ::= $$(s)
a: export e := $(shell echo ex)
a: private q != echo pq
a: ; @echo [$(s)] $(flavor s) [$(s2)] [$(r)] [$(p)] $(flavor p) $$e [$(q)]
%.t: pv := $(origin pv)
%.t: ; @echo $(pv)
x.t: u := 1
x.t: u += $(u)
x.t: ; @echo $(u)
all: a x.t
