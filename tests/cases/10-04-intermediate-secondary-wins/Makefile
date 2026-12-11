$(shell touch x.src)
all: x.out
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
.SECONDARY: x.mid
.INTERMEDIATE: x.mid
