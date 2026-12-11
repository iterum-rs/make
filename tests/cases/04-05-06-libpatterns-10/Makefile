$(shell touch libfoo.a)
undefine .LIBPATTERNS
all: -lfoo ; @echo "$@: [$^]"
