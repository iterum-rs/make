$(shell mkdir -p src inc d e; echo c > src/foo.c; echo h > inc/defs.h; touch -d "3 days ago" d/old d/t d/stale; touch d/new e/new d/a e/a; touch -d "5 days ago" d/a e/a)
$(shell mkdir -p one two three; touch one/g two/g three/g)
VPATH = three
vpath g two
vpath g one
x: g
	@echo $^
