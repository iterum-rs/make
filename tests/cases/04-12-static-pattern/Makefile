objs = a.o b.o
all: $(objs)
$(objs): %.o: %.c common.h
	cp $< $@; echo stem=$* auto=$@ $^
