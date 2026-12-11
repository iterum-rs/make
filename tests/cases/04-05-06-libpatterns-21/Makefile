$(shell touch libfoo.a)
all: ; @echo $(.LIBPATTERNS) ; echo "$(foo)"
all: foo -lfoo
foo: ; @echo $@: $^
