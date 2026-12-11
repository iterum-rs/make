all: one two .WAIT three | four .WAIT five
	@echo $@ [$^] [$+] [$?] [$<] [$|]
b: .WAIT one $(W) two .WAIT
	@echo $@ [$^]
W = .WAIT
one two three four five: ; @echo $@
