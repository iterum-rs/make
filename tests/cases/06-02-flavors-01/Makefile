a = 1
b := 1
c ?= 1
d != echo 1
e :::= 1
f += 1
g := 1
g += 2
h = 1
h += 2
i ?= 1
i += 2
j != echo
define k
x
endef
define l :=
x
endef
override m = 1
export n = 1
$(foreach v,a b c d e f g h i j k l m n o,$(info $v: $(flavor $v) $(origin $v) [$(value $v)] [$($v)]))
all:;@:
