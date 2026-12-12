.SECONDEXPANSION:
foo: foo.1 bar.1 $$(info r1 [$$<] [$$^] [$$+] [$$?] [$$*] [$$@])
foo: foo.2 bar.2 $$(info r2 [$$<] [$$^] [$$+])
foo: foo.3 bar.3 $$(info r3 [$$<] [$$^] [$$+])
	@echo "$^"
foo: foo.4 bar.4 $$(info r4 [$$<] [$$^] [$$+])
%.1 %.2 %.3 %.4:
	@:
