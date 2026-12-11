all: foo ; @echo all
.PHONY: bar
bar: ;
foo: bar ; @echo foo $?
foo: .EXTRA_PREREQS = baz
baz: ; @echo baz
