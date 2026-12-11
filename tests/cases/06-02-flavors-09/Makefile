ifdef a
$(info a def)
endif
a =
ifdef a
$(info a def2)
endif
b = $(a)
ifdef b
$(info b def)
endif
c = $(c)
ifdef c
$(info c def)
endif
ifndef d
$(info d undef)
endif
a = $(z)
ifdef a
$(info a def3)
endif
all:;@:
