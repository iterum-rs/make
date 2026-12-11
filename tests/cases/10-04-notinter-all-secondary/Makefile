$(shell touch x.src x.out; touch -d "2 days ago" x.src)
all: x.out
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
.NOTINTERMEDIATE:
.SECONDARY: x.mid
