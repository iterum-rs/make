.SECONDEXPANSION:
X = c | d
foo: a $$(X) | b e
	@echo "[$^] [$|]"
bar: a $$(X) | b e $$(X)
	@echo "[$^] [$|]"
a b c d e:;
