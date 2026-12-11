all: one two .WAIT three
	@echo $@ [$^]
x: four five six
	@echo $@
y: seven eight
	@echo $@
one two three four five six seven eight: ; @echo $@
.NOTPARALLEL: x
