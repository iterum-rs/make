$(shell touch x.src)
all: x.out
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
.NOTINTERMEDIATE:
.INTERMEDIATE: x.mid
