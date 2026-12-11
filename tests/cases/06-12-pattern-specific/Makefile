all: x.o y.o z.k
%.o: CFLAGS = -g
x.o: CFLAGS = -O2
%.o:
	@echo $@ CFLAGS=$(CFLAGS)
z.k: %.k: ;
z.k: CFLAGS = zk
z.k:
	@echo $@ CFLAGS=$(CFLAGS)
