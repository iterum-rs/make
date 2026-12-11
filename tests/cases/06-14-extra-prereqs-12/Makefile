all: foo.o
%.o: %.c ; @echo cc $< $^
foo.c: ; @echo foo.c
%.o: .EXTRA_PREREQS = e
e: ; @echo e
