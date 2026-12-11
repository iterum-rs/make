$(shell touch foo.lib x.dll)
.LIBPATTERNS = %.dll %.lib
all: -lfoo -lx ; @echo "$@: [$^]"
