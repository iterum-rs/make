$(shell touch -d 2000-01-01 x.src; touch x.out)
all: x.out
%.out: %.mid
	cp $< $@
%.mid: %.src
	cp $< $@
