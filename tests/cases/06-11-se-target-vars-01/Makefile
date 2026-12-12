.SECONDEXPANSION:
V=g
s: $$(V)
s: V=ts
s: ; @echo $^
g ts:;
p.q: $$(V)
%.q: V=pat
p.q: ; @echo $^
all: s p.q
