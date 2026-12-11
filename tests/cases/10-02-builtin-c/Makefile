CFLAGS = -O2 -Wall
CPPFLAGS = -Iinc
LDLIBS = -lm
all: prog lib.o
prog: main.o util.o
	$(CC) -o $@ $^ $(LDLIBS)
main.o: util.h
prog2: other.c
lib.o: lib.cc
