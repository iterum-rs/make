$(shell touch a.c b.c)
all: *.o ; @echo "[$^]"
%.o: %.c h.h | x ; @echo "cc $< [$^] [$|] $@ $*"
h.h x: ;
