$(shell mkdir -p d; touch -d "3 days ago" d/t d/a d/old d/stale; touch d/new)
VPATH = d
x: t a
	@echo x $^ $?
t: old stale
	@echo run $@; touch $@
a: new ; @echo run $@
