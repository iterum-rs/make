define a
x
y
endef
define b =
$(a)
endef
define c :=
$(a)
endef
define d +=
more
endef
define e ?=
dflt
endef
define e ?=
dflt2
endef
define f !=
echo hi
endef
define g :::=
$$x
endef
$(info [$(a)][$(b)][$(c)][$(d)][$(e)][$(f)][$(g)])
$(info $(flavor a) $(flavor c) $(flavor g))
all:;@:
