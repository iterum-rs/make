a: x = 1
a: y := $(x)2
a: x += 3
a: ; @echo $(x) $(y) $(origin x) $(flavor x)
b: x ?= 1
b: ; @echo $(x)
x = G
c: x += more
c: ; @echo $(x)
d: override x = ov
d: ; @echo $(x)
e: ; @echo $(x)
e: x = E
all: a b c d e
f%: x = pf
fa: x += tt
fa: ; @echo $(x)
fb: ; @echo $(x)
all: fa fb
$(info $(origin x))
ZZ := 1
zz: ZZ := $(ZZ)x$(ZZ)
zz: ; @echo $(ZZ)
$(x)-t: x = 5
G-t: ; @echo $(x)
all: zz G-t
