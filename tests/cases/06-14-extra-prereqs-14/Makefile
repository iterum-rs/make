all: foo
foo: ; @echo $(.EXTRA_PREREQS)
.EXTRA_PREREQS = a
foo: .EXTRA_PREREQS += b
a b: ; @echo $@
