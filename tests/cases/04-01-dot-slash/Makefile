s = .
x: $(s)/d/a.c ./b d/../b ././d/a.c .//b
	@echo '$<|$^|$+|$?'
$(s)/%.o: $(s)/%.c
	@echo pat $< $@
./y: ./d/a.c
	@echo y $@ $<
.PHONY: p
p: ./x ./y d/a.o ./d/a.o ./.x
	@echo $^
./.x:
	@echo built $@
