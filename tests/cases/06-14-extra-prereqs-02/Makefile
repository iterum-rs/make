all: foo
foo: baz | oo ; @echo foo $< "$^" $+ "$?" "$|"
foo: .EXTRA_PREREQS = bar
baz: ; @echo baz
bar: ; @echo bar
oo: ; @echo oo
