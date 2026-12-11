dir/%.o: dir/%.c ; @echo '$@|$<|$^|$*|$(*F)|$(*D)|$(@D)'
dir/a.c: ; @touch $@
$(shell mkdir -p dir)
all: dir/a.o
