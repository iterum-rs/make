all: x.out y.out z.out
.PRECIOUS: x.mid
.SECONDARY: y.mid
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
