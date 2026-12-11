V = global
LIST = a
all: one two
one: V = one-val
one: LIST += b
one: dep
	@echo one V=$(V) LIST=$(LIST)
dep:
	@echo dep V=$(V) LIST=$(LIST)
two: V := two-$(LIST)
two:
	@echo two V=$(V) LIST=$(LIST)
	@echo after $(origin V)
