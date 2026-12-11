$(shell mkdir -p src inc d e; echo c > src/foo.c; echo h > inc/defs.h; touch -d "3 days ago" d/old d/t d/stale; touch d/new e/new d/a e/a; touch -d "5 days ago" d/a e/a)
$(shell mkdir -p h; touch h/foo.h z; touch s1.x s2.y; mkdir -p one two; touch one/f.c two/f.c one/g two/g one/f.h)
vpath %.c two one
vpath %   one
vpath %.c nonexistent
x: f.c g f.h
	@echo $^
