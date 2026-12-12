$(shell printf 'echo noshebang "$$@"\n' > ns; chmod +x ns)
x := $(shell ./ns from-shell)
$(info [$(x)])
all: ; ./ns arg1
	@./ns 'a b' > out.b; cat out.b
