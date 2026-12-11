
all: a b c d
a: ; +@echo plus-a
b: ; @echo skipped-b
	+@echo plus-b
c: ; $(MAKE) -f /dev/null -s
d: ; @echo skipped-d
