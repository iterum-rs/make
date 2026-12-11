.EXTRA_PREREQS = bar
all: foo
foo: baz ; @echo foo $< "$^" $+ "$?" "$|"
baz: ; @echo baz
bar: ; @echo bar
