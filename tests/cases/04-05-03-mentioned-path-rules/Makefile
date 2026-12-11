$(shell mkdir -p d; touch -d "3 days ago" d/t d/a d/old d/stale; touch d/new)
VPATH = d
x: t
	@echo x $^ $?
t: new
	@echo run $@; touch $@
d/t: new
	@echo run2 $@; touch $@
