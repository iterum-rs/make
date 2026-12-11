all: a p dc
	@echo all
a: b c
	touch a
b: ; @true
c: ; @touch c
.PHONY: p
p: ; @echo p
dc:: ; @echo dc
