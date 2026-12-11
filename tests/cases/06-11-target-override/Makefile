all: a b
a: V = file
a:
	@echo a V=$(V) $(origin V)
b: override V = ov
b:
	@echo b V=$(V) $(origin V)
