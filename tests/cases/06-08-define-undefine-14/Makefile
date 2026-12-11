a = 1
b := $(a)
c ?= 3
d += 4
e :=
e += 5
f = 
f += 6
$(info $(flavor a) $(flavor b) $(flavor c) $(flavor d) $(flavor e) $(flavor f))
$(info [$(d)][$(e)][$(f)])
x = $(y)
y = 1
x += $(y)
$(info [$(x)])
y := 1
y += $(x)
$(info [$(y)])
all:;@:
