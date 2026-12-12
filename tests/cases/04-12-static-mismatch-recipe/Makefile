all: baz.x foo.o a/b.y bar
foo.o baz.x a/b.y bar: %.o: dep-% ; @echo $@ [$^] [$*] [$(*F)] [$(*D)]
dep-foo: ; @echo $@
