$(shell touch libfoo.a)
LIBS = -lfoo
all: $(LIBS) | -lfoo; @echo "$@: [$^] [$|]"
