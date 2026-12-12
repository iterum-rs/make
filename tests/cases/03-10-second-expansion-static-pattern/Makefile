.SECONDEXPANSION:
X = foo.in z.foo
foo.o bar.o: %.o: %.c $$(X) $$(info [$$*] [$$@] [$$<] [$$^] [$$?]) | $$(shell echo o-$$*)
	@echo "[$^] [$|]"
foo.o: extra $$(info two [$$*] [$$<] [$$^])
foo.c bar.c foo.in bar.in z.foo z.bar o-foo o-bar extra:;
