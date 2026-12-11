$(shell mkdir -p src inc d e; echo c > src/foo.c; echo h > inc/defs.h; touch -d "3 days ago" d/old d/t d/stale; touch d/new e/new d/a e/a; touch -d "5 days ago" d/a e/a)
$(shell mkdir -p obj; touch -d "9 days ago" obj/bar.o; touch src/bar.c)
VPATH = obj src
all: bar.o
	@echo "all ^=$^"
%.o: %.c
	@echo "cc $< -> $@"; touch $@
