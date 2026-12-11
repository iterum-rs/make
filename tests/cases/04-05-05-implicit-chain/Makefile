$(shell mkdir -p src inc d e; echo c > src/foo.c; echo h > inc/defs.h; touch -d "3 days ago" d/old d/t d/stale; touch d/new e/new d/a e/a; touch -d "5 days ago" d/a e/a)
$(shell mkdir -p y; touch y/bar.y)
vpath %.y y
all: bar.o
%.c: %.y
	@echo "yacc $< -> $@ stem=$*"; touch $@
%.o: %.c
	@echo "cc $< -> $@"; touch $@
