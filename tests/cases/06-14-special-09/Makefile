all: foo
foo: baz ; @echo $@ $^ $+ $(.EXTRA_PREREQS)
baz: ; @echo baz
bar: ; @echo bar
all: .EXTRA_PREREQS = bar
foo: .EXTRA_PREREQS = bar
