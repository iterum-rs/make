all: foo
foo: ; @echo $@
foo: .EXTRA_PREREQS = a
a: .EXTRA_PREREQS = b
a b: ; @echo $@
