$(shell touch x.src)
all: x.out
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
.NOTINTERMEDIATE: %.mid
.INTERMEDIATE: x.mid
