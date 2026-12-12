.SUFFIXES: .a .b
.a.b: x | y ; @echo dep $@ $<
all: z.b
z.a x y: ; @touch $@
