all: foo.o
%.o: %.c ; @echo cc $< $^
foo.c: ; @echo foo.c
.EXTRA_PREREQS = e
e: ; @echo e
