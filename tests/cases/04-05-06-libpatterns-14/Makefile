$(shell touch libfoo.a)
all: x ; @echo "$@: [$^]"
x: -lfoo -lbar; @echo "$@: [$^]"
libbar.a: ; @echo mk $@ ; touch $@
