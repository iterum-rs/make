$(shell touch foo.lib)
.LIBPATTERNS = %.lib
all: -lfoo ; @echo "$@: [$^]"
