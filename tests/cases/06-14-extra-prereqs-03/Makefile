all: foo
foo: ; @echo foo "$<" "$^" "$?"
foo: .EXTRA_PREREQS = bar
bar: ; @echo bar
