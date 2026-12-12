.SECONDEXPANSION:
V=g
%.p: $$(V)
%.p: V=ts
s.p: ; @echo $^ $<
g ts:;
x: V=tx
x: s.p $$(V) $$@ $$(@F)-$$(<)
x: ; @echo $^
y.z: $$(V)
y.z: V=tx
y.z: ; @echo $^
all: s.p x y.z
