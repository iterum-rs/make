$(shell touch libfoo.a libfoo.so)
.LIBPATTERNS = lib%.a lib%.so
all: -lfoo ; @echo "$@: [$^]"
