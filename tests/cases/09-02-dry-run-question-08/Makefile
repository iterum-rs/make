all: a b c d e f g
a: ; @echo a-silent
b: ; echo b-loud; \
	echo b-continued
c: ; -echo c-ignore
d: ; +echo d-plus
e:
	@echo e1
	echo e2
	@echo e3 $(MAKE)
f: ; $(MAKE) -f Makefile g
g: ; @echo g; $(MAKE) -s -f /dev/null
h: ; @echo h > hfile
i: h ; cat hfile
.PHONY: j
j: ; @rm -f hfile
k: ; $(shell echo shellfunc >&2) echo k
l: ; @echo $$HOME | wc -c > /dev/null; echo l
m: x.o
%.o: ; @echo build $@
