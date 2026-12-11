all: foo ; @echo all
foo: ; @touch foo
foo: .EXTRA_PREREQS = $(XX)
XX = zz
zz: ; @echo zz
